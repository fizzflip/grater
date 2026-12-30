//! Syllabus coverage, topic PYQ sheets (indexed via `idx_q_topic`, zero `search_fts` scan), and concept cards.

use anyhow::Result;
use gate_domain::{TOPIC_MASTERED_THRESHOLD, now_ms};
use gate_scheduler::topic_retrievabilities_in_tx;
use gate_storage::sql_i64_to_u32;
use rusqlite::params;
use std::collections::HashMap;

use crate::dto::{ConceptCardDto, TopicProgressDto, TopicQuestionRowDto, TopicTitleDto};
use crate::runtime::{with_ro, with_user_ro, with_user_ro_fsrs_mut};

pub(crate) fn get_topic_titles_inner() -> Result<Vec<TopicTitleDto>> {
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

pub(crate) fn get_topic_question_ids_inner(topic_id: String, limit: u32) -> Result<Vec<String>> {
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

pub(crate) fn get_topic_cards_inner(topic_id: String) -> Result<Vec<ConceptCardDto>> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT id, topic_id, card_category, title, ast_json
             FROM concept_cards
             WHERE topic_id = ?1
             ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![topic_id], |r| {
                Ok(ConceptCardDto {
                    id: r.get(0)?,
                    topic_id: r.get(1)?,
                    card_category: r.get(2)?,
                    title: r.get(3)?,
                    ast_json: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub(crate) fn get_syllabus_progress_inner() -> Result<Vec<TopicProgressDto>> {
    with_user_ro_fsrs_mut(|conn, fsrs| {
        let tx = conn.transaction()?;
        let now = now_ms();
        let recalls = topic_retrievabilities_in_tx(&tx, fsrs, now)?;

        let topics: Vec<(String, String, String, f64, bool)> = {
            let mut stmt = tx.prepare_cached(
                "SELECT id, domain, title, cs_weight, deprecated_2027
                 FROM content.topics
                 ORDER BY domain ASC, id ASC",
            )?;
            stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get::<_, i64>(4)? != 0,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut prereqs_by_topic: HashMap<String, Vec<String>> = HashMap::new();
        let mut unlocks_by_topic: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut stmt = tx.prepare_cached(
                "SELECT tp.topic_id, tp.prereq_id
                 FROM content.topic_prereqs tp
                 JOIN content.topics pt ON pt.id = tp.prereq_id
                 WHERE pt.deprecated_2027 = 0
                 ORDER BY tp.topic_id, tp.prereq_id",
            )?;
            for row in
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            {
                let (tid, pid) = row?;
                prereqs_by_topic
                    .entry(tid.clone())
                    .or_default()
                    .push(pid.clone());
                unlocks_by_topic.entry(pid).or_default().push(tid);
            }
        }

        let mut q_counts: HashMap<String, (u32, u32)> = HashMap::new();
        {
            let mut stmt = tx.prepare_cached(
                "SELECT topic_id, COUNT(*), COALESCE(SUM(gradeable), 0)
                 FROM content.questions
                 GROUP BY topic_id",
            )?;
            for row in stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                    sql_i64_to_u32(2, r.get::<_, i64>(2)?)?,
                ))
            })? {
                let (tid, total, grad) = row?;
                q_counts.insert(tid, (total, grad));
            }
        }

        // Scope seen_n strictly to active gradeable questions so seen_n <= gradeable_n always holds.
        let mut seen_counts: HashMap<String, u32> = HashMap::new();
        {
            let mut stmt = tx.prepare_cached(
                "SELECT q.topic_id, COUNT(DISTINCT a.item_id)
                 FROM attempts a
                 JOIN content.questions q ON q.id = a.item_id
                 WHERE a.is_skipped = 0 AND q.gradeable = 1 AND q.deprecated_2027 = 0
                 GROUP BY q.topic_id",
            )?;
            for row in stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                ))
            })? {
                let (tid, n) = row?;
                seen_counts.insert(tid, n);
            }
        }

        let mut due_counts: HashMap<String, u32> = HashMap::new();
        {
            let mut stmt = tx.prepare_cached(
                "SELECT q.topic_id, COUNT(*)
                 FROM fsrs_states f
                 JOIN content.questions q ON q.id = f.item_id
                 WHERE f.due_at_ms <= ?1 AND q.gradeable = 1 AND q.deprecated_2027 = 0
                 GROUP BY q.topic_id",
            )?;
            for row in stmt.query_map(params![now], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                ))
            })? {
                let (tid, n) = row?;
                due_counts.insert(tid, n);
            }
        }

        let mut card_counts: HashMap<String, u32> = HashMap::new();
        {
            let mut stmt = tx.prepare_cached(
                "SELECT topic_id, COUNT(*) FROM content.concept_cards GROUP BY topic_id",
            )?;
            for row in stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                ))
            })? {
                let (tid, n) = row?;
                card_counts.insert(tid, n);
            }
        }

        Ok(topics
            .into_iter()
            .map(|(id, domain, title, cs_weight, deprecated_2027)| {
                let r = recalls.get(&id).copied().unwrap_or(0.0);
                let prereq_ids = prereqs_by_topic.remove(&id).unwrap_or_default();
                let weak_prereq_ids = prereq_ids
                    .iter()
                    .filter(|pid| {
                        recalls.get(*pid).copied().unwrap_or(0.0) < TOPIC_MASTERED_THRESHOLD
                    })
                    .cloned()
                    .collect();
                let unlock_ids = unlocks_by_topic.remove(&id).unwrap_or_default();
                let (total_n, gradeable_n) = q_counts.get(&id).copied().unwrap_or((0, 0));
                TopicProgressDto {
                    id: id.clone(),
                    domain,
                    title,
                    cs_weight,
                    deprecated_2027,
                    recall_pct: r * 100.0,
                    mastered: !deprecated_2027 && r >= TOPIC_MASTERED_THRESHOLD,
                    seen_n: seen_counts.get(&id).copied().unwrap_or(0),
                    total_n,
                    gradeable_n,
                    due_n: due_counts.get(&id).copied().unwrap_or(0),
                    prereq_ids,
                    unlock_ids,
                    weak_prereq_ids,
                    card_count: card_counts.get(&id).copied().unwrap_or(0),
                }
            })
            .collect())
    })
}

