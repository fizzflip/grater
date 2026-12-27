//! SQLite storage engine: read-only content.db + read-write user_state.db.
//! Every mutation appends to `sync_events` and projects deterministically.

use anyhow::{Context, Result, bail};
use gate_domain::{ConfidenceLevel, SyncEventPayload};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use rusqlite_migration::{M, Migrations};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

pub const CONTENT_INIT_SQL: &str = include_str!("../migrations/content/001_init.sql");
pub const CONTENT_SCHEMA_VERSION: i64 = 2;

static USER_MIGRATIONS: LazyLock<Migrations<'static>> = LazyLock::new(|| {
    Migrations::new(vec![
        M::up(include_str!("../migrations/user/001_init.sql")),
        M::up(include_str!("../migrations/user/002_session_events.sql")),
        M::up(include_str!("../migrations/user/003_perf_indexes.sql")),
        M::up(include_str!(
            "../migrations/user/004_item_attempt_index.sql"
        )),
        M::up(include_str!("../migrations/user/005_topic_fsrs_states.sql")),
    ])
});

pub struct StorageEngine {
    /// Direct connection handle used by sibling crates (`gate_scheduler`,
    /// `gate_analytics`, `gate_ffi`). Always route state mutations through
    /// `record_event` so `sync_events` stays the single source of truth.
    pub conn: Connection,
    pub device_id: String,
    ulid_gen: ulid::Generator,
}

fn content_ro_uri(content_db_path: &Path) -> Result<String> {
    let content_str = content_db_path
        .to_str()
        .context("non-UTF8 content_db_path")?;
    // Normalize Windows separators and escape URI-significant chars before ?mode=ro.
    let escaped = content_str
        .replace('\\', "/")
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23");
    Ok(format!("file:{escaped}?mode=ro"))
}

fn content_mmap_bytes() -> i64 {
    if cfg!(target_pointer_width = "64") {
        268_435_456 // 256 MiB
    } else {
        67_108_864 // 64 MiB
    }
}

impl StorageEngine {
    /// Opens read-write user_state.db, runs migrations, and ATTACHes read-only content.db as `content`.
    pub fn open(user_db_path: &Path, content_db_path: &Path, device_id: String) -> Result<Self> {
        let mut conn = Connection::open(user_db_path)
            .with_context(|| format!("opening user db at {}", user_db_path.display()))?;

        conn.busy_timeout(Duration::from_millis(5_000))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -8192)?;
        USER_MIGRATIONS.to_latest(&mut conn)?;

        let content_uri = content_ro_uri(content_db_path)?;
        conn.execute("ATTACH DATABASE ?1 AS content", params![content_uri])
            .context("attaching read-only content.db (rusqlite requires SQLITE_OPEN_URI)")?;
        conn.pragma_update(Some("content"), "mmap_size", content_mmap_bytes())?;
        conn.pragma_update(Some("content"), "cache_size", -16384)?;
        conn.set_prepared_statement_cache_capacity(32);

