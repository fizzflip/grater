//! Coarse async commands bridging Flutter to Rust core.
//!
//! All reads/writes hit local SQLite with 0 ms latency; no network or LLM calls.
//! Return types are local DTOs so FRB generates Dart value classes (not opaque handles).

use anyhow::{Context, Result, bail};
use fsrs::FSRS;
use gate_analytics::{
    BleedRow, CalibrationRow, DetoxPrescription, DiagnosticDashboard, QuadrantRow, RoiRow,
    build_dashboard,
};
use gate_domain::{ConfidenceLevel, ErrorCategory, MS_PER_DAY_MS, SyncEventPayload, now_ms};
use gate_scheduler::{
    AttemptRequest, AttemptVerdict, DailyPlan, PlanBucket, PlannedItem, UserResponse,
    build_daily_plan, evaluate_and_schedule,
};
use gate_storage::StorageEngine;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};

struct EngineRuntime {
    storage: StorageEngine,
    fsrs: FSRS,
    exam_ms: i64,
}

static RUNTIME: OnceLock<Arc<Mutex<Option<EngineRuntime>>>> = OnceLock::new();

fn runtime_arc() -> Arc<Mutex<Option<EngineRuntime>>> {
    Arc::clone(RUNTIME.get_or_init(|| Arc::new(Mutex::new(None))))
}

async fn with_runtime<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&mut EngineRuntime) -> Result<T> + Send + 'static,
{
    let rt_mutex = runtime_arc();
    tokio::task::spawn_blocking(move || {
        let mut guard = rt_mutex
            .lock()
            .map_err(|_| anyhow::anyhow!("engine runtime mutex poisoned"))?;
        let rt = guard.as_mut().context("engine not initialized")?;
        f(rt)
    })
    .await
    .context("engine worker task failed")?
}

