//! Offline JSON snapshot export serialization.

use anyhow::Result;
use gate_domain::now_ms;
use rusqlite::Connection;
use serde::Serialize;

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
struct ExportSnapshot {
    version: u32,
    exported_at_ms: i64,
    prefs: Vec<(String, String)>,
    fsrs_states: Vec<ExportFsrsRow>,
    attempts: Vec<ExportAttemptRow>,
    sessions: Vec<ExportSessionRow>,
}

pub(crate) fn build_export_json(conn: &mut Connection) -> Result<String> {
    let tx = conn.transaction()?;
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
    drop(tx);
    Ok(serde_json::to_string_pretty(&ExportSnapshot {
        version: 1,
        exported_at_ms: now_ms(),
        prefs,
        fsrs_states,
        attempts,
        sessions,
    })?)
}
