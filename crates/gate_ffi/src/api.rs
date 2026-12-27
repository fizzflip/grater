//! Coarse synchronous commands bridging Flutter to Rust core.
//!
//! FRB executes sync `pub fn` commands on its worker pool (`wrap_normal`),
//! avoiding a redundant `tokio::spawn_blocking` double hop while still exposing
//! `Future<...>` to Dart. Content reads use a dedicated read-only `content.db`
//! connection, and WebP reads use lock-free `pread` on `assets.bin` / APK.

use anyhow::{Context, Result, bail};
use fsrs::FSRS;
use gate_analytics::build_dashboard;
use gate_domain::{ConfidenceLevel, ErrorCategory, MS_PER_DAY_MS, SyncEventPayload, now_ms};
use gate_scheduler::{AttemptRequest, UserResponse, build_daily_plan, evaluate_and_schedule};
use gate_storage::{COMPLETED_NON_EMPTY_SESSION_PREDICATE, StorageEngine};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::asset_store::AssetStore;
use crate::date::parse_exam_date_ms;
pub use crate::dto::*;
use crate::export::build_export_json;
use crate::search::{extract_snippet_with_lower, sanitize_fts5_query};

struct RwEngine {
    storage: StorageEngine,
    fsrs: FSRS,
    exam_ms: i64,
}

/// All live handles for an initialized engine generation.
///
/// The outer `RwLock` is taken briefly in shared mode to clone the `Arc`, keeping
/// `pread`, read-only content reads, and read-write user-state operations
/// completely decoupled while guaranteeing atomic swaps during `init_engine`.
struct EngineHandles {
    rw: Mutex<RwEngine>,
    ro: Mutex<Connection>,
    assets: Arc<AssetStore>,
}

static ENGINE: OnceLock<RwLock<Option<Arc<EngineHandles>>>> = OnceLock::new();

fn engine_slot() -> &'static RwLock<Option<Arc<EngineHandles>>> {
    ENGINE.get_or_init(|| RwLock::new(None))
}

fn current_handles() -> Result<Arc<EngineHandles>> {
    let guard = engine_slot()
        .read()
        .map_err(|_| anyhow::anyhow!("engine rwlock poisoned"))?;
    guard.clone().context("engine not initialized")
}

fn with_rw<T>(f: impl FnOnce(&mut RwEngine) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let mut guard = handles
        .rw
        .lock()
        .map_err(|_| anyhow::anyhow!("engine runtime mutex poisoned"))?;
    f(&mut guard)
}

fn with_ro<T>(f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let guard = handles
        .ro
        .lock()
        .map_err(|_| anyhow::anyhow!("content reader mutex poisoned"))?;
    f(&guard)
}

const EXAM_DATE_PREF_KEY: &str = "exam_date_iso";
const ONBOARDING_DONE_PREF_KEY: &str = "onboarding_done";

fn parse_session_mode(raw: &str) -> Result<&'static str> {
    match raw {
        "DAILY_SPRINT" => Ok("DAILY_SPRINT"),
        "DETOX" => Ok("DETOX"),
        "TOPIC_DRILL" => Ok("TOPIC_DRILL"),
        "MOCK" => Ok("MOCK"),
        other => bail!("invalid session mode: {other}"),
    }
}

fn read_exam_date_pref(conn: &Connection) -> Result<Option<String>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key = ?1",
            params![EXAM_DATE_PREF_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        Some(json) => Ok(Some(serde_json::from_str(&json)?)),
        None => Ok(None),
    }
}

fn aggregate_session_scores(conn: &Connection, session_id: &str) -> Result<(f64, f64)> {
    let mut stmt = conn.prepare_cached(
        "SELECT
            COALESCE(SUM(score_delta), 0.0),
            COALESCE(ABS(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 THEN score_delta ELSE 0.0 END)), 0.0)
         FROM attempts
         WHERE session_id = ?1",
    )?;
    let (total_score, neg_bleed): (f64, f64) =
        stmt.query_row(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((total_score, neg_bleed))
}

