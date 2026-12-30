//! Diagnostic checkpoints (consistent 30d window + live FSRS-7) and domain-interleaved weekly drill.

use anyhow::{Context, Result};
use fsrs::FSRS;
use gate_analytics::build_dashboard_with_recalls;
use gate_domain::{
    BASELINE_CHECKPOINT_ATTEMPTS, MS_PER_DAY_MS, SyncEventPayload, TOPIC_MASTERED_THRESHOLD, now_ms,
};
use gate_scheduler::topic_retrievabilities_in_tx;
use gate_storage::sql_i64_to_u32;
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, HashSet, VecDeque};

use crate::dto::{CheckpointSnapshot, DiagnosticCheckpointDto, SubjectMasteryDto};
use crate::runtime::{RwEngine, with_rw, with_user_ro, with_user_ro_fsrs_mut};

const CHECKPOINT_WINDOW_DAYS: u32 = 30;

fn build_checkpoint_snapshot(
    conn: &Connection,
    fsrs: &FSRS,
    ts_ms: i64,
) -> Result<(u32, CheckpointSnapshot)> {
    let since_ms =
        ts_ms.saturating_sub(i64::from(CHECKPOINT_WINDOW_DAYS).saturating_mul(MS_PER_DAY_MS));
    let (attempts_n_i64, win_n_i64, win_correct_i64, total_bleed_raw): (i64, i64, i64, f64) = conn
        .query_row(
            "SELECT
                COUNT(*),
                COALESCE(SUM(CASE WHEN attempted_at_ms >= ?1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN attempted_at_ms >= ?1 AND is_correct = 1 THEN 1 ELSE 0 END), 0),
                COALESCE(ABS(SUM(CASE WHEN attempted_at_ms >= ?1 AND score_delta < 0 THEN score_delta ELSE 0.0 END)), 0.0)
             FROM attempts
             WHERE is_skipped = 0",
            params![since_ms],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let attempts_n = sql_i64_to_u32(0, attempts_n_i64)?;
    let accuracy_pct = if win_n_i64 > 0 {
        (win_correct_i64 as f64 / win_n_i64 as f64) * 100.0
    } else {
        0.0
    };
    let total_bleed = (total_bleed_raw * 100.0).round() / 100.0;
    // Caller already materialized topic_fsrs_states on non-skipped submit; fold cleanly without writing.
    let recalls = topic_retrievabilities_in_tx(conn, fsrs, ts_ms)?;
    let dash = build_dashboard_with_recalls(conn, ts_ms, CHECKPOINT_WINDOW_DAYS, &recalls)?;
    let false_mastery_hits = dash
        .calibration
        .iter()
        .map(|c| c.false_mastery_hits)
        .sum::<u32>();

    let seen_topics: HashSet<String> = {
        let mut stmt =
            conn.prepare_cached("SELECT DISTINCT topic_id FROM attempts WHERE is_skipped = 0")?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?
    };

    let active_topics: Vec<(String, String)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, domain FROM content.topics WHERE deprecated_2027 = 0 ORDER BY domain, id",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut by_domain: BTreeMap<String, (u32, u32, u32, f64)> = BTreeMap::new();
    let mut recall_sum = 0.0;
    let mut topics_mastered = 0u32;
    for (tid, domain) in &active_topics {
        let r = recalls.get(tid).copied().unwrap_or(0.0);
        let mastered = r >= TOPIC_MASTERED_THRESHOLD;
        let seen = seen_topics.contains(tid);
        if mastered {
            topics_mastered += 1;
        }
        recall_sum += r;
        let entry = by_domain.entry(domain.clone()).or_insert((0, 0, 0, 0.0));
        entry.0 += u32::from(mastered);
        entry.1 += u32::from(seen);
        entry.2 += 1;
        entry.3 += r * 100.0;
    }
    let topics_total = u32::try_from(active_topics.len()).context("topics_total overflow")?;
    let mean_recall_pct = if topics_total > 0 {
        (recall_sum / f64::from(topics_total)) * 100.0
    } else {
        0.0
    };
    let subjects = by_domain
        .into_iter()
        .map(
            |(domain, (mastered, seen, total, sum_pct))| SubjectMasteryDto {
                domain,
                mastered,
                seen,
                total,
                avg_recall_pct: if total > 0 {
                    sum_pct / f64::from(total)
                } else {
                    0.0
                },
            },
        )
        .collect();

    Ok((
        attempts_n,
        CheckpointSnapshot {
            total_bleed,
            accuracy_pct,
            false_mastery_hits,
            mean_recall_pct,
            topics_mastered,
            topics_total,
            recommended_detox: dash.recommended_detox.into(),
            subjects,
        },
    ))
}

fn record_checkpoint_inner(
    rt: &mut RwEngine,
    label: String,
    is_baseline: bool,
    ts_ms: i64,
) -> Result<DiagnosticCheckpointDto> {
    let (attempts_n, snap) = build_checkpoint_snapshot(&rt.storage.conn, &rt.fsrs, ts_ms)?;
    let checkpoint_id = rt.storage.next_event_id()?;
    let snapshot_json = serde_json::to_string(&snap)?;
    rt.storage.record_event(
        ts_ms,
        &SyncEventPayload::CheckpointSaved {
            checkpoint_id: checkpoint_id.clone(),
            label: label.clone(),
            is_baseline,
            attempts_n,
            snapshot_json,
        },
    )?;
    if is_baseline {
        rt.baseline_ms = Some(rt.baseline_ms.map_or(ts_ms, |b| b.min(ts_ms)));
    }
    rt.last_checkpoint_ms = Some(rt.last_checkpoint_ms.map_or(ts_ms, |l| l.max(ts_ms)));
    Ok(DiagnosticCheckpointDto {
        checkpoint_id,
        label,
        is_baseline,
        created_at_ms: ts_ms,
        attempts_n,
        total_bleed: snap.total_bleed,
        accuracy_pct: snap.accuracy_pct,
        false_mastery_hits: snap.false_mastery_hits,
        mean_recall_pct: snap.mean_recall_pct,
        topics_mastered: snap.topics_mastered,
        topics_total: snap.topics_total,
        recommended_detox: snap.recommended_detox,
        subjects: snap.subjects,
    })
}

pub(crate) fn maybe_record_auto_checkpoint(rt: &mut RwEngine, ts_ms: i64) -> Result<()> {
    // Avoid extra queries on every submit while a fresh checkpoint already exists.
    if let (Some(_), Some(last_ms)) = (rt.baseline_ms, rt.last_checkpoint_ms)
        && ts_ms >= last_ms
        && ts_ms.saturating_sub(last_ms) < 7 * MS_PER_DAY_MS
    {
        return Ok(());
    }
    let attempts_n: i64 = rt.storage.conn.query_row(
        "SELECT COUNT(*) FROM attempts WHERE is_skipped = 0",
        [],
        |r| r.get(0),
    )?;
    if attempts_n < i64::from(BASELINE_CHECKPOINT_ATTEMPTS) {
        return Ok(());
    }
    let Some(base_ms) = rt.baseline_ms else {
        record_checkpoint_inner(rt, "Baseline".into(), true, ts_ms)?;
        return Ok(());
    };
    if let Some(last) = rt.last_checkpoint_ms
        && ts_ms.saturating_sub(last) >= 7 * MS_PER_DAY_MS
    {
        let day = (ts_ms.saturating_sub(base_ms) / MS_PER_DAY_MS).max(7);
        record_checkpoint_inner(rt, format!("Day {day} checkpoint"), false, ts_ms)?;
    }
    Ok(())
}

pub(crate) fn save_checkpoint_inner(label: String) -> Result<DiagnosticCheckpointDto> {
    let trimmed = label.trim().to_string();
    let final_label = if trimmed.is_empty() {
        "Checkpoint".to_string()
    } else if trimmed.chars().count() > 64 {
        trimmed.chars().take(64).collect()
    } else {
        trimmed
    };
    with_rw(move |rt| {
        let ts_ms = now_ms();
        let attempts_n: i64 = rt.storage.conn.query_row(
            "SELECT COUNT(*) FROM attempts WHERE is_skipped = 0",
            [],
            |r| r.get(0),
        )?;
        // Only mark manual save as Baseline once the user has >= 10 graded attempts,
        // so early snapshots never lock out the automatic 10-attempt Baseline.
        let is_baseline =
            rt.baseline_ms.is_none() && attempts_n >= i64::from(BASELINE_CHECKPOINT_ATTEMPTS);
        record_checkpoint_inner(rt, final_label, is_baseline, ts_ms)
    })
}

pub(crate) fn get_checkpoints_inner() -> Result<Vec<DiagnosticCheckpointDto>> {
    with_user_ro(|conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snapshot_json
             FROM diagnostic_checkpoints
             ORDER BY created_at_ms DESC, checkpoint_id DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                    r.get::<_, i64>(3)?,
                    sql_i64_to_u32(4, r.get::<_, i64>(4)?)?,
                    r.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snap_json) in rows {
            let snap: CheckpointSnapshot = serde_json::from_str(&snap_json)
                .with_context(|| format!("parsing checkpoint snapshot {checkpoint_id}"))?;
            out.push(DiagnosticCheckpointDto {
                checkpoint_id,
                label,
                is_baseline,
                created_at_ms,
                attempts_n,
                total_bleed: snap.total_bleed,
                accuracy_pct: snap.accuracy_pct,
                false_mastery_hits: snap.false_mastery_hits,
                mean_recall_pct: snap.mean_recall_pct,
                topics_mastered: snap.topics_mastered,
                topics_total: snap.topics_total,
                recommended_detox: snap.recommended_detox,
                subjects: snap.subjects,
            });
        }
        Ok(out)
    })
}

