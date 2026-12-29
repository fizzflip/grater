//! Offline JSON snapshot export and validated lossless event-log import (`version: 4`).

use anyhow::{Context, Result, bail};
use gate_domain::{SyncEventPayload, now_ms};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::date::parse_exam_date_ms;
use crate::dto::CheckpointSnapshot;
use crate::runtime::EXAM_DATE_PREF_KEY;

pub(crate) const BACKUP_FORMAT_VERSION: u32 = 4;
pub(crate) const MAX_BACKUP_JSON_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(crate) struct ExportSyncEventRow {
    pub(crate) event_id: String,
    pub(crate) device_id: String,
    pub(crate) event_type: String,
    pub(crate) payload_json: String,
    pub(crate) created_at_ms: i64,
}

#[derive(Serialize)]
struct ExportFsrsRow {
    item_id: String,
    scope: String,
    stability: f64,
    stability_fast: f64,
    difficulty: f64,
    due_at_ms: i64,
    last_review_ms: i64,
    reps: i64,
    lapses: i64,
    false_mastery_flag: i64,
}

#[derive(Serialize)]
struct ExportAttemptRow {
    attempt_id: String,
    session_id: Option<String>,
    item_id: String,
    topic_id: String,
    q_type: String,
    marks: i64,
    score_delta: f64,
    is_correct: i64,
    is_skipped: i64,
    elapsed_ms: i64,
    expected_ms: i64,
    confidence: String,
    error_tag: Option<String>,
    fsrs_rating: i64,
    attempted_at_ms: i64,
}

#[derive(Serialize)]
struct ExportSessionRow {
    session_id: String,
    mode: String,
    started_at_ms: i64,
    finished_at_ms: Option<i64>,
    total_score: Option<f64>,
    neg_bleed: Option<f64>,
}

#[derive(Serialize)]
struct ExportBookmarkRow {
    item_id: String,
    is_bookmarked: i64,
    bookmark_updated_at_ms: i64,
    note_text: String,
    note_updated_at_ms: i64,
}

#[derive(Serialize)]
struct ExportCheckpointRow {
    checkpoint_id: String,
    label: String,
    is_baseline: i64,
    created_at_ms: i64,
    attempts_n: i64,
    snapshot: CheckpointSnapshot,
}

#[derive(Serialize)]
struct ExportSnapshot {
    version: u32,
    exported_at_ms: i64,
    sync_events: Vec<ExportSyncEventRow>,
    prefs: Vec<(String, String)>,
    fsrs_states: Vec<ExportFsrsRow>,
    attempts: Vec<ExportAttemptRow>,
    sessions: Vec<ExportSessionRow>,
    bookmarks: Vec<ExportBookmarkRow>,
    checkpoints: Vec<ExportCheckpointRow>,
}

#[derive(Deserialize)]
struct ImportBackupPayload {
    version: u32,
    sync_events: Vec<ExportSyncEventRow>,
}

/// Strictly validates a backup JSON blob before any database lock or transaction is opened.
pub(crate) fn parse_and_validate_backup(json: &str) -> Result<Vec<ExportSyncEventRow>> {
    if json.len() > MAX_BACKUP_JSON_BYTES {
        bail!(
            "backup file exceeds {} MiB limit",
            MAX_BACKUP_JSON_BYTES / (1024 * 1024)
        );
    }
    let parsed: ImportBackupPayload =
        serde_json::from_str(json).context("invalid backup JSON format")?;
    if parsed.version != BACKUP_FORMAT_VERSION {
        bail!(
            "unsupported backup version {}; expected version {BACKUP_FORMAT_VERSION} (v1-v3 snapshots omit sync_events and cannot be restored losslessly)",
            parsed.version
        );
    }
    for (idx, ev) in parsed.sync_events.iter().enumerate() {
        if ev.event_id.trim().is_empty() {
            bail!("sync_events[{idx}] has empty event_id");
        }
        if ev.device_id.trim().is_empty() {
            bail!("sync_events[{idx}] has empty device_id");
        }
        if ev.created_at_ms < 0 {
            bail!(
                "sync_events[{idx}] has negative created_at_ms {}",
                ev.created_at_ms
            );
        }
        let payload: SyncEventPayload = serde_json::from_str(&ev.payload_json)
            .with_context(|| format!("sync_events[{idx}] invalid payload_json"))?;
        if payload.event_type() != ev.event_type {
            bail!(
                "sync_events[{idx}] event_type mismatch: row={} payload={}",
                ev.event_type,
                payload.event_type()
            );
        }
        match &payload {
            SyncEventPayload::PrefUpdated { key, val_json } if key == EXAM_DATE_PREF_KEY => {
                let val: serde_json::Value = serde_json::from_str(val_json)
                    .with_context(|| format!("sync_events[{idx}] invalid exam_date_iso JSON"))?;
                let iso = val
                    .as_str()
                    .with_context(|| format!("sync_events[{idx}] exam_date_iso must be string"))?;
                parse_exam_date_ms(iso)
                    .with_context(|| format!("sync_events[{idx}] invalid exam_date_iso"))?;
            }
            SyncEventPayload::CheckpointSaved {
                snapshot_json,
                checkpoint_id,
                ..
            } => {
                let _: CheckpointSnapshot =
                    serde_json::from_str(snapshot_json).with_context(|| {
                        format!("sync_events[{idx}] invalid checkpoint snapshot {checkpoint_id}")
                    })?;
            }
            _ => {}
        }
    }
    Ok(parsed.sync_events)
}