/// Closes unfinished sessions that recorded at least one attempt before a prior
/// process exit (e.g. Android task swipe, force-stop, or desktop kill).
/// Empty 0-attempt stubs are left unfinalized so Sprint History stays clean.
fn finalize_orphaned_sessions(storage: &mut StorageEngine, ts_ms: i64) -> Result<()> {
    let orphans: Vec<String> = {
        let mut stmt = storage.conn.prepare_cached(
            "SELECT s.session_id
             FROM mock_sessions s
             WHERE s.finished_at_ms IS NULL
               AND EXISTS (SELECT 1 FROM attempts a WHERE a.session_id = s.session_id)
             ORDER BY s.started_at_ms ASC",
        )?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for session_id in orphans {
        let (total_score, neg_bleed) = aggregate_session_scores(&storage.conn, &session_id)?;
        storage.record_event(
            ts_ms,
            &SyncEventPayload::SessionFinished {
                session_id,
                total_score,
                neg_bleed,
            },
        )?;
    }
    Ok(())
}

// ---------- Commands ----------

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Opens `user_state.db`, attaches read-only `content.db`, opens a dedicated
/// read-only content connection, and binds `AssetStore` (`pread` on `assets.bin`
/// or the Android APK uncompressed entry). Pass `assets_pack_len < 0` to use the
/// remaining file length after `assets_pack_offset`.
pub fn init_engine(
    user_db_path: String,
    content_db_path: String,
    assets_pack_path: String,
    assets_pack_offset: i64,
    assets_pack_len: i64,
    device_id: String,
    exam_date_iso: String,
) -> Result<String> {
    let content_path = Path::new(&content_db_path);
    let mut storage = StorageEngine::open(Path::new(&user_db_path), content_path, device_id)?;
    let ro_conn = StorageEngine::open_content_readonly(content_path)?;
    let asset_store = Arc::new(AssetStore::open(
        Path::new(&assets_pack_path),
        assets_pack_offset,
        assets_pack_len,
    )?);
    finalize_orphaned_sessions(&mut storage, now_ms())?;

    // Strict date validation: only an exactly empty string means "use saved pref".
    let provided = exam_date_iso.as_str();
    let exam_ms = if provided.is_empty() {
        match read_exam_date_pref(&storage.conn)? {
            Some(iso) => parse_exam_date_ms(&iso)?,
            None => i64::MAX, // no exam date set -> infinite horizon at constant 0.90 target
        }
    } else {
        let ms = parse_exam_date_ms(provided)?;
        storage.record_event(
            now_ms(),
            &SyncEventPayload::PrefUpdated {
                key: EXAM_DATE_PREF_KEY.into(),
                val_json: serde_json::to_string(provided)?,
            },
        )?;
        ms
    };

    let handles = Arc::new(EngineHandles {
        rw: Mutex::new(RwEngine {
            storage,
            fsrs: FSRS::default(),
            exam_ms,
        }),
        ro: Mutex::new(ro_conn),
        assets: asset_store,
    });
    let mut guard = engine_slot()
        .write()
        .map_err(|_| anyhow::anyhow!("engine rwlock poisoned"))?;
    *guard = Some(handles);
    Ok("ready".into())
}

/// Sets the user's GATE exam date (`YYYY-MM-DD`) and persists it in `user_prefs`.
pub fn set_exam_date(exam_date_iso: String) -> Result<String> {
    let ms = parse_exam_date_ms(&exam_date_iso)?;
    with_rw(move |rt| {
        rt.storage.record_event(
            now_ms(),
            &SyncEventPayload::PrefUpdated {
                key: EXAM_DATE_PREF_KEY.into(),
                val_json: serde_json::to_string(&exam_date_iso)?,
            },
        )?;
        rt.exam_ms = ms;
        Ok(exam_date_iso)
    })
}

/// Returns the saved exam date (`YYYY-MM-DD`), or None if not yet chosen.
pub fn get_exam_date() -> Result<Option<String>> {
    with_rw(|rt| read_exam_date_pref(&rt.storage.conn))
}

pub fn get_daily_plan(budget_mins: u32) -> Result<DailyPlanDto> {
    with_rw(move |rt| {
        Ok(build_daily_plan(
            &rt.storage.conn,
            &rt.fsrs,
            budget_mins,
            now_ms(),
            rt.exam_ms,
        )?
        .into())
    })
}

pub fn get_question_detail(question_id: String) -> Result<QuestionDetailDto> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs,
                    source_label, year, answer_source, gradeable, deprecated_2027,
                    prompt_ast, options_json, solution_ast
             FROM questions WHERE id = ?1",
        )?;
        stmt.query_row(params![question_id], |r| {
            Ok(QuestionDetailDto {
                id: r.get(0)?,
                topic_id: r.get(1)?,
                q_type: r.get(2)?,
                marks: r.get(3)?,
                neg_marks: r.get(4)?,
                expected_secs: r.get(5)?,
                source_label: r.get(6)?,
                year: r.get(7)?,
                answer_source: r.get(8)?,
                gradeable: r.get::<_, i64>(9)? != 0,
                deprecated_2027: r.get::<_, i64>(10)? != 0,
                prompt_ast: r.get(11)?,
                options_json: r.get(12)?,
                solution_ast: r.get(13)?,
            })
        })
        .with_context(|| format!("question not found: {question_id}"))
    })
}

