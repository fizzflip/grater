//! Mistakes query (ranks ALL attempts per item first so resolved/skipped items never resurface).

use anyhow::Result;
use gate_domain::{ErrorCategory, MS_PER_DAY_MS, now_ms};
use rusqlite::params;
use std::str::FromStr;

use crate::dto::MistakeRowDto;
use crate::runtime::with_user_ro;

fn map_mistake_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MistakeRowDto> {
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
}

pub(crate) fn get_mistakes_inner(
    window_days: u32,
    error_tag: Option<String>,
    due_only: bool,
    topic_id: Option<String>,
    limit: u32,
) -> Result<Vec<MistakeRowDto>> {
    if let Some(ref tag) = error_tag {
        ErrorCategory::from_str(tag)?;
    }
    let cap = i64::from(limit.clamp(1, 500));
    with_user_ro(move |conn| {
        let now = now_ms();
        let rows = if due_only {
            // Rank all non-skipped attempts per item FIRST so a question answered
            // wrong once and later mastered correctly never resurfaces as a due mistake.
            let mut stmt = conn.prepare_cached(
                "WITH latest AS (
                    SELECT a.attempt_id, a.item_id, a.topic_id, a.q_type, a.score_delta,
                           a.confidence, a.error_tag, a.elapsed_ms, a.attempted_at_ms,
                           a.is_correct, a.is_skipped,
                           ROW_NUMBER() OVER (
                               PARTITION BY a.item_id
                               ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
                           ) AS rn
                    FROM attempts a
                    WHERE a.is_skipped = 0
                 )
                 SELECT r.attempt_id, r.item_id, r.topic_id,
                        COALESCE(t.title, r.topic_id) AS topic_title,
                        COALESCE(q.source_label, r.item_id) AS source_label,
                        r.q_type, r.score_delta, r.confidence, r.error_tag,
                        r.elapsed_ms, r.attempted_at_ms,
                        (r.confidence = 'SURE' AND r.is_correct = 0) AS false_mastery
                 FROM latest r
                 JOIN fsrs_states f ON f.item_id = r.item_id
                 LEFT JOIN content.topics t ON t.id = r.topic_id
                 LEFT JOIN content.questions q ON q.id = r.item_id
                 WHERE r.rn = 1
                   AND f.due_at_ms <= ?1
                   AND (
                        (?2 IS NOT NULL AND r.error_tag = ?2)
                        OR (?2 IS NULL AND (r.is_correct = 0 OR r.error_tag IS NOT NULL))
                   )
                   AND (?3 IS NULL OR r.topic_id = ?3)
                 ORDER BY r.attempted_at_ms DESC, r.attempt_id DESC
                 LIMIT ?4",
            )?;
            stmt.query_map(
                params![now, error_tag.as_deref(), topic_id.as_deref(), cap],
                map_mistake_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            let cutoff = now.saturating_sub(i64::from(window_days).saturating_mul(MS_PER_DAY_MS));
            let mut stmt = conn.prepare_cached(
                "SELECT a.attempt_id, a.item_id, a.topic_id,
                        COALESCE(t.title, a.topic_id) AS topic_title,
                        COALESCE(q.source_label, a.item_id) AS source_label,
                        a.q_type, a.score_delta, a.confidence, a.error_tag,
                        a.elapsed_ms, a.attempted_at_ms,
                        (a.confidence = 'SURE' AND a.is_correct = 0) AS false_mastery
                 FROM attempts a
                 LEFT JOIN content.topics t ON t.id = a.topic_id
                 LEFT JOIN content.questions q ON q.id = a.item_id
                 WHERE a.attempted_at_ms >= ?1
                   AND a.is_skipped = 0
                   AND (
                        (?2 IS NOT NULL AND a.error_tag = ?2)
                        OR (?2 IS NULL AND (a.is_correct = 0 OR a.error_tag IS NOT NULL))
                   )
                   AND (?3 IS NULL OR a.topic_id = ?3)
                 ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
                 LIMIT ?4",
            )?;
            stmt.query_map(
                params![cutoff, error_tag.as_deref(), topic_id.as_deref(), cap],
                map_mistake_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        Ok(rows)
    })
}