pub(crate) fn build_export_json(conn: &Connection) -> Result<String> {
    // Mutex<Connection> ensures exclusive access on the read-only WAL handle;
    // a deferred transaction gives a consistent MVCC snapshot across all tables.
    let tx = conn.unchecked_transaction()?;
    let sync_events: Vec<ExportSyncEventRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT event_id, device_id, event_type, payload_json, created_at_ms
             FROM sync_events
             ORDER BY created_at_ms ASC, event_id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(ExportSyncEventRow {
                event_id: r.get(0)?,
                device_id: r.get(1)?,
                event_type: r.get(2)?,
                payload_json: r.get(3)?,
                created_at_ms: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let prefs: Vec<(String, String)> = {
        let mut stmt =
            tx.prepare_cached("SELECT key, val_json FROM user_prefs ORDER BY key ASC")?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let fsrs_states: Vec<ExportFsrsRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT item_id, item_scope, stability, stability_fast, difficulty, due_at_ms,
                        last_review_ms, reps, lapses, false_mastery_flag
                 FROM fsrs_states ORDER BY item_id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(ExportFsrsRow {
                item_id: r.get(0)?,
                scope: r.get(1)?,
                stability: r.get(2)?,
                stability_fast: r.get(3)?,
                difficulty: r.get(4)?,
                due_at_ms: r.get(5)?,
                last_review_ms: r.get(6)?,
                reps: r.get(7)?,
                lapses: r.get(8)?,
                false_mastery_flag: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let attempts: Vec<ExportAttemptRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
                        is_correct, is_skipped, elapsed_ms, expected_ms, confidence, error_tag,
                        fsrs_rating, attempted_at_ms
                 FROM attempts ORDER BY attempted_at_ms ASC, attempt_id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(ExportAttemptRow {
                attempt_id: r.get(0)?,
                session_id: r.get(1)?,
                item_id: r.get(2)?,
                topic_id: r.get(3)?,
                q_type: r.get(4)?,
                marks: r.get(5)?,
                score_delta: r.get(6)?,
                is_correct: r.get(7)?,
                is_skipped: r.get(8)?,
                elapsed_ms: r.get(9)?,
                expected_ms: r.get(10)?,
                confidence: r.get(11)?,
                error_tag: r.get(12)?,
                fsrs_rating: r.get(13)?,
                attempted_at_ms: r.get(14)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let sessions: Vec<ExportSessionRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT session_id, mode, started_at_ms, finished_at_ms, total_score, neg_bleed
                 FROM mock_sessions ORDER BY started_at_ms ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(ExportSessionRow {
                session_id: r.get(0)?,
                mode: r.get(1)?,
                started_at_ms: r.get(2)?,
                finished_at_ms: r.get(3)?,
                total_score: r.get(4)?,
                neg_bleed: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let bookmarks: Vec<ExportBookmarkRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT item_id, is_bookmarked, bookmark_updated_at_ms, note_text, note_updated_at_ms
             FROM question_bookmarks
             WHERE bookmark_updated_at_ms > 0 OR note_updated_at_ms > 0
             ORDER BY item_id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(ExportBookmarkRow {
                item_id: r.get(0)?,
                is_bookmarked: r.get(1)?,
                bookmark_updated_at_ms: r.get(2)?,
                note_text: r.get(3)?,
                note_updated_at_ms: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let checkpoints: Vec<ExportCheckpointRow> = {
        let mut stmt = tx.prepare_cached(
            "SELECT checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snapshot_json
             FROM diagnostic_checkpoints
             ORDER BY created_at_ms ASC, checkpoint_id ASC",
        )?;
        let raw_rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(raw_rows.len());
        for (checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snap_json) in raw_rows {
            let snapshot: CheckpointSnapshot = serde_json::from_str(&snap_json)?;
            out.push(ExportCheckpointRow {
                checkpoint_id,
                label,
                is_baseline,
                created_at_ms,
                attempts_n,
                snapshot,
            });
        }
        out
    };
    drop(tx);
    Ok(serde_json::to_string_pretty(&ExportSnapshot {
        version: BACKUP_FORMAT_VERSION,
        exported_at_ms: now_ms(),
        sync_events,
        prefs,
        fsrs_states,
        attempts,
        sessions,
        bookmarks,
        checkpoints,
    })?)
}