/// Returns the formatted canonical answer string for read-only reference lookup
/// (`None` when `answer_json` is NULL). Kept separate from `QuestionDetailDto` so
/// active Sprint questions never receive answers prior to submission.
pub fn get_question_answer(question_id: String) -> Result<Option<String>> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached("SELECT answer_json FROM questions WHERE id = ?1")?;
        let answer_json: Option<String> = stmt
            .query_row(params![question_id], |r| r.get(0))
            .with_context(|| format!("question not found: {question_id}"))?;
        let Some(raw) = answer_json else {
            return Ok(None);
        };
        let spec: gate_domain::AnswerSpec = serde_json::from_str(&raw)
            .with_context(|| format!("parsing answer_json for {question_id}"))?;
        Ok(Some(spec.format_display()))
    })
}

/// Reads an image blob via lock-free `pread` from `assets.bin` (or Android APK).
/// Offset lookup uses the dedicated read-only connection, and the file read runs
/// completely outside any mutex.
pub fn get_asset_bytes(asset_id: String) -> Result<Vec<u8>> {
    let handles = current_handles()?;
    let (encoding, byte_offset, byte_len): (String, i64, i64) = {
        let conn = handles
            .ro
            .lock()
            .map_err(|_| anyhow::anyhow!("content reader mutex poisoned"))?;
        let mut stmt = conn.prepare_cached(
            "SELECT encoding, byte_offset, byte_len FROM assets WHERE asset_id = ?1",
        )?;
        stmt.query_row(params![asset_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .with_context(|| format!("asset not found: {asset_id}"))?
    };
    let data = handles.assets.read_exact(byte_offset, byte_len)?;
    match encoding.as_str() {
        "raw" => Ok(data),
        #[cfg(feature = "zstd-assets")]
        "zstd" => zstd::decode_all(data.as_slice()).context("decompressing zstd asset"),
        other => bail!("unsupported asset encoding: {other}"),
    }
}

/// Grades a response, updates FSRS-7 state and appends an immutable attempt event.
/// `response_json` is a serialized `gate_scheduler::UserResponse`; `confidence_str`
/// is one of `SURE`, `FIFTY`, `GUESS`.
pub fn submit_attempt(
    session_id: Option<String>,
    item_id: String,
    response_json: String,
    confidence_str: String,
    elapsed_ms: u64,
) -> Result<AttemptVerdictDto> {
    let response: UserResponse =
        serde_json::from_str(&response_json).context("invalid response_json")?;
    let confidence = ConfidenceLevel::from_str(&confidence_str)?;
    let ts_ms = now_ms();
    with_rw(move |rt| {
        let req = AttemptRequest {
            session_id,
            item_id: &item_id,
            response: &response,
            confidence,
            elapsed_ms,
            now_ms: ts_ms,
            exam_ms: rt.exam_ms,
        };
        let (verdict, payload) = evaluate_and_schedule(&rt.storage.conn, &rt.fsrs, &req)?;
        rt.storage.record_event(ts_ms, &payload)?;
        Ok(verdict.into())
    })
}

pub fn tag_attempt_error(attempt_id: String, error_tag: String) -> Result<()> {
    let tag = ErrorCategory::from_str(&error_tag)?;
    with_rw(move |rt| {
        let exists: Option<i64> = rt
            .storage
            .conn
            .query_row(
                "SELECT 1 FROM attempts WHERE attempt_id = ?1 LIMIT 1",
                params![attempt_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            bail!("attempt not found: {attempt_id}");
        }
        rt.storage
            .record_event(now_ms(), &SyncEventPayload::ErrorTag { attempt_id, tag })?;
        Ok(())
    })
}

pub fn get_diagnostics(window_days: u32) -> Result<DiagnosticDashboardDto> {
    with_rw(move |rt| Ok(build_dashboard(&rt.storage.conn, now_ms(), window_days)?.into()))
}

/// Human-readable syllabus topic titles from `content.topics` (source: syllabus.yaml).
pub fn get_topic_titles() -> Result<Vec<TopicTitleDto>> {
    with_ro(|conn| {
        let mut stmt = conn.prepare_cached("SELECT id, title FROM topics ORDER BY id ASC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TopicTitleDto {
                    id: r.get(0)?,
                    title: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn get_topic_question_ids(topic_id: String, limit: u32) -> Result<Vec<String>> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM questions
             WHERE topic_id = ?1 AND gradeable = 1 AND deprecated_2027 = 0
             ORDER BY year DESC, id ASC LIMIT ?2",
        )?;
        let ids = stmt
            .query_map(params![topic_id, i64::from(limit)], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    })
}

pub fn search_offline(query: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    let expr = sanitize_fts5_query(&query);
    if expr.is_empty() {
        return Ok(Vec::new());
    }
    let needle = query.split_whitespace().next().unwrap_or("");
    let needle_lower = if needle.is_ascii() {
        String::new()
    } else {
        needle.to_lowercase()
    };
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT entity_type, entity_id, topic_id, title, body
             FROM search_fts
             WHERE search_fts MATCH ?1
             ORDER BY rank, entity_id ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![expr, i64::from(limit)], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let hits = rows
            .into_iter()
            .map(|(entity_type, entity_id, topic_id, title, body)| {
                let snippet = extract_snippet_with_lower(&body, needle, &needle_lower);
                SearchHitDto {
                    entity_type,
                    entity_id,
                    topic_id,
                    title,
                    snippet,
                }
            })
            .collect();
        Ok(hits)
    })
}

/// Recent tagged or wrong attempts for the Mistakes & History screen.
pub fn get_mistakes(
    window_days: u32,
    error_tag: Option<String>,
    limit: u32,
) -> Result<Vec<MistakeRowDto>> {
    if let Some(ref tag) = error_tag {
        ErrorCategory::from_str(tag)?;
    }
    with_rw(move |rt| {
        let cutoff = now_ms().saturating_sub(i64::from(window_days).saturating_mul(MS_PER_DAY_MS));
        let mut stmt = rt.storage.conn.prepare_cached(
            "SELECT a.attempt_id, a.item_id, a.topic_id,
                    COALESCE(t.title, a.topic_id) AS topic_title,
                    COALESCE(q.source_label, a.item_id) AS source_label,
                    a.q_type, a.score_delta, a.confidence, a.error_tag,
                    a.elapsed_ms, a.attempted_at_ms,
                    (a.confidence = 'SURE' AND a.is_correct = 0 AND a.is_skipped = 0) AS false_mastery
             FROM attempts a
             LEFT JOIN content.topics t ON t.id = a.topic_id
             LEFT JOIN content.questions q ON q.id = a.item_id
             WHERE a.attempted_at_ms >= ?1
               AND (
                    (?2 IS NOT NULL AND a.error_tag = ?2)
                    OR (?2 IS NULL AND (a.is_correct = 0 OR a.error_tag IS NOT NULL))
               )
             ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(
                params![cutoff, error_tag.as_deref(), i64::from(limit)],
                |r| {
                    Ok(MistakeRowDto {
                        attempt_id: r.get(0)?,
                        item_id: r.get(1)?,
                        topic_id: r.get(2)?,
                        topic_title: r.get(3)?,
                        source_label: r.get(4)?,
                        q_type: r.get(5)?,
                        score_delta: r.get(6)?,
                        confidence: r.get(7)?,
                        error_tag: r.get(8)?,
                        elapsed_ms: r.get(9)?,
                        attempted_at_ms: r.get(10)?,
                        false_mastery: r.get::<_, i64>(11)? != 0,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// Starts a deterministic sprint session recorded in `sync_events` and projected into `mock_sessions`.
pub fn start_sprint_session(mode: String) -> Result<String> {
    let valid_mode = parse_session_mode(&mode)?.to_string();
    let ts_ms = now_ms();
    with_rw(move |rt| {
        let session_id = ulid::Ulid::generate().to_string();
        rt.storage.record_event(
            ts_ms,
            &SyncEventPayload::SessionStarted {
                session_id: session_id.clone(),
                mode: valid_mode,
            },
        )?;
        Ok(session_id)
    })
}

/// Finalizes a sprint session by aggregating its recorded attempts from SQLite.
pub fn finish_sprint_session(session_id: String) -> Result<()> {
    let ts_ms = now_ms();
    with_rw(move |rt| {
        let exists: Option<i64> = rt
            .storage
            .conn
            .query_row(
                "SELECT 1 FROM mock_sessions WHERE session_id = ?1 LIMIT 1",
                params![session_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            bail!("session not found: {session_id}");
        }
        let (total_score, neg_bleed) = aggregate_session_scores(&rt.storage.conn, &session_id)?;
        rt.storage.record_event(
            ts_ms,
            &SyncEventPayload::SessionFinished {
                session_id,
                total_score,
                neg_bleed,
            },
        )?;
        Ok(())
    })
}

/// Completed sprint sessions with per-session attempt aggregates.
pub fn get_sprint_history(limit: u32) -> Result<Vec<SprintHistoryRowDto>> {
    with_rw(move |rt| {
        let sql = format!(
            "SELECT s.session_id, s.mode, s.started_at_ms, s.finished_at_ms,
                    COALESCE(s.total_score, 0.0), COALESCE(s.neg_bleed, 0.0),
                    COUNT(a.attempt_id),
                    COALESCE(SUM(a.is_correct), 0),
                    COALESCE(SUM(a.is_skipped), 0),
                    COALESCE(SUM(CASE WHEN a.is_correct = 0 AND a.is_skipped = 0 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(a.elapsed_ms), 0)
             FROM mock_sessions s
             JOIN attempts a ON a.session_id = s.session_id
             WHERE {COMPLETED_NON_EMPTY_SESSION_PREDICATE}
             GROUP BY s.session_id
             ORDER BY s.started_at_ms DESC
             LIMIT ?1"
        );
        let mut stmt = rt.storage.conn.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(params![i64::from(limit)], |r| {
                Ok(SprintHistoryRowDto {
                    session_id: r.get(0)?,
                    mode: r.get(1)?,
                    started_at_ms: r.get(2)?,
                    finished_at_ms: r.get(3)?,
                    total_score: r.get(4)?,
                    neg_bleed: r.get(5)?,
                    total_questions: r.get(6)?,
                    correct: r.get(7)?,
                    skipped: r.get(8)?,
                    wrong: r.get(9)?,
                    elapsed_ms: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// All local user preferences from `user_prefs`.
pub fn get_user_prefs() -> Result<Vec<UserPrefDto>> {
    with_rw(|rt| {
        let mut stmt = rt
            .storage
            .conn
            .prepare_cached("SELECT key, val_json FROM user_prefs ORDER BY key ASC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(UserPrefDto {
                    key: r.get(0)?,
                    val_json: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// Persists a local user preference via the deterministic event log.
pub fn set_user_pref(key: String, val_json: String) -> Result<()> {
    if key.is_empty() || key.len() > 128 {
        bail!("invalid pref key");
    }
    serde_json::from_str::<serde_json::Value>(&val_json).context("val_json must be valid JSON")?;
    with_rw(move |rt| {
        rt.storage
            .record_event(now_ms(), &SyncEventPayload::PrefUpdated { key, val_json })?;
        Ok(())
    })
}

/// Local JSON snapshot of FSRS state, attempts, sessions and preferences (offline export).
pub fn export_user_data() -> Result<String> {
    with_rw(|rt| build_export_json(&mut rt.storage.conn))
}

/// Clears local review history and mistake tags in a single atomic transaction
/// while preserving the offline corpus, exam date, and onboarding completion flag.
pub fn reset_progress() -> Result<()> {
    with_rw(|rt| {
        let exam_date = read_exam_date_pref(&rt.storage.conn)?;
        let onboarding_done: Option<String> = rt
            .storage
            .conn
            .query_row(
                "SELECT val_json FROM user_prefs WHERE key = ?1",
                params![ONBOARDING_DONE_PREF_KEY],
                |r| r.get(0),
            )
            .optional()?;
        let ts = now_ms();
        let device_id = rt.storage.device_id.clone();
        let tx = rt.storage.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM attempts;
             DELETE FROM fsrs_states;
             DELETE FROM topic_fsrs_states;
             DELETE FROM mock_sessions;
             DELETE FROM user_prefs;
             DELETE FROM sync_events;",
        )?;
        for (key, val_json_opt) in [
            (
                EXAM_DATE_PREF_KEY,
                exam_date
                    .map(|iso| serde_json::to_string(&iso))
                    .transpose()?,
            ),
            (ONBOARDING_DONE_PREF_KEY, onboarding_done),
        ] {
            if let Some(val_json) = val_json_opt {
                let payload = SyncEventPayload::PrefUpdated {
                    key: key.into(),
                    val_json,
                };
                let event_id = ulid::Ulid::generate().to_string();
                let payload_json = serde_json::to_string(&payload)?;
                tx.execute(
                    "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![event_id, device_id, payload.event_type(), payload_json, ts],
                )?;
                StorageEngine::project_event(&tx, ts, &payload)?;
            }
        }
        tx.commit()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::extract_snippet;

    #[test]
    fn parse_exam_date_is_strict_and_ist_morning() {
        // 2027-02-07 04:00:00 UTC == 09:30:00 IST == 1_801_972_800_000 ms since Unix epoch.
        let ms = parse_exam_date_ms("2027-02-07").unwrap();
        assert_eq!(ms, 1_801_972_800_000);
        assert!(parse_exam_date_ms("2024-02-29").is_ok());
        assert!(parse_exam_date_ms("2000-02-29").is_ok());
        for bad in [
            "",
            "2027-2-7",
            " 2027-02-07",
            "2027-02-07 ",
            "2027/02/07",
            "2027-00-10",
            "2027-13-01",
            "2027-02-00",
            "2027-02-30",
            "2025-02-29",
            "2100-02-29",
        ] {
            assert!(
                parse_exam_date_ms(bad).is_err(),
                "expected error for {bad:?}"
            );
        }
    }

    #[test]
    fn parse_confidence_and_error_tag_validate_exact_strings() {
        assert_eq!(
            ConfidenceLevel::from_str("SURE").unwrap(),
            ConfidenceLevel::Sure
        );
        assert_eq!(
            ConfidenceLevel::from_str("FIFTY").unwrap(),
            ConfidenceLevel::Fifty
        );
        assert_eq!(
            ConfidenceLevel::from_str("GUESS").unwrap(),
            ConfidenceLevel::Guess
        );
        for bad in ["", "sure", "MAYBE", "SURE "] {
            assert!(
                ConfidenceLevel::from_str(bad).is_err(),
                "bad confidence {bad:?}"
            );
        }

        for (raw, expected) in [
            ("CONCEPT_GAP", ErrorCategory::ConceptGap),
            ("FORGOT_FORMULA", ErrorCategory::ForgotFormula),
            ("SILLY_CALC", ErrorCategory::SillyCalc),
            ("MISREAD", ErrorCategory::Misread),
            ("MSQ_PARTIAL", ErrorCategory::MsqPartial),
            ("TIME_PRESSURE", ErrorCategory::TimePressure),
        ] {
            assert_eq!(ErrorCategory::from_str(raw).unwrap(), expected);
        }
        for bad in ["", "concept_gap", "CONCEPT_GAP\"", "UNKNOWN"] {
            assert!(
                ErrorCategory::from_str(bad).is_err(),
                "bad error_tag {bad:?}"
            );
        }
    }

    #[test]
    fn sanitize_fts5_query_handles_keywords_quotes_and_punctuation() {
        assert_eq!(sanitize_fts5_query(""), "");
        assert_eq!(sanitize_fts5_query("   \"\"  "), "");
        assert_eq!(
            sanitize_fts5_query("cache memory"),
            "\"cache\"* \"memory\"*"
        );
        assert_eq!(
            sanitize_fts5_query("OR \"C++\" a:b"),
            "\"OR\"* \"C++\"* \"a:b\"*"
        );
    }

    #[test]
    fn extract_snippet_never_panics_on_multibyte_utf8() {
        assert_eq!(extract_snippet("", "cache"), "");
        assert_eq!(
            extract_snippet("plain ascii text", "ascii"),
            "plain ascii text"
        );

        let prefix = "a".repeat(39) + "→";
        let suffix = "b".repeat(73) + "≥" + &"c".repeat(20);
        let body = format!("{prefix}cache{suffix}");
        let snip = extract_snippet(&body, "cache");
        assert!(snip.contains("cache"));
        assert!(snip.is_char_boundary(snip.len()));

        let turkish = format!("{}cache{}", "İ".repeat(60), "αβγ".repeat(50));
        let snip_tr = extract_snippet(&turkish, "cache");
        assert!(snip_tr.contains("cache"));

        let long_mb = "Σλ→".repeat(60);
        let fallback = extract_snippet(&long_mb, "notpresent");
        assert_eq!(fallback.chars().count(), 100);
    }
}