pub(crate) fn get_topic_questions_inner(
    topic_id: String,
    year_min: Option<i64>,
    year_max: Option<i64>,
    gradeable_only: bool,
    limit: u32,
) -> Result<Vec<TopicQuestionRowDto>> {
    let cap = i64::from(limit.clamp(1, 500));
    with_user_ro(move |conn| {
        let now = now_ms();
        // Uses questions.search_title + idx_q_topic (NULLs sort last natively on DESC).
        let mut stmt = conn.prepare_cached(
            "WITH latest AS (
                SELECT item_id, is_correct, is_skipped,
                       ROW_NUMBER() OVER (
                           PARTITION BY item_id
                           ORDER BY attempted_at_ms DESC, attempt_id DESC
                       ) AS rn
                FROM attempts
                WHERE topic_id = ?1
             )
             SELECT q.id, q.q_type, q.marks, q.year, q.source_label,
                    CASE WHEN q.search_title != '' THEN q.search_title ELSE q.source_label END,
                    q.gradeable, q.deprecated_2027, q.repeat_of,
                    l.item_id IS NOT NULL AS attempted,
                    CASE WHEN l.item_id IS NULL OR l.is_skipped = 1 THEN NULL ELSE l.is_correct END AS last_correct,
                    COALESCE(f.due_at_ms <= ?2 AND q.gradeable = 1 AND q.deprecated_2027 = 0, 0) AS is_due,
                    COALESCE(b.is_bookmarked, 0) AS is_bookmarked,
                    CASE WHEN b.note_text IS NOT NULL AND b.note_text != '' THEN 1 ELSE 0 END AS has_note
             FROM content.questions q
             LEFT JOIN latest l ON l.item_id = q.id AND l.rn = 1
             LEFT JOIN fsrs_states f ON f.item_id = q.id
             LEFT JOIN question_bookmarks b ON b.item_id = q.id
             WHERE q.topic_id = ?1
               AND (?3 IS NULL OR q.year >= ?3)
               AND (?4 IS NULL OR q.year <= ?4)
               AND (?5 = 0 OR (q.gradeable = 1 AND q.deprecated_2027 = 0))
             ORDER BY q.year DESC, q.id ASC
             LIMIT ?6",
        )?;
        let rows = stmt
            .query_map(
                params![
                    topic_id,
                    now,
                    year_min,
                    year_max,
                    i64::from(gradeable_only),
                    cap
                ],
                |r| {
                    let last_correct_i: Option<i64> = r.get(10)?;
                    Ok(TopicQuestionRowDto {
                        id: r.get(0)?,
                        q_type: r.get(1)?,
                        marks: r.get(2)?,
                        year: r.get(3)?,
                        source_label: r.get(4)?,
                        search_title: r.get(5)?,
                        gradeable: r.get::<_, i64>(6)? != 0,
                        deprecated_2027: r.get::<_, i64>(7)? != 0,
                        repeat_of: r.get(8)?,
                        attempted: r.get::<_, i64>(9)? != 0,
                        last_correct: last_correct_i.map(|v| v != 0),
                        is_due: r.get::<_, i64>(11)? != 0,
                        is_bookmarked: r.get::<_, i64>(12)? != 0,
                        has_note: r.get::<_, i64>(13)? != 0,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}