/// Builds a domain-interleaved weekly checkpoint drill combining due unresolved mistakes
/// (balanced per domain via `ROW_NUMBER()`) and weak high-weight active topics (batched query).
pub(crate) fn get_checkpoint_drill_ids_inner(limit: u32) -> Result<Vec<String>> {
    let cap = limit.clamp(1, 25) as usize;
    with_user_ro_fsrs_mut(move |conn, fsrs| {
        let tx = conn.transaction()?;
        let now = now_ms();
        let mut by_domain: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut used: HashSet<String> = HashSet::new();

        {
            let mut stmt = tx.prepare_cached(
                "WITH latest AS (
                    SELECT item_id, is_correct, is_skipped, error_tag,
                           ROW_NUMBER() OVER (
                               PARTITION BY item_id
                               ORDER BY attempted_at_ms DESC, attempt_id DESC
                           ) AS rn
                    FROM attempts
                    WHERE is_skipped = 0
                 ),
                 due_mistakes AS (
                    SELECT q.id, t.domain, f.due_at_ms,
                           ROW_NUMBER() OVER (
                               PARTITION BY t.domain
                               ORDER BY f.due_at_ms ASC, q.id ASC
                           ) AS drn
                    FROM latest l
                    JOIN fsrs_states f ON f.item_id = l.item_id
                    JOIN content.questions q ON q.id = l.item_id
                    JOIN content.topics t ON t.id = q.topic_id
                    WHERE l.rn = 1
                      AND (l.is_correct = 0 OR l.error_tag IS NOT NULL)
                      AND f.due_at_ms <= ?1
                      AND q.gradeable = 1
                      AND q.deprecated_2027 = 0
                 )
                 SELECT id, domain FROM due_mistakes
                 WHERE drn <= 6
                 ORDER BY due_at_ms ASC, id ASC",
            )?;
            for row in stmt.query_map(params![now], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })? {
                let (qid, domain) = row?;
                if used.insert(qid.clone()) {
                    by_domain.entry(domain).or_default().push(qid);
                }
            }
        }

        if used.len() < cap {
            let recalls = topic_retrievabilities_in_tx(&tx, fsrs, now)?;
            let mut weak_topics: Vec<(String, String, f64, f64)> = {
                let mut stmt = tx.prepare_cached(
                    "SELECT id, domain, cs_weight FROM content.topics WHERE deprecated_2027 = 0 AND cs_weight > 0",
                )?;
                stmt.query_map([], |r| {
                    let tid: String = r.get(0)?;
                    let dom: String = r.get(1)?;
                    let w: f64 = r.get(2)?;
                    let rec = recalls.get(&tid).copied().unwrap_or(0.0);
                    Ok((tid, dom, rec, w))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
            };
            weak_topics.sort_by(|a, b| {
                a.2.total_cmp(&b.2)
                    .then_with(|| b.3.total_cmp(&a.3))
                    .then_with(|| a.0.cmp(&b.0))
            });
            let chosen: Vec<(String, String)> = weak_topics
                .into_iter()
                .take(12)
                .map(|(tid, dom, _, _)| (tid, dom))
                .collect();
            if !chosen.is_empty() {
                let placeholders = std::iter::repeat_n("?", chosen.len())
                    .collect::<Vec<_>>()
                    .join(",");
                let sql = format!(
                    "WITH ranked AS (
                        SELECT q.id, q.topic_id, t.domain,
                               ROW_NUMBER() OVER (
                                   PARTITION BY q.topic_id
                                   ORDER BY (f.item_id IS NOT NULL) ASC,
                                            COALESCE(f.last_review_ms, 0) ASC,
                                            q.year DESC,
                                            q.id ASC
                               ) AS trn
                        FROM content.questions q
                        JOIN content.topics t ON t.id = q.topic_id
                        LEFT JOIN fsrs_states f ON f.item_id = q.id
                        WHERE q.topic_id IN ({placeholders})
                          AND q.gradeable = 1
                          AND q.deprecated_2027 = 0
                     )
                     SELECT id, domain FROM ranked WHERE trn <= 3 ORDER BY trn ASC, id ASC"
                );
                let mut stmt = tx.prepare(&sql)?;
                let params_vec: Vec<&dyn rusqlite::ToSql> = chosen
                    .iter()
                    .map(|(tid, _)| tid as &dyn rusqlite::ToSql)
                    .collect();
                for row in stmt.query_map(params_vec.as_slice(), |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })? {
                    let (qid, domain) = row?;
                    if used.insert(qid.clone()) {
                        by_domain.entry(domain).or_default().push(qid);
                    }
                }
            }
        }

        // Round-robin across domains to prevent same-topic/domain massing.
        let mut queues: Vec<VecDeque<String>> =
            by_domain.into_values().map(VecDeque::from).collect();
        let mut out = Vec::with_capacity(cap);
        while out.len() < cap {
            let mut progressed = false;
            for q in &mut queues {
                if let Some(qid) = q.pop_front() {
                    out.push(qid);
                    progressed = true;
                    if out.len() >= cap {
                        break;
                    }
                }
            }
            if !progressed {
                break;
            }
        }
        Ok(out)
    })
}
