//! SQLite storage engine: read-only content.db + read-write user_state.db.
//! Every mutation appends to `sync_events` and projects deterministically.

use anyhow::{Context, Result};
use gate_domain::{ConfidenceLevel, SyncEventPayload};
use rusqlite::{Connection, OpenFlags, Transaction, params};
use rusqlite_migration::{M, Migrations};
use std::path::Path;
use std::sync::LazyLock;

pub const CONTENT_INIT_SQL: &str = include_str!("../migrations/content/001_init.sql");

static USER_MIGRATIONS: LazyLock<Migrations<'static>> =
    LazyLock::new(|| Migrations::new(vec![M::up(include_str!("../migrations/user/001_init.sql"))]));

pub struct StorageEngine {
    pub conn: Connection,
    pub device_id: String,
}

impl StorageEngine {
    /// Opens read-write user_state.db, runs migrations, and ATTACHes read-only content.db as `content`.
    pub fn open(user_db_path: &Path, content_db_path: &Path, device_id: String) -> Result<Self> {
        let mut conn = Connection::open(user_db_path)
            .with_context(|| format!("opening user db at {}", user_db_path.display()))?;

        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        USER_MIGRATIONS.to_latest(&mut conn)?;

        let content_str = content_db_path
            .to_str()
            .context("non-UTF8 content_db_path")?;
        // Escape URI-significant characters before appending ?mode=ro.
        let escaped = content_str
            .replace('%', "%25")
            .replace('?', "%3F")
            .replace('#', "%23");
        let content_uri = format!("file:{escaped}?mode=ro");
        conn.execute("ATTACH DATABASE ?1 AS content", params![content_uri])
            .context("attaching read-only content.db (rusqlite requires SQLITE_OPEN_URI)")?;

        Ok(Self { conn, device_id })
    }

    /// Creates a brand-new content.db with schema initialized (used by gate_pack and tests).
    pub fn create_content_db(out_path: &Path) -> Result<Connection> {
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

    /// Appends a local event and immediately projects it into materialized tables atomically.
    pub fn record_event(
        &mut self,
        created_at_ms: i64,
        payload: &SyncEventPayload,
    ) -> Result<String> {
        let event_id = ulid::Ulid::new().to_string();
        let event_type = match payload {
            SyncEventPayload::Attempt { .. } => "ATTEMPT",
            SyncEventPayload::ErrorTag { .. } => "ERROR_TAG",
            SyncEventPayload::PrefUpdated { .. } => "PREF",
        };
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
                tx.execute(
                    "INSERT OR IGNORE INTO attempts (
                        attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
                        is_correct, is_skipped, elapsed_ms, expected_ms, confidence, fsrs_rating,
                        attempted_at_ms
                     ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                    params![
                        attempt_id,
                        session_id,
                        item_id,
                        topic_id,
                        q_type.as_str(),
                        *marks as i64,
                        score_delta,
                        *is_correct as i64,
                        *is_skipped as i64,
                        *elapsed_ms as i64,
                        *expected_ms as i64,
                        confidence.as_str(),
                        *fsrs_rating as i64,
                        created_at_ms
                    ],
                )?;

                let false_mastery = i64::from(*confidence == ConfidenceLevel::Sure && !*is_correct);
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
        }
        Ok(())
    }

    /// Clears materialized projections and replays every event in deterministic causal order:
    /// `(created_at_ms ASC, event_id ASC)`. ULID alone is unsafe across devices because a
    /// later-generated ULID can carry an earlier `created_at_ms`.
    /// Guarantees convergence regardless of the order peer chunks arrived.
    pub fn replay_all_events(&mut self) -> Result<usize> {
        let events: Vec<(i64, SyncEventPayload)> = {
            let mut stmt = self.conn.prepare(
                "SELECT created_at_ms, payload_json FROM sync_events
                 ORDER BY created_at_ms ASC, event_id ASC",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (ts, json) = row?;
                out.push((ts, serde_json::from_str(&json)?));
            }
            out
        };

        let tx = self.conn.transaction()?;
        tx.execute_batch("DELETE FROM attempts; DELETE FROM fsrs_states; DELETE FROM user_prefs;")?;
        for (ts, payload) in &events {
            Self::project_event(&tx, *ts, payload)?;
        }
        tx.commit()?;
        Ok(events.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_domain::{AnswerTier, ErrorCategory, MemoryStateSnapshot, QuestionType};

    fn temp_engine(name: &str, device_id: &str) -> (StorageEngine, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("grater_t1_{name}_{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let content = dir.join("content.db");
        let user = dir.join("user.db");
        StorageEngine::create_content_db(&content).unwrap();
        let engine = StorageEngine::open(&user, &content, device_id.to_string()).unwrap();
        (engine, dir)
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
        let tables: i64 = engine
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(tables >= 6);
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
    fn record_event_projects_attempt_error_tag_and_pref() {
        let (mut engine, _dir) = temp_engine("projection", "dev_a");
        let ts = 1_766_000_000_000;
        let payload = attempt_payload("a1", "q1", ConfidenceLevel::Sure, false, 1, ts + 86_400_000);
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
}