// ---------- Dart-facing DTOs ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionDetailDto {
    pub id: String,
    pub topic_id: String,
    pub q_type: String,
    /// `None` on legacy upstream questions without marks; gradeable rows are always `Some(1 | 2)`.
    pub marks: Option<i64>,
    pub neg_marks: f64,
    pub expected_secs: i64,
    pub source_label: String,
    pub year: i64,
    pub answer_source: String,
    pub gradeable: bool,
    pub deprecated_2027: bool,
    pub prompt_ast: String,
    pub options_json: Option<String>,
    pub hints_ast: Option<String>,
    pub solution_ast: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicTitleDto {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub entity_type: String,
    pub entity_id: String,
    pub topic_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanBucketDto {
    DecayRescue,
    PrereqRemediation,
    RoiFrontier,
    Detox,
}

impl From<PlanBucket> for PlanBucketDto {
    fn from(b: PlanBucket) -> Self {
        match b {
            PlanBucket::DecayRescue => Self::DecayRescue,
            PlanBucket::PrereqRemediation => Self::PrereqRemediation,
            PlanBucket::RoiFrontier => Self::RoiFrontier,
            PlanBucket::Detox => Self::Detox,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedItemDto {
    pub item_id: String,
    pub item_scope: String,
    pub topic_id: String,
    pub bucket: PlanBucketDto,
    pub est_secs: u32,
    pub rationale: String,
}

impl From<PlannedItem> for PlannedItemDto {
    fn from(i: PlannedItem) -> Self {
        Self {
            item_id: i.item_id,
            item_scope: i.item_scope,
            topic_id: i.topic_id,
            bucket: i.bucket.into(),
            est_secs: i.est_secs,
            rationale: i.rationale,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyPlanDto {
    pub days_to_exam: i64,
    pub target_retention: f32,
    pub budget_mins: u32,
    pub total_est_mins: u32,
    pub items: Vec<PlannedItemDto>,
}

impl From<DailyPlan> for DailyPlanDto {
    fn from(p: DailyPlan) -> Self {
        Self {
            days_to_exam: p.days_to_exam,
            target_retention: p.target_retention,
            budget_mins: p.budget_mins,
            total_est_mins: p.total_est_mins,
            items: p.items.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttemptVerdictDto {
    pub attempt_id: String,
    pub is_correct: bool,
    pub is_skipped: bool,
    pub score_delta: f64,
    pub fsrs_rating: u8,
    pub false_mastery: bool,
    pub next_interval_days: f32,
    pub next_due_ms: i64,
    pub correct_answer_display: String,
}

impl From<AttemptVerdict> for AttemptVerdictDto {
    fn from(v: AttemptVerdict) -> Self {
        Self {
            attempt_id: v.attempt_id,
            is_correct: v.is_correct,
            is_skipped: v.is_skipped,
            score_delta: v.score_delta,
            fsrs_rating: v.fsrs_rating,
            false_mastery: v.false_mastery,
            next_interval_days: v.next_interval_days,
            next_due_ms: v.next_due_ms,
            correct_answer_display: v.correct_answer_display,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetoxPrescriptionDto {
    SkipDiscipline,
    MsqDeconstructor,
    CalcSprint,
    SpeedLadder,
}

impl From<DetoxPrescription> for DetoxPrescriptionDto {
    fn from(d: DetoxPrescription) -> Self {
        match d {
            DetoxPrescription::SkipDiscipline => Self::SkipDiscipline,
            DetoxPrescription::MsqDeconstructor => Self::MsqDeconstructor,
            DetoxPrescription::CalcSprint => Self::CalcSprint,
            DetoxPrescription::SpeedLadder => Self::SpeedLadder,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BleedRowDto {
    pub topic_id: String,
    pub neg_mistakes: u32,
    pub marks_bled: f64,
    pub reckless_guesses: u32,
}

impl From<BleedRow> for BleedRowDto {
    fn from(r: BleedRow) -> Self {
        Self {
            topic_id: r.topic_id,
            neg_mistakes: r.neg_mistakes,
            marks_bled: r.marks_bled,
            reckless_guesses: r.reckless_guesses,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadrantRowDto {
    pub topic_id: String,
    pub attempts_n: u32,
    pub accuracy_pct: f64,
    pub speed_ratio: f64,
    pub quadrant: String,
}

impl From<QuadrantRow> for QuadrantRowDto {
    fn from(r: QuadrantRow) -> Self {
        Self {
            topic_id: r.topic_id,
            attempts_n: r.attempts_n,
            accuracy_pct: r.accuracy_pct,
            speed_ratio: r.speed_ratio,
            quadrant: r.quadrant,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationRowDto {
    pub confidence: String,
    pub total: u32,
    pub actual_acc_pct: f64,
    pub false_mastery_hits: u32,
}

impl From<CalibrationRow> for CalibrationRowDto {
    fn from(r: CalibrationRow) -> Self {
        Self {
            confidence: r.confidence,
            total: r.total,
            actual_acc_pct: r.actual_acc_pct,
            false_mastery_hits: r.false_mastery_hits,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoiRowDto {
    pub topic_id: String,
    pub domain: String,
    pub cs_weight: f64,
    pub mastery: f64,
    pub roi_marks_per_hr: f64,
}

impl From<RoiRow> for RoiRowDto {
    fn from(r: RoiRow) -> Self {
        Self {
            topic_id: r.topic_id,
            domain: r.domain,
            cs_weight: r.cs_weight,
            mastery: r.mastery,
            roi_marks_per_hr: r.roi_marks_per_hr,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MistakeRowDto {
    pub attempt_id: String,
    pub item_id: String,
    pub topic_id: String,
    pub topic_title: String,
    pub source_label: String,
    pub q_type: String,
    pub score_delta: f64,
    pub confidence: String,
    pub error_tag: Option<String>,
    pub elapsed_ms: i64,
    pub attempted_at_ms: i64,
    pub false_mastery: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SprintHistoryRowDto {
    pub session_id: String,
    pub mode: String,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub total_score: f64,
    pub neg_bleed: f64,
    pub total_questions: i64,
    pub correct: i64,
    pub skipped: i64,
    pub wrong: i64,
    pub elapsed_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPrefDto {
    pub key: String,
    pub val_json: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticDashboardDto {
    pub bleed: Vec<BleedRowDto>,
    pub quadrants: Vec<QuadrantRowDto>,
    pub calibration: Vec<CalibrationRowDto>,
    pub top_roi: Vec<RoiRowDto>,
    pub recommended_detox: DetoxPrescriptionDto,
    pub detox_reason: String,
}

impl From<DiagnosticDashboard> for DiagnosticDashboardDto {
    fn from(d: DiagnosticDashboard) -> Self {
        Self {
            bleed: d.bleed.into_iter().map(Into::into).collect(),
            quadrants: d.quadrants.into_iter().map(Into::into).collect(),
            calibration: d.calibration.into_iter().map(Into::into).collect(),
            top_roi: d.top_roi.into_iter().map(Into::into).collect(),
            recommended_detox: d.recommended_detox.into(),
            detox_reason: d.detox_reason,
        }
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Howard Hinnant's `days_from_civil`: days since Unix epoch (1970-01-01).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64; // [0, 399]
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe as i64 - 719_468
}

fn parse_exam_date_ms(exam_date_iso: &str) -> Result<i64> {
    let b = exam_date_iso.as_bytes();
    let canonical = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !canonical {
        bail!("exam_date_iso must be YYYY-MM-DD");
    }
    let year: i64 = exam_date_iso[0..4].parse()?;
    let month: u32 = exam_date_iso[5..7].parse()?;
    let day: u32 = exam_date_iso[8..10].parse()?;
    let max_day = days_in_month(year, month);
    if max_day == 0 || day == 0 || day > max_day {
        bail!("exam_date_iso must be a valid calendar date (YYYY-MM-DD)");
    }
    // 09:30 IST = 04:00 UTC
    Ok(days_from_civil(year, month, day) * 86_400_000 + 4 * 3_600_000)
}

fn parse_confidence(raw: &str) -> Result<ConfidenceLevel> {
    match raw {
        "SURE" => Ok(ConfidenceLevel::Sure),
        "FIFTY" => Ok(ConfidenceLevel::Fifty),
        "GUESS" => Ok(ConfidenceLevel::Guess),
        other => bail!("invalid confidence: {other}"),
    }
}

fn parse_error_tag(raw: &str) -> Result<ErrorCategory> {
    match raw {
        "CONCEPT_GAP" => Ok(ErrorCategory::ConceptGap),
        "FORGOT_FORMULA" => Ok(ErrorCategory::ForgotFormula),
        "SILLY_CALC" => Ok(ErrorCategory::SillyCalc),
        "MISREAD" => Ok(ErrorCategory::Misread),
        "MSQ_PARTIAL" => Ok(ErrorCategory::MsqPartial),
        "TIME_PRESSURE" => Ok(ErrorCategory::TimePressure),
        other => bail!("invalid error_tag: {other}"),
    }
}

/// Builds a char-boundary-safe snippet around the first case-insensitive match.
fn extract_snippet(body: &str, needle: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    let chars: Vec<(usize, char)> = body.char_indices().collect();
    if !needle.is_empty() {
        let needle_lower = needle.to_lowercase();
        let mut lower_buf = String::with_capacity(body.len());
        // Map every byte in lower_buf back to its originating char index in body
        // so 1->N lowercase expansions (e.g. Turkish 'İ') never skew the window.
        let mut orig_char_at_lower_byte: Vec<usize> = Vec::with_capacity(body.len());
        for (ci, &(_, ch)) in chars.iter().enumerate() {
            for lc in ch.to_lowercase() {
                let mut enc = [0u8; 4];
                let s = lc.encode_utf8(&mut enc);
                lower_buf.push_str(s);
                orig_char_at_lower_byte.extend(std::iter::repeat_n(ci, s.len()));
            }
        }
        if let Some(byte_pos) = lower_buf.find(&needle_lower) {
            let char_pos = orig_char_at_lower_byte[byte_pos];
            let start_char = char_pos.saturating_sub(40);
            let end_char = (char_pos + 80).min(chars.len());
            let start_byte = chars.get(start_char).map_or(0, |(i, _)| *i);
            let end_byte = chars.get(end_char).map_or(body.len(), |(i, _)| *i);
            return format!(
                "{}{}{}",
                if start_char > 0 { "..." } else { "" },
                body[start_byte..end_byte].trim(),
                if end_char < chars.len() { "..." } else { "" }
            );
        }
    }
    let end_byte = chars.get(100).map_or(body.len(), |(i, _)| *i);
    body[..end_byte].to_string()
}

// ---------- Commands ----------

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

const EXAM_DATE_PREF_KEY: &str = "exam_date_iso";
const ONBOARDING_DONE_PREF_KEY: &str = "onboarding_done";

fn parse_session_mode(raw: &str) -> Result<&'static str> {
    match raw {
        "DAILY_SPRINT" => Ok("DAILY_SPRINT"),
        "TOPIC_DRILL" => Ok("TOPIC_DRILL"),
        "FULL_CBT" => Ok("FULL_CBT"),
        "DETOX" => Ok("DETOX"),
        other => bail!("invalid session mode: {other}"),
    }
}

fn read_exam_date_pref(conn: &rusqlite::Connection) -> Result<Option<String>> {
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

/// Opens user_state.db, attaches read-only content.db and loads the exam date.
/// Pass an empty `exam_date_iso` to use the persisted user pref (or no date if unset);
/// a non-empty `YYYY-MM-DD` is validated and saved. 09:30 IST = 04:00 UTC.
pub async fn init_engine(
    user_db_path: String,
    content_db_path: String,
    device_id: String,
    exam_date_iso: String,
) -> Result<String> {
    let rt_mutex = runtime_arc();
    tokio::task::spawn_blocking(move || {
        let mut storage = StorageEngine::open(
            std::path::Path::new(&user_db_path),
            std::path::Path::new(&content_db_path),
            device_id,
        )?;
        finalize_orphaned_sessions(&mut storage, now_ms())?;

        // Strict date validation: only an exactly empty string means "use saved pref".
        let provided = exam_date_iso.as_str();
        let exam_ms = if provided.is_empty() {
            match read_exam_date_pref(&storage.conn)? {
                Some(iso) => parse_exam_date_ms(&iso)?,
                None => i64::MAX, // no exam date set -> ratchet stays at 0.88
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

        let mut guard = rt_mutex
            .lock()
            .map_err(|_| anyhow::anyhow!("engine runtime mutex poisoned"))?;
        *guard = Some(EngineRuntime {
            storage,
            fsrs: FSRS::default(),
            exam_ms,
        });
        Ok("ready".into())
    })
    .await
    .context("engine worker task failed")?
}

/// Sets the user's GATE exam date (`YYYY-MM-DD`) and persists it in `user_prefs`.
pub async fn set_exam_date(exam_date_iso: String) -> Result<String> {
    let ms = parse_exam_date_ms(&exam_date_iso)?;
    with_runtime(move |rt| {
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
    .await
}

/// Returns the saved exam date (`YYYY-MM-DD`), or None if not yet chosen.
pub async fn get_exam_date() -> Result<Option<String>> {
    with_runtime(|rt| read_exam_date_pref(&rt.storage.conn)).await
}

pub async fn get_daily_plan(budget_mins: u32) -> Result<DailyPlanDto> {
    with_runtime(move |rt| {
        Ok(build_daily_plan(
            &rt.storage.conn,
            &rt.fsrs,
            budget_mins,
            now_ms(),
            rt.exam_ms,
        )?
        .into())
    })
    .await
}

pub async fn get_question_detail(question_id: String) -> Result<QuestionDetailDto> {
    with_runtime(move |rt| {
        rt.storage
            .conn
            .query_row(
                "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs,
                        source_label, year, answer_source, gradeable, deprecated_2027,
                        prompt_ast, options_json, hints_ast, solution_ast
                 FROM content.questions WHERE id = ?1",
                params![question_id],
                |r| {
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
                        hints_ast: r.get(13)?,
                        solution_ast: r.get(14)?,
                    })
                },
            )
            .with_context(|| format!("question not found: {question_id}"))
    })
    .await
}

/// Returns the formatted canonical answer string for read-only reference lookup
/// (`None` when `answer_json` is NULL). Kept separate from `QuestionDetailDto` so
/// active Sprint questions never receive answers prior to submission.
pub async fn get_question_answer(question_id: String) -> Result<Option<String>> {
    with_runtime(move |rt| {
        let answer_json: Option<String> = rt
            .storage
            .conn
            .query_row(
                "SELECT answer_json FROM content.questions WHERE id = ?1",
                params![question_id],
                |r| r.get(0),
            )
            .with_context(|| format!("question not found: {question_id}"))?;
        let Some(raw) = answer_json else {
            return Ok(None);
        };
        let spec: gate_domain::AnswerSpec = serde_json::from_str(&raw)
            .with_context(|| format!("parsing answer_json for {question_id}"))?;
        Ok(Some(spec.format_display()))
    })
    .await
}

pub async fn get_asset_bytes(asset_id: String) -> Result<(String, Vec<u8>)> {
    with_runtime(move |rt| {
        let (mime, encoding, data): (String, String, Vec<u8>) = rt
            .storage
            .conn
            .query_row(
                "SELECT mime_type, encoding, data FROM content.assets WHERE asset_id = ?1",
                params![asset_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .with_context(|| format!("asset not found: {asset_id}"))?;
        let bytes = match encoding.as_str() {
            "raw" => data,
            "zstd" => zstd::decode_all(data.as_slice()).context("decompressing zstd asset")?,
            other => bail!("unsupported asset encoding: {other}"),
        };
        Ok((mime, bytes))
    })
    .await
}

/// Grades a response, updates FSRS-7 state and appends an immutable attempt event.
/// `response_json` is a serialized `gate_scheduler::UserResponse`; `confidence_str`
/// is one of `SURE`, `FIFTY`, `GUESS`.
pub async fn submit_attempt(
    session_id: Option<String>,
    item_id: String,
    response_json: String,
    confidence_str: String,
    elapsed_ms: u64,
) -> Result<AttemptVerdictDto> {
    let response: UserResponse =
        serde_json::from_str(&response_json).context("invalid response_json")?;
    let confidence = parse_confidence(&confidence_str)?;
    let ts_ms = now_ms();
    with_runtime(move |rt| {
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
    .await
}

pub async fn tag_attempt_error(attempt_id: String, error_tag: String) -> Result<()> {
    let tag = parse_error_tag(&error_tag)?;
    with_runtime(move |rt| {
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
    .await
}

pub async fn get_diagnostics(window_days: u32) -> Result<DiagnosticDashboardDto> {
    with_runtime(move |rt| Ok(build_dashboard(&rt.storage.conn, now_ms(), window_days)?.into()))
        .await
}

/// Human-readable syllabus topic titles from `content.topics` (source: syllabus.yaml).
pub async fn get_topic_titles() -> Result<Vec<TopicTitleDto>> {
    with_runtime(|rt| {
        let mut stmt = rt
            .storage
            .conn
            .prepare("SELECT id, title FROM content.topics ORDER BY id ASC")?;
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
    .await
}

pub async fn get_topic_question_ids(topic_id: String, limit: u32) -> Result<Vec<String>> {
    with_runtime(move |rt| {
        let mut stmt = rt.storage.conn.prepare(
            "SELECT id FROM content.questions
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
    .await
}

/// Sanitizes user text into a safe FTS5 prefix MATCH expression.
fn sanitize_fts5_query(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| tok.replace('"', ""))
        .filter(|tok| !tok.is_empty())
        .map(|tok| format!("\"{tok}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub async fn search_offline(query: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    let expr = sanitize_fts5_query(&query);
    if expr.is_empty() {
        return Ok(Vec::new());
    }
    with_runtime(move |rt| {
        // Order by FTS5 BM25 `rank` (supported on attached DBs; schema-qualified
        // `bm25(content.search_fts)` is rejected by SQLite) and build UTF-8-safe
        // snippets in Rust.
        let mut stmt = rt.storage.conn.prepare(
            "SELECT entity_type, entity_id, topic_id, title, body
             FROM content.search_fts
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
        let needle = query.split_whitespace().next().unwrap_or("");
        let hits = rows
            .into_iter()
            .map(|(entity_type, entity_id, topic_id, title, body)| {
                let snippet = extract_snippet(&body, needle);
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
    .await
}

/// Recent tagged or wrong attempts for the Mistakes & History screen.
pub async fn get_mistakes(
    window_days: u32,
    error_tag: Option<String>,
    limit: u32,
) -> Result<Vec<MistakeRowDto>> {
    if let Some(ref tag) = error_tag {
        parse_error_tag(tag)?;
    }
    with_runtime(move |rt| {
        let cutoff = now_ms().saturating_sub(i64::from(window_days).saturating_mul(MS_PER_DAY_MS));
        let tag = error_tag.as_deref();
        let mut stmt = rt.storage.conn.prepare(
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
               AND (a.is_correct = 0 OR a.error_tag IS NOT NULL)
               AND (?2 IS NULL OR a.error_tag = ?2)
             ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![cutoff, tag, i64::from(limit)], |r| {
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
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
    .await
}

/// Starts a deterministic sprint session recorded in `sync_events` and projected into `mock_sessions`.
pub async fn start_sprint_session(mode: String) -> Result<String> {
    let valid_mode = parse_session_mode(&mode)?.to_string();
    let ts_ms = now_ms();
    with_runtime(move |rt| {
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
    .await
}

fn aggregate_session_scores(conn: &rusqlite::Connection, session_id: &str) -> Result<(f64, f64)> {
    let (total_score, neg_bleed): (f64, f64) = conn.query_row(
        "SELECT
            COALESCE(SUM(score_delta), 0.0),
            COALESCE(ABS(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 THEN score_delta ELSE 0.0 END)), 0.0)
         FROM attempts
         WHERE session_id = ?1",
        params![session_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((total_score, neg_bleed))
}

/// Closes unfinished sessions that recorded at least one attempt before a prior
/// process exit (e.g. Android task swipe, force-stop, or desktop kill).
/// Empty 0-attempt stubs are left unfinalized so Sprint History stays clean.
fn finalize_orphaned_sessions(storage: &mut StorageEngine, ts_ms: i64) -> Result<()> {
    let orphans: Vec<String> = {
        let mut stmt = storage.conn.prepare(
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

/// Finalizes a sprint session by aggregating its recorded attempts from SQLite.
pub async fn finish_sprint_session(session_id: String) -> Result<()> {
    let ts_ms = now_ms();
    with_runtime(move |rt| {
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
    .await
}

/// Completed sprint sessions with per-session attempt aggregates.
pub async fn get_sprint_history(limit: u32) -> Result<Vec<SprintHistoryRowDto>> {
    with_runtime(move |rt| {
        let mut stmt = rt.storage.conn.prepare(
            "SELECT s.session_id, s.mode, s.started_at_ms, s.finished_at_ms,
                    COALESCE(s.total_score, 0.0), COALESCE(s.neg_bleed, 0.0),
                    COUNT(a.attempt_id),
                    COALESCE(SUM(a.is_correct), 0),
                    COALESCE(SUM(a.is_skipped), 0),
                    COALESCE(SUM(CASE WHEN a.is_correct = 0 AND a.is_skipped = 0 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(a.elapsed_ms), 0)
             FROM mock_sessions s
             LEFT JOIN attempts a ON a.session_id = s.session_id
             WHERE s.finished_at_ms IS NOT NULL
             GROUP BY s.session_id
             HAVING COUNT(a.attempt_id) > 0
             ORDER BY s.started_at_ms DESC
             LIMIT ?1",
        )?;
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
    .await
}

/// All local user preferences from `user_prefs`.
pub async fn get_user_prefs() -> Result<Vec<UserPrefDto>> {
    with_runtime(|rt| {
        let mut stmt = rt
            .storage
            .conn
            .prepare("SELECT key, val_json FROM user_prefs ORDER BY key ASC")?;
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
    .await
}

/// Persists a local user preference via the deterministic event log.
pub async fn set_user_pref(key: String, val_json: String) -> Result<()> {
    if key.is_empty() || key.len() > 128 {
        bail!("invalid pref key");
    }
    serde_json::from_str::<serde_json::Value>(&val_json).context("val_json must be valid JSON")?;
    with_runtime(move |rt| {
        rt.storage
            .record_event(now_ms(), &SyncEventPayload::PrefUpdated { key, val_json })?;
        Ok(())
    })
    .await
}

/// Local JSON snapshot of FSRS state, attempts, sessions and preferences (offline export).
pub async fn export_user_data() -> Result<String> {
    with_runtime(|rt| {
        let conn = &rt.storage.conn;
        let mut stmt = conn.prepare("SELECT key, val_json FROM user_prefs ORDER BY key ASC")?;
        let prefs: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT item_id, item_scope, stability, stability_fast, difficulty, due_at_ms,
                    last_review_ms, reps, lapses, false_mastery_flag
             FROM fsrs_states ORDER BY item_id ASC",
        )?;
        let fsrs: Vec<serde_json::Value> = stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "item_id": r.get::<_, String>(0)?,
                    "scope": r.get::<_, String>(1)?,
                    "stability": r.get::<_, f64>(2)?,
                    "stability_fast": r.get::<_, f64>(3)?,
                    "difficulty": r.get::<_, f64>(4)?,
                    "due_at_ms": r.get::<_, i64>(5)?,
                    "last_review_ms": r.get::<_, i64>(6)?,
                    "reps": r.get::<_, i64>(7)?,
                    "lapses": r.get::<_, i64>(8)?,
                    "false_mastery_flag": r.get::<_, i64>(9)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
                    is_correct, is_skipped, elapsed_ms, expected_ms, confidence, error_tag,
                    fsrs_rating, attempted_at_ms
             FROM attempts ORDER BY attempted_at_ms ASC, attempt_id ASC",
        )?;
        let attempts: Vec<serde_json::Value> = stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "attempt_id": r.get::<_, String>(0)?,
                    "session_id": r.get::<_, Option<String>>(1)?,
                    "item_id": r.get::<_, String>(2)?,
                    "topic_id": r.get::<_, String>(3)?,
                    "q_type": r.get::<_, String>(4)?,
                    "marks": r.get::<_, i64>(5)?,
                    "score_delta": r.get::<_, f64>(6)?,
                    "is_correct": r.get::<_, i64>(7)?,
                    "is_skipped": r.get::<_, i64>(8)?,
                    "elapsed_ms": r.get::<_, i64>(9)?,
                    "expected_ms": r.get::<_, i64>(10)?,
                    "confidence": r.get::<_, String>(11)?,
                    "error_tag": r.get::<_, Option<String>>(12)?,
                    "fsrs_rating": r.get::<_, i64>(13)?,
                    "attempted_at_ms": r.get::<_, i64>(14)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = conn.prepare(
            "SELECT session_id, mode, started_at_ms, finished_at_ms, total_score, neg_bleed
             FROM mock_sessions ORDER BY started_at_ms ASC",
        )?;
        let sessions: Vec<serde_json::Value> = stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "session_id": r.get::<_, String>(0)?,
                    "mode": r.get::<_, String>(1)?,
                    "started_at_ms": r.get::<_, i64>(2)?,
                    "finished_at_ms": r.get::<_, Option<i64>>(3)?,
                    "total_score": r.get::<_, Option<f64>>(4)?,
                    "neg_bleed": r.get::<_, Option<f64>>(5)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "version": 1,
            "exported_at_ms": now_ms(),
            "prefs": prefs,
            "fsrs_states": fsrs,
            "attempts": attempts,
            "sessions": sessions,
        }))?)
    })
    .await
}

/// Clears local review history and mistake tags while preserving the offline corpus,
/// exam date, and onboarding completion flag. Removes the corresponding events so replay stays deterministic.
pub async fn reset_progress() -> Result<()> {
    with_runtime(|rt| {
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
        let tx = rt.storage.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM attempts;
             DELETE FROM fsrs_states;
             DELETE FROM mock_sessions;
             DELETE FROM user_prefs;
             DELETE FROM sync_events;",
        )?;
        tx.commit()?;
        let ts = now_ms();
        if let Some(iso) = exam_date {
            rt.storage.record_event(
                ts,
                &SyncEventPayload::PrefUpdated {
                    key: EXAM_DATE_PREF_KEY.into(),
                    val_json: serde_json::to_string(&iso)?,
                },
            )?;
        }
        if let Some(val_json) = onboarding_done {
            rt.storage.record_event(
                ts,
                &SyncEventPayload::PrefUpdated {
                    key: ONBOARDING_DONE_PREF_KEY.into(),
                    val_json,
                },
            )?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_exam_date_is_strict_and_ist_morning() {
        // 2027-02-07 04:00:00 UTC == 09:30:00 IST == 1_801_972_800_000 ms since Unix epoch.
        let ms = parse_exam_date_ms("2027-02-07").unwrap();
        assert_eq!(ms, 1_801_972_800_000);
        // Leap day accepted in leap year; rejected in non-leap / century non-leap years.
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
        assert_eq!(parse_confidence("SURE").unwrap(), ConfidenceLevel::Sure);
        assert_eq!(parse_confidence("FIFTY").unwrap(), ConfidenceLevel::Fifty);
        assert_eq!(parse_confidence("GUESS").unwrap(), ConfidenceLevel::Guess);
        for bad in ["", "sure", "MAYBE", "SURE "] {
            assert!(parse_confidence(bad).is_err(), "bad confidence {bad:?}");
        }

        for (raw, expected) in [
            ("CONCEPT_GAP", ErrorCategory::ConceptGap),
            ("FORGOT_FORMULA", ErrorCategory::ForgotFormula),
            ("SILLY_CALC", ErrorCategory::SillyCalc),
            ("MISREAD", ErrorCategory::Misread),
            ("MSQ_PARTIAL", ErrorCategory::MsqPartial),
            ("TIME_PRESSURE", ErrorCategory::TimePressure),
        ] {
            assert_eq!(parse_error_tag(raw).unwrap(), expected);
        }
        for bad in ["", "concept_gap", "CONCEPT_GAP\"", "UNKNOWN"] {
            assert!(parse_error_tag(bad).is_err(), "bad error_tag {bad:?}");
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

        // Place 3-byte '→' and 2-byte '≥' right across the -40 / +80 boundaries.
        let prefix = "a".repeat(39) + "→";
        let suffix = "b".repeat(73) + "≥" + &"c".repeat(20);
        let body = format!("{prefix}cache{suffix}");
        let snip = extract_snippet(&body, "cache");
        assert!(snip.contains("cache"));
        assert!(snip.is_char_boundary(snip.len()));

        // Turkish dotted capital 'İ' expands from 2->3 UTF-8 bytes and 1->2 chars on lowercase.
        let turkish = format!("{}cache{}", "İ".repeat(60), "αβγ".repeat(50));
        let snip_tr = extract_snippet(&turkish, "cache");
        assert!(snip_tr.contains("cache"));

        // Non-matching multibyte fallback > 100 chars.
        let long_mb = "Σλ→".repeat(60);
        let fallback = extract_snippet(&long_mb, "notpresent");
        assert_eq!(fallback.chars().count(), 100);
    }
}
