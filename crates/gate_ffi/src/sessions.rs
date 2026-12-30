//! Sprint session lifecycle, orphan recovery, and completed session history queries.

use anyhow::{Result, bail};
use gate_domain::{SessionMode, SyncEventPayload, now_ms};
use gate_storage::StorageEngine;
use rusqlite::{Connection, OptionalExtension, params};

use crate::dto::SprintHistoryRowDto;
use crate::runtime::{with_rw, with_user_ro};

use std::str::FromStr;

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
/// process exit. Empty 0-attempt stubs are left unfinalized so Sprint History stays clean.
pub(crate) fn finalize_orphaned_sessions(storage: &mut StorageEngine, ts_ms: i64) -> Result<()> {
    let orphans: Vec<String> = {
        let mut stmt = storage.conn.prepare_cached(
            "SELECT s.session_id
             FROM mock_sessions s
             WHERE s.finished_at_ms IS NULL
               AND EXISTS (SELECT 1 FROM attempts a WHERE a.session_id = s.session_id)
             ORDER BY s.started_at_ms ASC, s.session_id ASC",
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

pub(crate) fn start_sprint_session_inner(mode: String) -> Result<String> {
    let valid_mode = SessionMode::from_str(&mode)?.as_str().to_string();
    with_rw(move |rt| {
        let ts_ms = now_ms();
        let session_id = rt.storage.next_event_id()?;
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

pub(crate) fn finish_sprint_session_inner(session_id: String) -> Result<()> {
    with_rw(move |rt| {
        let finished_at: Option<Option<i64>> = rt
            .storage
            .conn
            .query_row(
                "SELECT finished_at_ms FROM mock_sessions WHERE session_id = ?1 LIMIT 1",
                params![session_id],
                |r| r.get(0),
            )
            .optional()?;
        match finished_at {
            None => bail!("session not found: {session_id}"),
            Some(Some(_)) => return Ok(()),
            Some(None) => {}
        }
        let ts_ms = now_ms();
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

pub(crate) fn get_sprint_history_inner(limit: u32) -> Result<Vec<SprintHistoryRowDto>> {
    with_user_ro(move |conn| {
        let sql = "SELECT s.session_id, s.mode, s.started_at_ms, s.finished_at_ms,
                    COALESCE(s.total_score, 0.0), COALESCE(s.neg_bleed, 0.0),
                    COUNT(a.attempt_id),
                    COALESCE(SUM(a.is_correct), 0),
                    COALESCE(SUM(a.is_skipped), 0),
                    COALESCE(SUM(CASE WHEN a.is_correct = 0 AND a.is_skipped = 0 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(a.elapsed_ms), 0)
             FROM mock_sessions s
             JOIN attempts a ON a.session_id = s.session_id
             WHERE s.finished_at_ms IS NOT NULL
             GROUP BY s.session_id
             ORDER BY s.started_at_ms DESC, s.session_id DESC
             LIMIT ?1";
        let mut stmt = conn.prepare_cached(sql)?;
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
