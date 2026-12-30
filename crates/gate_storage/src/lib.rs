//! SQLite storage engine: read-only content.db + read-write user_state.db.
//! Every mutation appends to `sync_events` and projects deterministically.

use anyhow::{Context, Result, bail};
use gate_domain::{ConfidenceLevel, DetoxMetrics, SyncEventPayload};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use rusqlite_migration::{M, Migrations};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

const CONTENT_INIT_SQL: &str = include_str!("../migrations/content/001_init.sql");
pub const CONTENT_SCHEMA_VERSION: i64 = 4;

/// Shared 7-day aggregate metrics query matching [`DetoxMetrics`] field order.
/// Parameter `?1` is `since_7d_ms`.
pub const DETOX_METRICS_SQL: &str = "SELECT
    COALESCE(ABS(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 THEN score_delta ELSE 0.0 END)), 0.0),
    COALESCE(SUM(CASE WHEN q_type = 'MSQ' AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(AVG(CASE WHEN q_type = 'MSQ' AND is_skipped = 0 THEN is_correct END), 1.0),
    COALESCE(SUM(CASE WHEN is_correct = 0 AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN is_correct = 0 AND is_skipped = 0 AND error_tag = 'SILLY_CALC' THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN q_type = 'MCQ' AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN q_type = 'MCQ' AND is_skipped = 0 THEN marks ELSE 0 END), 0.0),
    COALESCE(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 AND confidence = 'GUESS' THEN 1 ELSE 0 END), 0)
 FROM attempts
 WHERE attempted_at_ms >= ?1";

/// SQL `WHERE` predicate selecting completed `mock_sessions` (alias `s`) with at least one attempt.
pub const COMPLETED_NON_EMPTY_SESSION_PREDICATE: &str = "s.finished_at_ms IS NOT NULL AND EXISTS (SELECT 1 FROM attempts a WHERE a.session_id = s.session_id)";

/// Converts a SQLite integer column into `u32`, reporting a typed conversion error on overflow/negative.
pub fn sql_i64_to_u32(col: usize, v: i64) -> rusqlite::Result<u32> {
    u32::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

/// Converts a SQLite integer column into `u64`, reporting a typed conversion error on negative.
pub fn sql_i64_to_u64(col: usize, v: i64) -> rusqlite::Result<u64> {
    u64::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

/// Maps a row returned by [`DETOX_METRICS_SQL`] into [`DetoxMetrics`].
pub fn detox_metrics_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DetoxMetrics> {
    Ok(DetoxMetrics {
        total_bleed: r.get(0)?,
        msq_n: r.get(1)?,
        msq_acc: r.get(2)?,
        wrong_n: r.get(3)?,
        calc_errs: r.get(4)?,
        mcq_n: r.get(5)?,
        mcq_marks_possible: r.get(6)?,
        reckless_wrong: r.get(7)?,
    })
}

/// Queries 7-day [`DetoxMetrics`] starting at `since_7d_ms`.
pub fn query_detox_metrics(conn: &Connection, since_7d_ms: i64) -> Result<DetoxMetrics> {
    Ok(conn.query_row(
        DETOX_METRICS_SQL,
        params![since_7d_ms],
        detox_metrics_from_row,
    )?)
}

fn verify_schema_ver(conn: &Connection, table: &str, expected: i64) -> Result<()> {
    let sql = format!("SELECT schema_ver FROM {table} LIMIT 1");
    let found: Option<i64> = conn.query_row(&sql, [], |r| r.get(0)).optional()?;
    match found {
        Some(ver) if ver == expected => Ok(()),
        Some(ver) => bail!(
            "content.db schema_ver mismatch: found {ver}, expected {expected}; rebuild content pack"
        ),
        None => bail!("content.db missing pack_meta row; rebuild content pack"),
    }
}

static USER_MIGRATIONS: LazyLock<Migrations<'static>> = LazyLock::new(|| {
    Migrations::new(vec![
        M::up(include_str!("../migrations/user/001_init.sql")),
        M::up(include_str!("../migrations/user/002_session_events.sql")),
        M::up(include_str!("../migrations/user/003_perf_indexes.sql")),
        M::up(include_str!(
            "../migrations/user/004_item_attempt_index.sql"
        )),
        M::up(include_str!("../migrations/user/005_topic_fsrs_states.sql")),
        M::up(include_str!(
            "../migrations/user/006_bookmarks_notes_checkpoints.sql"
        )),
        M::up(include_str!(
            "../migrations/user/007_lww_bookmarks_and_checkpoint_guards.sql"
        )),
        M::up(include_str!("../migrations/user/008_integrity_checks.sql")),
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
        verify_schema_ver(&conn, "pack_meta", CONTENT_SCHEMA_VERSION)?;
        Ok(conn)
    }

    /// Opens a read-only WAL connection to `user_state.db` with read-only `content.db` attached,
    /// allowing concurrent user reads and JSON exports without blocking behind writes.
    pub fn open_user_readonly(user_db_path: &Path, content_db_path: &Path) -> Result<Connection> {
        let uri = content_ro_uri(user_db_path)?;
        let conn = Connection::open_with_flags(
            &uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )
        .with_context(|| format!("opening read-only user db at {}", user_db_path.display()))?;
        conn.busy_timeout(Duration::from_millis(5_000))?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -4096)?;
        let content_uri = content_ro_uri(content_db_path)?;
        conn.execute("ATTACH DATABASE ?1 AS content", params![content_uri])
            .context("attaching read-only content.db to user_ro reader")?;
        conn.pragma_update(Some("content"), "mmap_size", content_mmap_bytes())?;
        conn.set_prepared_statement_cache_capacity(24);
        verify_schema_ver(&conn, "content.pack_meta", CONTENT_SCHEMA_VERSION)?;
        Ok(conn)
    }

    /// Rejects attached `content.db` packs missing a `pack_meta` row or whose
    /// `pack_meta.schema_ver` differs from `expected`.
    pub fn verify_content_schema_version(&self, expected: i64) -> Result<()> {
        verify_schema_ver(&self.conn, "content.pack_meta", expected)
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

    /// Generates a monotonic ULID scoped to this engine instance.
    pub fn next_event_id(&mut self) -> Result<String> {
        Ok(self
            .ulid_gen
            .generate()
            .map_err(|e| anyhow::anyhow!("generating monotonic event ULID: {e}"))?
            .to_string())
    }

    /// Appends a local event and immediately projects it into materialized tables atomically.
    pub fn record_event(
        &mut self,
        created_at_ms: i64,
        payload: &SyncEventPayload,
    ) -> Result<String> {
        let event_id = self.next_event_id()?;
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
                        stability = CASE
                            WHEN excluded.last_review_ms >= fsrs_states.last_review_ms
                            THEN excluded.stability ELSE fsrs_states.stability END,
                        stability_fast = CASE
                            WHEN excluded.last_review_ms >= fsrs_states.last_review_ms
                            THEN excluded.stability_fast ELSE fsrs_states.stability_fast END,
                        difficulty = CASE
                            WHEN excluded.last_review_ms >= fsrs_states.last_review_ms
                            THEN excluded.difficulty ELSE fsrs_states.difficulty END,
                        due_at_ms = CASE
                            WHEN excluded.last_review_ms >= fsrs_states.last_review_ms
                            THEN excluded.due_at_ms ELSE fsrs_states.due_at_ms END,
                        last_review_ms = MAX(fsrs_states.last_review_ms, excluded.last_review_ms),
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
            SyncEventPayload::BookmarkSet {
                item_id,
                bookmarked,
            } => {
                tx.execute(
                    "INSERT INTO question_bookmarks (
                        item_id, is_bookmarked, bookmark_updated_at_ms, note_text, note_updated_at_ms
                     ) VALUES (?1, ?2, ?3, '', 0)
                     ON CONFLICT(item_id) DO UPDATE SET
                        is_bookmarked = excluded.is_bookmarked,
                        bookmark_updated_at_ms = excluded.bookmark_updated_at_ms
                     WHERE excluded.bookmark_updated_at_ms >= question_bookmarks.bookmark_updated_at_ms",
                    params![item_id, i64::from(*bookmarked), created_at_ms],
                )?;
            }
            SyncEventPayload::QuestionNoteSet { item_id, note_text } => {
                tx.execute(
                    "INSERT INTO question_bookmarks (
                        item_id, is_bookmarked, bookmark_updated_at_ms, note_text, note_updated_at_ms
                     ) VALUES (?1, 0, 0, ?2, ?3)
                     ON CONFLICT(item_id) DO UPDATE SET
                        note_text = excluded.note_text,
                        note_updated_at_ms = excluded.note_updated_at_ms
                     WHERE excluded.note_updated_at_ms >= question_bookmarks.note_updated_at_ms",
                    params![item_id, note_text, created_at_ms],
                )?;
            }
            SyncEventPayload::CheckpointSaved {
                checkpoint_id,
                label,
                is_baseline,
                attempts_n,
                snapshot_json,
            } => {
                tx.execute(
                    "INSERT INTO diagnostic_checkpoints (
                        checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snapshot_json
                     ) VALUES (
                        ?1, ?2,
                        CASE
                            WHEN ?3 = 1 AND NOT EXISTS (
                                SELECT 1 FROM diagnostic_checkpoints
                                WHERE is_baseline = 1 AND checkpoint_id != ?1
                            ) THEN 1 ELSE 0 END,
                        ?4, ?5, ?6
                     )
                     ON CONFLICT(checkpoint_id) DO NOTHING",
                    params![
                        checkpoint_id,
                        label,
                        i64::from(*is_baseline),
                        created_at_ms,
                        i64::from(*attempts_n),
                        snapshot_json
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// Clears materialized projections and replays every event inside `tx` in
    /// deterministic causal order: `(created_at_ms ASC, event_id ASC)`.
    /// ULID alone is unsafe across devices because a later-generated ULID can
    /// carry an earlier `created_at_ms`.
    pub fn replay_in_tx(tx: &Transaction<'_>) -> Result<usize> {
        tx.execute_batch(
            "DELETE FROM attempts; DELETE FROM fsrs_states; DELETE FROM topic_fsrs_states; DELETE FROM mock_sessions; DELETE FROM user_prefs; DELETE FROM question_bookmarks; DELETE FROM diagnostic_checkpoints;",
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
                Self::project_event(tx, ts, &payload)?;
                count += 1;
            }
        }
        Ok(count)
    }

    /// Clears materialized projections and replays every event atomically.
    /// Guarantees convergence regardless of the order peer chunks arrived.
    pub fn replay_all_events(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let count = Self::replay_in_tx(&tx)?;
        tx.commit()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests;
