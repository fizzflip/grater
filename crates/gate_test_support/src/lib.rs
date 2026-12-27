//! Shared test utilities for grater crates.
//!
//! Strictly depends on `gate_domain` (never `gate_storage` / `gate_scheduler` /
//! `gate_analytics`) so every crate can use it in `[dev-dependencies]` without
//! creating Cargo cycles.

use gate_domain::{SyllabusFile, SyncEventPayload, TopicDef};
use rusqlite::{Connection, Transaction, params};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Creates a unique temporary directory under `std::env::temp_dir()` and
/// removes it on drop, keeping test artifacts isolated.
pub struct TempDirGuard(PathBuf);

impl TempDirGuard {
    #[must_use]
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("grater_{name}_{}", ulid::Ulid::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Deterministic xorshift64 PRNG for repeatable simulations.
pub struct XorShift64(pub u64);

impl XorShift64 {
    #[must_use]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[must_use]
    pub fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.gen_range(i + 1);
            slice.swap(i, j);
        }
    }
}

/// Resolves the workspace root from a crate's `CARGO_MANIFEST_DIR`.
#[must_use]
pub fn repo_root(manifest_dir: &str) -> PathBuf {
    Path::new(manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("crate lives under <root>/crates/<name>")
        .to_path_buf()
}

/// Resolves the compiled content pack: `out/` when built locally, committed
/// `app/assets/` in fresh clones and CI.
#[must_use]
pub fn compiled_content_db(root: &Path) -> Option<PathBuf> {
    [
        root.join("out/content.db"),
        root.join("app/assets/content.db"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

/// Resolves the compiled WebP asset pack: `out/` locally, committed `app/assets/` in CI.
#[must_use]
pub fn compiled_assets_bin(root: &Path) -> Option<PathBuf> {
    [
        root.join("out/assets.bin"),
        root.join("app/assets/assets.bin"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

/// Lowercase SHA-256 hex digest of an in-memory byte slice.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Lowercase SHA-256 hex digest of a file's contents.
#[must_use]
pub fn sha256_file(path: &Path) -> String {
    sha256_hex(&std::fs::read(path).unwrap())
}

/// Parses `content_repo/syllabus.yaml` via the production `serde-saphyr` + `SyllabusFile` schema.
#[must_use]
pub fn parse_syllabus_yaml(path: &Path) -> Vec<TopicDef> {
    let raw = std::fs::read_to_string(path).unwrap();
    let parsed: SyllabusFile = serde_saphyr::from_str(&raw).unwrap();
    parsed.topics
}

/// Inserts a raw `sync_events` row and projects it using the caller-provided projector
/// (keeps `gate_test_support` free of a dependency cycle on `gate_storage`).
pub fn insert_raw_event_with(
    conn: &mut Connection,
    event_id: &str,
    device_id: &str,
    created_at_ms: i64,
    payload: &SyncEventPayload,
    project: impl FnOnce(&Transaction<'_>, i64, &SyncEventPayload) -> anyhow::Result<()>,
) {
    let event_type = payload.event_type();
    let payload_json = serde_json::to_string(payload).unwrap();
    let tx = conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![event_id, device_id, event_type, payload_json, created_at_ms],
    )
    .unwrap();
    project(&tx, created_at_ms, payload).unwrap();
    tx.commit().unwrap();
}

/// Snapshot of materialized `(attempts, fsrs_states, user_prefs)` rows for replay-determinism tests.
pub type ProjectionDump = (Vec<String>, Vec<String>, Vec<String>);

/// Dumps materialized user-state projections in deterministic primary-key order.
#[must_use]
pub fn dump_projection(conn: &Connection) -> ProjectionDump {
    let attempts = conn
        .prepare(
            "SELECT attempt_id, item_id, topic_id, q_type, marks, score_delta, is_correct,
                    confidence, error_tag, fsrs_rating, attempted_at_ms
             FROM attempts ORDER BY attempt_id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{}|{}|{}|{:.4}|{}|{}|{:?}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();

    let fsrs = conn
        .prepare(
            "SELECT item_id, item_scope, stability, stability_fast, difficulty,
                    due_at_ms, last_review_ms, reps, lapses, false_mastery_flag
             FROM fsrs_states ORDER BY item_id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{:.5}|{:.5}|{:.5}|{}|{}|{}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();

    let prefs = conn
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

/// Inserts a topic row into a freshly created synthetic `content.db`.
pub fn insert_topic(
    conn: &Connection,
    id: &str,
    domain: &str,
    title: &str,
    weight: f64,
    mins: i64,
    deprecated_2027: bool,
) {
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, domain, title, weight, mins, i64::from(deprecated_2027)],
    )
    .unwrap();
}

/// Inserts a gradeable question row into a freshly created synthetic `content.db`.
#[allow(clippy::too_many_arguments)]
pub fn insert_gradeable_question(
    conn: &Connection,
    id: &str,
    topic_id: &str,
    q_type: &str,
    marks: i64,
    neg_marks: f64,
    expected_secs: i64,
    source_label: &str,
    year: i64,
    prompt_ast: &str,
    answer_json: &str,
    solution_ast: &str,
) {
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            discrepancy_ids, prompt_ast, answer_json, solution_ast
         ) VALUES (?1,?2,?3,?4,?5,?6,3,1,?7,?8,0,'OFFICIAL','[]',?9,?10,?11)",
        params![
            id,
            topic_id,
            q_type,
            marks,
            neg_marks,
            expected_secs,
            source_label,
            year,
            prompt_ast,
            answer_json,
            solution_ast
        ],
    )
    .unwrap();
}

/// Converts Unix days since 1970-01-01 to `(year, month, day)` (Howard Hinnant algorithm).
#[must_use]
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

/// Formats a UTC day count since Unix epoch as `YYYY-MM-DD`.
#[must_use]
pub fn iso_from_days(days_since_epoch: i64) -> String {
    let (y, m, d) = civil_from_days(days_since_epoch);
    format!("{y:04}-{m:02}-{d:02}")
}