        let engine = Self {
            conn,
            device_id,
            ulid_gen: ulid::Generator::new(),
        };
        engine.verify_content_schema_version(CONTENT_SCHEMA_VERSION)?;
        Ok(engine)
    }

    /// Opens a standalone read-only connection directly to `content.db` (for concurrent
    /// content queries without blocking behind `user_state.db` writes/exports).
    pub fn open_content_readonly(content_db_path: &Path) -> Result<Connection> {
        let uri = content_ro_uri(content_db_path)?;
        let conn = Connection::open_with_flags(
            &uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )
        .with_context(|| {
            format!(
                "opening read-only content.db at {}",
                content_db_path.display()
            )
        })?;
        conn.pragma_update(None, "mmap_size", content_mmap_bytes())?;
        conn.pragma_update(None, "cache_size", -16384)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.set_prepared_statement_cache_capacity(16);
        let found: Option<i64> = conn
            .query_row("SELECT schema_ver FROM pack_meta LIMIT 1", [], |r| r.get(0))
            .optional()?;
        match found {
            Some(ver) if ver == CONTENT_SCHEMA_VERSION => Ok(conn),
            Some(ver) => bail!(
                "content.db schema_ver mismatch: found {ver}, expected {CONTENT_SCHEMA_VERSION}; rebuild content pack"
            ),
            None => bail!("content.db missing pack_meta row; rebuild content pack"),
        }
    }

    /// Rejects attached `content.db` packs missing a `pack_meta` row or whose
    /// `pack_meta.schema_ver` differs from `expected`.
    pub fn verify_content_schema_version(&self, expected: i64) -> Result<()> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT schema_ver FROM content.pack_meta LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match found {
            Some(ver) if ver == expected => Ok(()),
            Some(ver) => bail!(
                "content.db schema_ver mismatch: found {ver}, expected {expected}; rebuild content pack"
            ),
            None => bail!("content.db missing pack_meta row; rebuild content pack"),
        }
    }

    /// Creates a brand-new `content.db` with schema and a matching `pack_meta` row
    /// so the resulting database immediately satisfies [`StorageEngine::open`].
    pub fn create_content_db(
        out_path: &Path,
        pack_id: &str,
        content_ver: &str,
        built_at_ms: i64,
    ) -> Result<Connection> {
        let conn = Self::create_uninitialized_content_db(out_path)?;
        conn.execute(
            "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![pack_id, CONTENT_SCHEMA_VERSION, content_ver, built_at_ms],
        )?;
        Ok(conn)
    }

    /// Creates a schema-only `content.db` without a `pack_meta` row.
    /// Intended strictly for negative tests asserting missing or mismatched `schema_ver`.
    pub fn create_uninitialized_content_db(out_path: &Path) -> Result<Connection> {
        if out_path.exists() {
            std::fs::remove_file(out_path)?;
        }
        let conn = Connection::open_with_flags(
            out_path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_URI,
        )?;
        conn.pragma_update(None, "journal_mode", "OFF")?;
        conn.pragma_update(None, "synchronous", "OFF")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(CONTENT_INIT_SQL)?;
        Ok(conn)
    }

    /// Atomically replaces `final_path` with a fully written `tmp_path` (after closing its connection).
    /// Calls `sync_all()` before renaming because `create_content_db` uses `synchronous = OFF`.
    pub fn finalize_content_db_atomic(tmp_path: &Path, final_path: &Path) -> Result<()> {
        if let Some(parent) = final_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .open(tmp_path)
                .with_context(|| format!("opening {} for fsync", tmp_path.display()))?;
            file.sync_all()
                .with_context(|| format!("fsyncing {}", tmp_path.display()))?;
        }
        std::fs::rename(tmp_path, final_path).with_context(|| {
            format!(
                "renaming {} -> {}",
                tmp_path.display(),
                final_path.display()
            )
        })
    }

    /// Appends a local event and immediately projects it into materialized tables atomically.
    pub fn record_event(
        &mut self,
        created_at_ms: i64,
        payload: &SyncEventPayload,
    ) -> Result<String> {
        let event_id = self
            .ulid_gen
            .generate()
            .map_err(|e| anyhow::anyhow!("generating monotonic event ULID: {e}"))?
            .to_string();
        let event_type = payload.event_type();
        let payload_json = serde_json::to_string(payload)?;

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                event_id,
                self.device_id,
                event_type,
                payload_json,
                created_at_ms
            ],
        )?;
        Self::project_event(&tx, created_at_ms, payload)?;
        tx.commit()?;
        Ok(event_id)
    }

    /// Deterministic event projection (used on live writes and during replay).
    /// `prev_state` and `elapsed_days_f32` are retained in the event for future
    /// FSRS parameter re-simulation; live projection uses the recorded resulting state.
    pub fn project_event(
        tx: &Transaction<'_>,
        created_at_ms: i64,
        payload: &SyncEventPayload,
    ) -> Result<()> {
        match payload {
            SyncEventPayload::Attempt {
                attempt_id,
                session_id,
                item_id,
                topic_id,
                q_type,
                marks,
                score_delta,
                is_correct,
                is_skipped,
                elapsed_ms,
                expected_ms,
                confidence,
                fsrs_rating,
                new_stability,
                new_stability_fast,
                new_difficulty,
                next_due_ms,
                ..
            } => {
                let elapsed_i64 = i64::try_from(*elapsed_ms).context("elapsed_ms exceeds i64")?;
                let expected_i64 =
                    i64::try_from(*expected_ms).context("expected_ms exceeds i64")?;
                let inserted = tx.execute(
                    "INSERT INTO attempts (
                        attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
                        is_correct, is_skipped, elapsed_ms, expected_ms, confidence, fsrs_rating,
                        attempted_at_ms
                     ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                     ON CONFLICT(attempt_id) DO NOTHING",
                    params![
                        attempt_id,
                        session_id,
                        item_id,
                        topic_id,
                        q_type.as_str(),
                        i64::from(*marks),
                        score_delta,
                        i64::from(*is_correct),
                        i64::from(*is_skipped),
                        elapsed_i64,
                        expected_i64,
                        confidence.as_str(),
                        i64::from(*fsrs_rating),
                        created_at_ms
                    ],
                )?;
                if inserted == 0 {
                    // Duplicate attempt_id delivery: keep projection idempotent.
                    return Ok(());
                }

                if !*is_skipped {
                    // Out-of-order non-skipped attempt invalidates just that topic's
                    // derived FSRS-7 cache so `ensure_topic_fsrs_states` rebuilds it cleanly.
                    tx.execute(
                        "DELETE FROM topic_fsrs_states
                         WHERE topic_id = ?1
                           AND (last_review_ms > ?2
                                OR (last_review_ms = ?2 AND last_attempt_id >= ?3))",
                        params![topic_id, created_at_ms, attempt_id],
                    )?;
                }

                let false_mastery =
                    i64::from(*confidence == ConfidenceLevel::Sure && !*is_correct && !*is_skipped);
                let lapse_inc = i64::from(*fsrs_rating == 1);
                let scope = if item_id.starts_with("gen:") {
                    "GEN_TEMPLATE"
                } else {
                    "QUESTION"
                };

                tx.execute(
                    "INSERT INTO fsrs_states (
                        item_id, item_scope, stability, stability_fast, difficulty,
                        due_at_ms, last_review_ms, reps, lapses, false_mastery_flag
                     ) VALUES (?1,?2,?3,?4,?5,?6,?7,1,?8,?9)
                     ON CONFLICT(item_id) DO UPDATE SET
                        stability = excluded.stability,
                        stability_fast = excluded.stability_fast,
                        difficulty = excluded.difficulty,
                        due_at_ms = excluded.due_at_ms,
                        last_review_ms = excluded.last_review_ms,
                        reps = fsrs_states.reps + 1,
                        lapses = fsrs_states.lapses + excluded.lapses,
                        false_mastery_flag = MAX(fsrs_states.false_mastery_flag, excluded.false_mastery_flag)",
                    params![
                        item_id,
                        scope,
                        *new_stability as f64,
                        *new_stability_fast as f64,
                        *new_difficulty as f64,
                        next_due_ms,
                        created_at_ms,
                        lapse_inc,
                        false_mastery
                    ],
                )?;
            }
            SyncEventPayload::ErrorTag { attempt_id, tag } => {
                tx.execute(
                    "UPDATE attempts SET error_tag = ?1 WHERE attempt_id = ?2",
                    params![tag.as_str(), attempt_id],
                )?;
            }
            SyncEventPayload::PrefUpdated { key, val_json } => {
                tx.execute(
                    "INSERT INTO user_prefs(key, val_json) VALUES(?1,?2)
                     ON CONFLICT(key) DO UPDATE SET val_json = excluded.val_json",
                    params![key, val_json],
                )?;
            }
            SyncEventPayload::SessionStarted { session_id, mode } => {
                tx.execute(
                    "INSERT INTO mock_sessions (session_id, mode, started_at_ms)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(session_id) DO NOTHING",
                    params![session_id, mode, created_at_ms],
                )?;
            }
            SyncEventPayload::SessionFinished {
                session_id,
                total_score,
                neg_bleed,
            } => {
                tx.execute(
                    "UPDATE mock_sessions
                     SET finished_at_ms = MAX(started_at_ms, ?1),
                         total_score = ?2,
                         neg_bleed = ?3
                     WHERE session_id = ?4",
                    params![created_at_ms, total_score, neg_bleed, session_id],
                )?;
            }
        }
        Ok(())
    }

    /// Clears materialized projections and replays every event in deterministic causal order:
    /// `(created_at_ms ASC, event_id ASC)`. ULID alone is unsafe across devices because a
    /// later-generated ULID can carry an earlier `created_at_ms`.
    /// Guarantees convergence regardless of the order peer chunks arrived.
    pub fn replay_all_events(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM attempts; DELETE FROM fsrs_states; DELETE FROM topic_fsrs_states; DELETE FROM mock_sessions; DELETE FROM user_prefs;",
        )?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "SELECT created_at_ms, payload_json FROM sync_events
                 ORDER BY created_at_ms ASC, event_id ASC",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let ts: i64 = row.get(0)?;
                let json: String = row.get(1)?;
                let payload: SyncEventPayload = serde_json::from_str(&json)?;
                Self::project_event(&tx, ts, &payload)?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_domain::{
        AnswerTier, ErrorCategory, MS_PER_DAY_MS, MemoryStateSnapshot, QuestionType,
    };
    use gate_test_support::TempDirGuard;

    fn temp_engine(name: &str, device_id: &str) -> (StorageEngine, TempDirGuard) {
        let dir = TempDirGuard::new(name);
        let content = dir.path().join("content.db");
        let user = dir.path().join("user.db");
        StorageEngine::create_content_db(&content, "test_storage", "test", 0).unwrap();
        let engine = StorageEngine::open(&user, &content, device_id.to_string()).unwrap();
        (engine, dir)
    }

    fn insert_raw_event(
        engine: &mut StorageEngine,
        event_id: &str,
        device_id: &str,
        created_at_ms: i64,
        payload: &SyncEventPayload,
    ) {
        let event_type = payload.event_type();
        let payload_json = serde_json::to_string(payload).unwrap();
        let tx = engine.conn.transaction().unwrap();
        tx.execute(
            "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![event_id, device_id, event_type, payload_json, created_at_ms],
        )
        .unwrap();
        StorageEngine::project_event(&tx, created_at_ms, payload).unwrap();
        tx.commit().unwrap();
    }

    fn attempt_payload(
        attempt_id: &str,
        item_id: &str,
        confidence: ConfidenceLevel,
        is_correct: bool,
        fsrs_rating: u8,
        next_due_ms: i64,
    ) -> SyncEventPayload {
        SyncEventPayload::Attempt {
            attempt_id: attempt_id.into(),
            session_id: None,
            item_id: item_id.into(),
            topic_id: "coa.cache_mem".into(),
            q_type: QuestionType::Mcq,
            marks: 2,
            score_delta: if is_correct { 2.0 } else { -0.6667 },
            is_correct,
            is_skipped: false,
            elapsed_ms: 85_000,
            expected_ms: 165_000,
            confidence,
            fsrs_rating,
            prev_state: Some(MemoryStateSnapshot {
                stability: 3.0,
                stability_fast: 2.4,
                difficulty: 5.0,
            }),
            elapsed_days_f32: 0.5,
            new_stability: 4.0,
            new_stability_fast: 3.2,
            new_difficulty: 5.0,
            next_due_ms,
        }
    }

    fn dump_projection(engine: &StorageEngine) -> (Vec<String>, Vec<String>, Vec<String>) {
        let attempts: Vec<String> = engine
            .conn
            .prepare("SELECT attempt_id, item_id, score_delta, confidence, error_tag, attempted_at_ms FROM attempts ORDER BY attempt_id")
            .unwrap()
            .query_map([], |r| {
                Ok(format!(
                    "{}|{}|{}|{}|{:?}|{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, i64>(5)?
                ))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        let fsrs: Vec<String> = engine
            .conn
            .prepare("SELECT item_id, stability, stability_fast, difficulty, due_at_ms, last_review_ms, reps, lapses, false_mastery_flag FROM fsrs_states ORDER BY item_id")
            .unwrap()
            .query_map([], |r| {
                Ok(format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?
                ))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        let prefs: Vec<String> = engine
            .conn
            .prepare("SELECT key, val_json FROM user_prefs ORDER BY key")
            .unwrap()
            .query_map([], |r| {
                Ok(format!(
                    "{}={}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?
                ))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        (attempts, fsrs, prefs)
    }

    #[test]
    fn migrations_attach_and_readonly_content() {
        let (engine, _dir) = temp_engine("migrations", "dev_test");
        let user_tables: Vec<String> = engine
            .conn
            .prepare("SELECT name FROM main.sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        for expected in [
            "applied_batches",
            "attempts",
            "fsrs_states",
            "mock_sessions",
            "sync_events",
            "topic_fsrs_states",
            "user_prefs",
        ] {
            assert!(
                user_tables.iter().any(|t| t == expected),
                "missing user table {expected} in {user_tables:?}"
            );
        }

        let content_tables: Vec<String> = engine
            .conn
            .prepare("SELECT name FROM content.sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        for expected in [
            "assets",
            "concept_cards",
            "pack_meta",
            "questions",
            "search_fts",
            "topic_prereqs",
            "topics",
        ] {
            assert!(
                content_tables.iter().any(|t| t == expected),
                "missing content table {expected} in {content_tables:?}"
            );
        }

        let content_indexes: Vec<String> = engine
            .conn
            .prepare("SELECT name FROM content.sqlite_master WHERE type='index' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        for idx in [
            "idx_q_topic_gradeable",
            "idx_q_type_gradeable",
            "idx_cards_topic",
        ] {
            assert!(
                content_indexes.iter().any(|i| i == idx),
                "missing content index {idx} in {content_indexes:?}"
            );
        }

        let journal_mode: String = engine
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        let fk: i64 = engine
            .conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);

        assert!(
            engine
                .conn
                .execute(
                    "INSERT INTO content.topics (id, domain, title) VALUES ('x','y','z')",
                    []
                )
                .is_err()
        );
        assert_eq!(engine.device_id, "dev_test");
    }

    #[test]
    fn content_db_schema_constraints_and_fts5() {
        let dir = TempDirGuard::new("content_constraints");
        let content = dir.path().join("content.db");
        let conn =
            StorageEngine::create_content_db(&content, "test_constraints", "test", 0).unwrap();

        conn.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES ('os.scheduling', 'os', 'CPU Scheduling', 1.5, 40, 0)",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO topic_prereqs (topic_id, prereq_id) VALUES ('os.scheduling', 'missing.node')",
                [],
            )
            .is_err()
        );
        // Legacy upstream types with NULL marks are retained for full-corpus D10,
        // but `gradeable` must be 0/1 and difficulty/source constraints are strict.
        assert!(
            conn.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast,
                    answer_json, solution_ast
                 ) VALUES ('bad1', 'os.scheduling', 'DESCRIPTIVE', NULL, 0.0, 60, 2, 2, 'S', 2025, 0, 'DERIVED', '[]', NULL, '[]')",
                [],
            )
            .is_err()
        );
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast
             ) VALUES ('legacy1', 'os.scheduling', 'DESCRIPTIVE', NULL, 0.0, 60, 2, 0, 'S', 2025, 0, 'DERIVED', '[]', NULL, '[]')",
            [],
        )
        .unwrap();
        // Reject positive neg_marks and invalid gradeable=1 rows.
        for bad_sql in [
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('neg_pos', 'os.scheduling', 'MCQ', 1, 0.3333, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_der', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 0, 'DERIVED', '[]', '{}', '[]')",
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_dep', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 1, 'OFFICIAL', '[]', '{}', '[]')",
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_m3', 'os.scheduling', 'MCQ', 3, 0.0, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_desc', 'os.scheduling', 'DESCRIPTIVE', 1, 0.0, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
            "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_null', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', NULL, '[]')",
        ] {
            assert!(
                conn.execute(bad_sql, []).is_err(),
                "expected CHECK rejection for: {bad_sql}"
            );
        }
        assert!(
            conn.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    source_label, year, deprecated_2027, answer_source, prompt_ast,
                    answer_json, solution_ast
                 ) VALUES ('bad3', 'os.scheduling', 'MCQ', 2, -0.66, 60, 9, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
                [],
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    source_label, year, deprecated_2027, answer_source, prompt_ast,
                    answer_json, solution_ast
                 ) VALUES ('bad4', 'os.scheduling', 'MCQ', 2, -0.66, 60, 2, 'S', 2025, 0, 'GUESSED', '[]', '{}', '[]')",
                [],
            )
            .is_err()
        );

        conn.execute(
            "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
             VALUES ('question', 'CS-2025-Q1', 'os.scheduling', 'Round Robin', 'Processes are scheduled preemptively')",
            [],
        )
        .unwrap();
        let hit: String = conn
            .query_row(
                "SELECT entity_id FROM search_fts WHERE search_fts MATCH 'scheduling'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hit, "CS-2025-Q1");
    }

    #[test]
    fn record_event_projects_attempt_error_tag_and_pref() {
        let (mut engine, _dir) = temp_engine("projection", "dev_a");
        let ts = 1_766_000_000_000;
        let payload = attempt_payload(
            "a1",
            "q1",
            ConfidenceLevel::Sure,
            false,
            1,
            ts + MS_PER_DAY_MS,
        );
        engine.record_event(ts, &payload).unwrap();
        engine
            .record_event(
                ts + 1000,
                &SyncEventPayload::ErrorTag {
                    attempt_id: "a1".into(),
                    tag: ErrorCategory::ConceptGap,
                },
            )
            .unwrap();
        engine
            .record_event(
                ts + 2000,
                &SyncEventPayload::PrefUpdated {
                    key: "exam_date".into(),
                    val_json: "\"2027-02-07\"".into(),
                },
            )
            .unwrap();

        let tag: Option<String> = engine
            .conn
            .query_row(
                "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tag.as_deref(), Some("CONCEPT_GAP"));
        let fm: i64 = engine
            .conn
            .query_row(
                "SELECT false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fm, 1);
        let pref: String = engine
            .conn
            .query_row(
                "SELECT val_json FROM user_prefs WHERE key='exam_date'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pref, "\"2027-02-07\"");
        assert_eq!(AnswerTier::Official.as_str(), "OFFICIAL");
    }

    #[test]
    fn false_mastery_flag_is_sticky_across_replay() {
        let (mut engine, _dir) = temp_engine("sticky", "dev_a");
        let ts = 1_766_000_000_000;
        engine
            .record_event(
                ts,
                &attempt_payload("a1", "q1", ConfidenceLevel::Sure, false, 1, ts + 1000),
            )
            .unwrap();
        engine
            .record_event(
                ts + 10_000,
                &attempt_payload("a2", "q1", ConfidenceLevel::Sure, true, 3, ts + 200_000),
            )
            .unwrap();
        assert_eq!(engine.replay_all_events().unwrap(), 2);
        let fm: i64 = engine
            .conn
            .query_row(
                "SELECT false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            fm, 1,
            "a later correct answer must not clear a misconception flag"
        );
        let reps: i64 = engine
            .conn
            .query_row("SELECT reps FROM fsrs_states WHERE item_id='q1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(reps, 2);
    }

    #[test]
    fn replay_converges_attempts_and_fsrs_states_regardless_of_insert_order() {
        let (mut dev_a, _dir_a) = temp_engine("conv_a", "dev_a");
        let (mut dev_b, _dir_b) = temp_engine("conv_b", "dev_b");
        let ts = 1_766_000_000_000;

        let e1 = attempt_payload("a1", "q1", ConfidenceLevel::Sure, true, 3, ts + 100_000_000);
        let e2 = attempt_payload(
            "a2",
            "q2",
            ConfidenceLevel::Guess,
            false,
            1,
            ts + 200_000_000,
        );
        let e3 = SyncEventPayload::ErrorTag {
            attempt_id: "a2".into(),
            tag: ErrorCategory::Misread,
        };
        let e4 = SyncEventPayload::PrefUpdated {
            key: "exam_date".into(),
            val_json: "\"2027-02-07\"".into(),
        };

        dev_a.record_event(ts, &e1).unwrap();
        dev_a.record_event(ts + 1000, &e2).unwrap();
        dev_a.record_event(ts + 2000, &e3).unwrap();
        dev_a.record_event(ts + 3000, &e4).unwrap();

        // Insert the same events in reverse order (with ULIDs generated in reverse)
        // into dev_b, then replay both from ULID order.
        dev_b.record_event(ts + 3000, &e4).unwrap();
        dev_b.record_event(ts + 2000, &e3).unwrap();
        dev_b.record_event(ts + 1000, &e2).unwrap();
        dev_b.record_event(ts, &e1).unwrap();

        assert_eq!(dev_a.replay_all_events().unwrap(), 4);
        assert_eq!(dev_b.replay_all_events().unwrap(), 4);
        assert_eq!(dump_projection(&dev_a), dump_projection(&dev_b));
    }

    #[test]
    fn record_event_rolls_back_atomically_on_constraint_error() {
        let (mut engine, _dir) = temp_engine("rollback", "dev_a");
        let ts = 1_766_000_000_000;

        for bad_rating in [0u8, 5u8] {
            let bad = attempt_payload(
                "a_bad",
                "q1",
                ConfidenceLevel::Sure,
                true,
                bad_rating,
                ts + 1000,
            );
            assert!(
                engine.record_event(ts, &bad).is_err(),
                "expected CHECK failure for fsrs_rating={bad_rating}"
            );
        }
        let bad_marks = SyncEventPayload::Attempt {
            attempt_id: "a_bad_marks".into(),
            session_id: None,
            item_id: "q1".into(),
            topic_id: "coa.cache_mem".into(),
            q_type: QuestionType::Mcq,
            marks: 5,
            score_delta: 5.0,
            is_correct: true,
            is_skipped: false,
            elapsed_ms: 10_000,
            expected_ms: 60_000,
            confidence: ConfidenceLevel::Sure,
            fsrs_rating: 3,
            prev_state: None,
            elapsed_days_f32: 0.0,
            new_stability: 1.0,
            new_stability_fast: 1.0,
            new_difficulty: 5.0,
            next_due_ms: ts + 1000,
        };
        assert!(engine.record_event(ts, &bad_marks).is_err());

        for table in ["sync_events", "attempts", "fsrs_states"] {
            let cnt: i64 = engine
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(cnt, 0, "expected {table} empty after rollback");
        }
    }

    #[test]
    fn duplicate_attempt_id_does_not_double_count_reps_or_lapses() {
        let (mut engine, _dir) = temp_engine("dup_attempt", "dev_a");
        let ts = 1_766_000_000_000;
        let payload = attempt_payload("a_dup", "q1", ConfidenceLevel::Sure, false, 1, ts + 1000);
        engine.record_event(ts, &payload).unwrap();
        engine.record_event(ts + 500, &payload).unwrap();

        let attempts: i64 = engine
            .conn
            .query_row("SELECT COUNT(*) FROM attempts", [], |r| r.get(0))
            .unwrap();
        let (reps, lapses, fm): (i64, i64, i64) = engine
            .conn
            .query_row(
                "SELECT reps, lapses, false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(attempts, 1);
        assert_eq!((reps, lapses, fm), (1, 1, 1));

        assert_eq!(engine.replay_all_events().unwrap(), 2);
        let (reps_r, lapses_r, fm_r): (i64, i64, i64) = engine
            .conn
            .query_row(
                "SELECT reps, lapses, false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((reps_r, lapses_r, fm_r), (1, 1, 1));
    }

    #[test]
    fn same_item_out_of_order_and_error_tag_before_attempt_converge() {
        let (mut dev_a, _dir_a) = temp_engine("same_item_a", "dev_a");
        let (mut dev_b, _dir_b) = temp_engine("same_item_b", "dev_b");
        let ts = 1_766_000_000_000;

        let e1 = attempt_payload("a1", "q1", ConfidenceLevel::Sure, false, 1, ts + 10_000);
        let e2 = SyncEventPayload::Attempt {
            attempt_id: "a2".into(),
            session_id: None,
            item_id: "q1".into(),
            topic_id: "coa.cache_mem".into(),
            q_type: QuestionType::Mcq,
            marks: 2,
            score_delta: 2.0,
            is_correct: true,
            is_skipped: false,
            elapsed_ms: 85_000,
            expected_ms: 165_000,
            confidence: ConfidenceLevel::Sure,
            fsrs_rating: 4,
            prev_state: Some(MemoryStateSnapshot {
                stability: 4.0,
                stability_fast: 3.2,
                difficulty: 5.0,
            }),
            elapsed_days_f32: 0.5,
            new_stability: 9.5,
            new_stability_fast: 7.2,
            new_difficulty: 4.1,
            next_due_ms: ts + 500_000,
        };
        let e3 = SyncEventPayload::ErrorTag {
            attempt_id: "a1".into(),
            tag: ErrorCategory::ForgotFormula,
        };
        let e4 = SyncEventPayload::ErrorTag {
            attempt_id: "a1".into(),
            tag: ErrorCategory::ConceptGap,
        };
        let e5 = SyncEventPayload::PrefUpdated {
            key: "exam_date".into(),
            val_json: "\"2027-02-07\"".into(),
        };
        let e6 = SyncEventPayload::PrefUpdated {
            key: "exam_date".into(),
            val_json: "\"2027-02-14\"".into(),
        };

        let events = [
            ("01ARZ3NDEKTSV4RRFFQ69G5FA1", "dev_a", ts, &e1),
            ("01ARZ3NDEKTSV4RRFFQ69G5FA2", "dev_b", ts + 1000, &e2),
            ("01ARZ3NDEKTSV4RRFFQ69G5FA3", "dev_b", ts + 2000, &e3),
            ("01ARZ3NDEKTSV4RRFFQ69G5FA4", "dev_a", ts + 3000, &e4),
            ("01ARZ3NDEKTSV4RRFFQ69G5FA5", "dev_a", ts + 4000, &e5),
            ("01ARZ3NDEKTSV4RRFFQ69G5FA6", "dev_b", ts + 5000, &e6),
        ];

        for (id, dev, t, p) in events {
            insert_raw_event(&mut dev_a, id, dev, t, p);
        }
        // Reverse arrival order: ErrorTag and PrefUpdated arrive before Attempt a1.
        for (id, dev, t, p) in events.into_iter().rev() {
            insert_raw_event(&mut dev_b, id, dev, t, p);
        }

        // Before replay, dev_b missed e3/e4 because a1 wasn't present yet.
        let pre_tag: Option<String> = dev_b
            .conn
            .query_row(
                "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pre_tag, None);

        assert_eq!(dev_a.replay_all_events().unwrap(), 6);
        assert_eq!(dev_b.replay_all_events().unwrap(), 6);
        assert_eq!(dump_projection(&dev_a), dump_projection(&dev_b));

        let final_tag: Option<String> = dev_b
            .conn
            .query_row(
                "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(final_tag.as_deref(), Some("CONCEPT_GAP"));
        let (stab, fm, reps, lapses): (f64, i64, i64, i64) = dev_b
            .conn
            .query_row(
                "SELECT stability, false_mastery_flag, reps, lapses FROM fsrs_states WHERE item_id='q1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert!((stab - 9.5).abs() < 1e-5);
        assert_eq!((fm, reps, lapses), (1, 2, 1));
        let pref: String = dev_b
            .conn
            .query_row(
                "SELECT val_json FROM user_prefs WHERE key='exam_date'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pref, "\"2027-02-14\"");
    }

    #[test]
    fn reopen_migration_empty_replay_double_replay_and_gen_scope() {
        let dir = TempDirGuard::new("reopen");
        let content = dir.path().join("content.db");
        let user = dir.path().join("user.db");
        StorageEngine::create_content_db(&content, "test_reopen", "test", 0).unwrap();

        let (snapshot, ts) = {
            let mut engine = StorageEngine::open(&user, &content, "dev_a".into()).unwrap();
            assert_eq!(engine.replay_all_events().unwrap(), 0);
            let ts = 1_766_000_000_000;
            engine
                .record_event(
                    ts,
                    &attempt_payload(
                        "a_gen",
                        "gen:cache_01",
                        ConfidenceLevel::Fifty,
                        true,
                        3,
                        ts + 5000,
                    ),
                )
                .unwrap();
            (dump_projection(&engine), ts)
        };

        let mut reopened = StorageEngine::open(&user, &content, "dev_a".into()).unwrap();
        assert_eq!(dump_projection(&reopened), snapshot);
        let scope: String = reopened
            .conn
            .query_row(
                "SELECT item_scope FROM fsrs_states WHERE item_id='gen:cache_01'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(scope, "GEN_TEMPLATE");
        assert_eq!(reopened.replay_all_events().unwrap(), 1);
        assert_eq!(reopened.replay_all_events().unwrap(), 1);
        assert_eq!(dump_projection(&reopened), snapshot);
        let due: i64 = reopened
            .conn
            .query_row(
                "SELECT due_at_ms FROM fsrs_states WHERE item_id='gen:cache_01'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(due, ts + 5000);
    }

    #[test]
    fn content_path_with_uri_special_chars_and_spaces() {
        let dir = TempDirGuard::new("uri_chars");
        let tricky = dir.path().join("pack 100% #1?ro");
        std::fs::create_dir_all(&tricky).unwrap();
        let content = tricky.join("content db#?.sqlite");
        let user = dir.path().join("user.db");
        StorageEngine::create_content_db(&content, "test_uri", "test", 0).unwrap();
        let engine = StorageEngine::open(&user, &content, "dev_uri".into()).unwrap();
        let count: i64 = engine
            .conn
            .query_row("SELECT COUNT(*) FROM content.topics", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn schema_version_check_atomic_finalize_and_asset_encoding() {
        let dir = TempDirGuard::new("schema_atomic");
        let tmp = dir.path().join("content.db.tmp");
        let final_db = dir.path().join("out/content.db");
        let user = dir.path().join("user.db");

        {
            let conn = StorageEngine::create_uninitialized_content_db(&tmp).unwrap();
            conn.execute(
                "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
                 VALUES ('p1', 999, '2027.1', 1766000000000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                 VALUES ('sha_raw', 'image/webp', 'raw', 0, 4)",
                [],
            )
            .unwrap();
            assert!(
                conn.execute(
                    "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                     VALUES ('sha_bad', 'image/webp', 'gzip', 0, 1)",
                    [],
                )
                .is_err()
            );
            assert!(
                conn.execute(
                    "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                     VALUES ('sha_zero', 'image/webp', 'raw', 0, 0)",
                    [],
                )
                .is_err()
            );
        }
        StorageEngine::finalize_content_db_atomic(&tmp, &final_db).unwrap();
        assert!(!tmp.exists());
        assert!(final_db.exists());
        assert!(StorageEngine::open(&user, &final_db, "dev".into()).is_err());

        let conn = rusqlite::Connection::open(&final_db).unwrap();
        conn.execute(
            "UPDATE pack_meta SET schema_ver = ?1",
            params![CONTENT_SCHEMA_VERSION],
        )
        .unwrap();
        drop(conn);

        let mut eng = StorageEngine::open(&user, &final_db, "dev".into()).unwrap();
        let timeout: i64 = eng
            .conn
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert!(timeout >= 5_000);
        assert!(
            eng.conn
                .execute(
                    "INSERT INTO mock_sessions (session_id, mode, started_at_ms, finished_at_ms)
                     VALUES ('s_bad', 'DAILY_SPRINT', 2000, 1000)",
                    [],
                )
                .is_err()
        );
        let id1 = eng
            .record_event(
                1_766_000_000_000,
                &SyncEventPayload::PrefUpdated {
                    key: "k".into(),
                    val_json: "1".into(),
                },
            )
            .unwrap();
        let id2 = eng
            .record_event(
                1_766_000_000_000,
                &SyncEventPayload::PrefUpdated {
                    key: "k".into(),
                    val_json: "2".into(),
                },
            )
            .unwrap();
        assert!(id1 < id2, "expected monotonic ULID ordering: {id1} < {id2}");
    }

    #[test]
    fn enum_strings_match_sql_migration_files() {
        let content_sql = include_str!("../migrations/content/001_init.sql");
        let user_sql = include_str!("../migrations/user/001_init.sql");

        // content.questions retains all upstream types (D10), so only user_state.attempts
        // constrains q_type to the three gradeable types.
        for qt in [QuestionType::Mcq, QuestionType::Msq, QuestionType::Nat] {
            let needle = format!("'{}'", qt.as_str());
            assert!(user_sql.contains(&needle), "user sql missing {needle}");
        }
        for c in [
            ConfidenceLevel::Sure,
            ConfidenceLevel::Fifty,
            ConfidenceLevel::Guess,
        ] {
            let needle = format!("'{}'", c.as_str());
            assert!(user_sql.contains(&needle), "user sql missing {needle}");
        }
        for e in [
            ErrorCategory::ConceptGap,
            ErrorCategory::ForgotFormula,
            ErrorCategory::SillyCalc,
            ErrorCategory::Misread,
            ErrorCategory::MsqPartial,
            ErrorCategory::TimePressure,
        ] {
            let needle = format!("'{}'", e.as_str());
            assert!(user_sql.contains(&needle), "user sql missing {needle}");
        }
        for t in [
            AnswerTier::Official,
            AnswerTier::Derived,
            AnswerTier::Discrepancy,
            AnswerTier::Excluded,
        ] {
            let needle = format!("'{}'", t.as_str());
            assert!(
                content_sql.contains(&needle),
                "content sql missing {needle}"
            );
        }
    }

    #[test]
    fn skipped_sure_attempt_does_not_set_false_mastery_flag() {
        let (mut engine, _dir) = temp_engine("skip_fm", "dev_a");
        let ts = 1_766_000_000_000;
        let payload = SyncEventPayload::Attempt {
            attempt_id: "skip_1".into(),
            session_id: None,
            item_id: "q_skip".into(),
            topic_id: "os.scheduling".into(),
            q_type: QuestionType::Mcq,
            marks: 2,
            score_delta: 0.0,
            is_correct: false,
            is_skipped: true,
            elapsed_ms: 5_000,
            expected_ms: 165_000,
            confidence: ConfidenceLevel::Sure,
            fsrs_rating: 1,
            prev_state: None,
            elapsed_days_f32: 0.0,
            new_stability: 1.0,
            new_stability_fast: 0.8,
            new_difficulty: 5.0,
            next_due_ms: ts + MS_PER_DAY_MS,
        };
        engine.record_event(ts, &payload).unwrap();
        let fm: i64 = engine
            .conn
            .query_row(
                "SELECT false_mastery_flag FROM fsrs_states WHERE item_id = 'q_skip'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fm, 0, "skipped attempt must not trigger false_mastery_flag");
    }
}
