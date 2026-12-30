//! Deterministic daily planner (MEMS + cross-bucket matroid + domain interleaving).

use anyhow::Result;
use fsrs::{FSRS, MemoryState};
use gate_domain::{
    DetoxPrescription, MS_PER_DAY_MS, QuestionType, SPEED_RATIO_SLOW_THRESHOLD, classify_detox,
    days_to_exam_horizon,
};
use gate_storage::{query_detox_metrics, sql_i64_to_u32};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use crate::policy::SchedulerConfig;
use crate::topic_fsrs::{delta_r_at_exam, ensure_topic_fsrs_states, topic_delta_r_at_exam};

pub const SAME_DAY_REPEAT_CUTOFF_DAYS: f32 = 0.75;
pub const PREREQ_1HOP_MASTERY_THRESHOLD: f64 = 0.75;
pub const PREREQ_2HOP_MASTERY_THRESHOLD: f64 = 0.50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlanBucket {
    DecayRescue,
    PrereqRemediation,
    RoiFrontier,
    Detox,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedItem {
    pub item_id: String,
    pub item_scope: String,
    pub topic_id: String,
    pub bucket: PlanBucket,
    pub est_secs: u32,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyPlan {
    pub days_to_exam: i64,
    pub target_retention: f32,
    pub budget_mins: u32,
    pub total_est_mins: u32,
    pub items: Vec<PlannedItem>,
}

#[derive(Debug, Clone)]
pub struct TopicPlanInput {
    pub domain: String,
    pub cs_weight: f64,
    pub est_study_mins: f64,
    pub focus_boosted: bool,
    pub prereq_boost: f64,
    pub prereq_for: Option<String>,
    pub prereq_label: &'static str,
    pub r_now: f64,
    pub delta_r_exam: f64,
}

#[derive(Debug, Clone)]
pub struct ItemPlanInput {
    pub item_id: String,
    pub topic_id: String,
    pub domain: String,
    pub q_type: QuestionType,
    pub year: i64,
    pub est_secs: u32,
    pub is_seen: bool,
    pub item_elapsed_days: f32,
    pub r_item_now: f32,
    pub delta_r_item_exam: f32,
    pub active_fm: bool,
}

#[derive(Debug, Clone)]
pub struct DetoxPlanInput {
    pub prescription: DetoxPrescription,
    pub target_q_type: QuestionType,
    pub reason: String,
    pub culprit_topics: Vec<String>,
}

/// Pure, SQLite-free daily plan optimizer shared by production `build_daily_plan_with_config`
/// and the fast in-memory simulation surrogate.
///
/// Ranks every candidate by finite-horizon Marginal Expected Marks per Minute (MEMS),
/// reserves a light culprit-targeted Detox quota, enforces a global cross-bucket
/// topic-interleaving partition matroid (`cap=1 -> cap=2 -> uncapped`), and interleaves
/// consecutive items across subject domains.
#[must_use]
pub fn score_and_select_plan(
    cfg: &SchedulerConfig,
    budget_mins: u32,
    days_to_exam: i64,
    desired_r: f32,
    topics: &HashMap<String, TopicPlanInput>,
    candidates: &[ItemPlanInput],
    detox: &DetoxPlanInput,
) -> DailyPlan {
    let budget_secs = budget_mins.max(10).saturating_mul(60);
    let detox_cap = (f64::from(budget_secs) * cfg.detox_budget_ratio.clamp(0.0, 0.5)) as u32;
    let mut topic_used: HashMap<&str, usize> = HashMap::new();
    let mut seen_ids: HashSet<&str> = HashSet::new();
    let mut total_used = 0u32;
    let mut detox_used = 0u32;
    let mut detox_items: Vec<PlannedItem> = Vec::new();

    // Index active Detox candidates once.
    let mut culprit_rank: HashMap<&str, usize> = HashMap::new();
    for (idx, tid) in detox.culprit_topics.iter().enumerate() {
        culprit_rank.entry(tid.as_str()).or_insert(idx);
    }
    let is_cold_speed =
        detox.prescription == DetoxPrescription::SpeedLadder && detox.culprit_topics.is_empty();
    let mut detox_pool: Vec<(u8, usize, bool, f64, i64, &ItemPlanInput)> = candidates
        .iter()
        .filter(|c| c.q_type == detox.target_q_type)
        .filter_map(|c| {
            let t = topics.get(&c.topic_id)?;
            let tier = if culprit_rank.contains_key(c.topic_id.as_str()) {
                0u8
            } else if t.prereq_boost == 0.0 && !c.active_fm {
                1u8
            } else {
                2u8
            };
            let crank = culprit_rank
                .get(c.topic_id.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            // Acute prescriptions prefer unseen culprit items; cold-start SpeedLadder
            // drills familiar seen items (or lowest-weight fallback) so top-ROI topics
            // remain at the front of RoiFrontier.
            let seen_key = if is_cold_speed { !c.is_seen } else { c.is_seen };
            let weight_key = if is_cold_speed {
                t.cs_weight
            } else {
                -t.cs_weight
            };
            Some((tier, crank, seen_key, weight_key, -c.year, c))
        })
        .collect();
    detox_pool.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.total_cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| a.5.item_id.cmp(&b.5.item_id))
    });

    // Step A: Reserve light Detox quota obeying cap=1 per topic/day (fallback uncapped only
    // when fewer distinct target_q_type topics exist than detox_cap allows).
    for &allow_repeat_topic in &[false, true] {
        if detox_used >= detox_cap {
            break;
        }
        for &(_, _, _, _, _, c) in &detox_pool {
            if detox_used + c.est_secs > detox_cap && detox_used > 0 {
                continue;
            }
            if total_used + c.est_secs > budget_secs && total_used > 0 {
                continue;
            }
            let tcount = topic_used.get(c.topic_id.as_str()).copied().unwrap_or(0);
            if !allow_repeat_topic && tcount >= 1 {
                continue;
            }
            if seen_ids.insert(c.item_id.as_str()) {
                *topic_used.entry(c.topic_id.as_str()).or_default() += 1;
                detox_used += c.est_secs;
                total_used += c.est_secs;
                detox_items.push(PlannedItem {
                    item_id: c.item_id.clone(),
                    item_scope: "QUESTION".into(),
                    topic_id: c.topic_id.clone(),
                    bucket: PlanBucket::Detox,
                    est_secs: c.est_secs,
                    rationale: detox.reason.clone(),
                });
            }
        }
    }

    // Step B: Score all remaining candidates by Marginal Expected Marks per Minute (MEMS).
    let mut scored: Vec<(f64, bool, i64, &ItemPlanInput, PlanBucket, String)> =
        Vec::with_capacity(candidates.len());
    for c in candidates {
        if seen_ids.contains(c.item_id.as_str()) {
            continue;
        }
        let Some(t) = topics.get(&c.topic_id) else {
            continue;
        };
        let breadth_hrs = (t.est_study_mins.max(15.0)) / 60.0;
        let focus_mult = if t.focus_boosted { 1.15 } else { 1.0 };
        let unit_w = (t.cs_weight / breadth_hrs) * focus_mult * (1.0 + t.prereq_boost);
        let raw_roi = (t.cs_weight * (1.0 - t.r_now)) / breadth_hrs;
        let gain = if c.active_fm {
            t.delta_r_exam.max(f64::from(c.delta_r_item_exam)).max(0.25) * unit_w * cfg.fm_boost
        } else if !c.is_seen {
            t.delta_r_exam * unit_w
        } else {
            (cfg.repeat_transfer_factor * t.delta_r_exam + 0.35 * f64::from(c.delta_r_item_exam))
                * unit_w
        };
        // `est_secs` in GATE packs is strictly a depth proxy (90s for 1m, 165s for 2m),
        // so topic-level gain is already normalized per study hour via `breadth_hrs`.
        // Keeping `density = gain` prevents starving 2-mark problems in favor of short 1-mark repeats.
        let density = gain;

        let (bucket, rationale) = if c.active_fm {
            (
                PlanBucket::DecayRescue,
                "False-mastery misconception rescue".to_string(),
            )
        } else if let Some(ref downstream) = t.prereq_for {
            (
                PlanBucket::PrereqRemediation,
                format!("{} before retrying {downstream}", t.prereq_label),
            )
        } else if c.is_seen && c.r_item_now < desired_r {
            (
                PlanBucket::DecayRescue,
                format!(
                    "Predicted recall {:.0}% < target {:.0}%",
                    c.r_item_now * 100.0,
                    desired_r * 100.0
                ),
            )
        } else if t.focus_boosted {
            (
                PlanBucket::RoiFrontier,
                format!(
                    "Focus boost · ROI ({raw_roi:.2} marks/hr, recall {:.0}%)",
                    t.r_now * 100.0
                ),
            )
        } else {
            (
                PlanBucket::RoiFrontier,
                format!(
                    "High ROI ({raw_roi:.2} marks/hr, recall {:.0}%)",
                    t.r_now * 100.0
                ),
            )
        };
        scored.push((density, !c.is_seen, c.year, c, bucket, rationale));
    }
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.item_id.cmp(&b.3.item_id))
    });

    // Global cross-bucket partition matroid:
    // Round 1: max 1 Q/topic/day (skip fresh non-FM repeats < 0.75d).
    // Round 2: max 2 Q/topic/day (skip fresh non-FM repeats < 0.75d).
    // Round 3: uncapped fallback (only if budget still has spare time).
    let mut main_items: Vec<(String, PlannedItem)> = Vec::new();
    for &(topic_cap, skip_same_day_repeat) in &[(1usize, true), (2usize, true), (usize::MAX, false)]
    {
        if total_used >= budget_secs {
            break;
        }
        for &(_, _, _, c, bucket, ref rationale) in &scored {
            if total_used + c.est_secs > budget_secs && total_used > 0 {
                continue;
            }
            if seen_ids.contains(c.item_id.as_str()) {
                continue;
            }
            if skip_same_day_repeat
                && c.is_seen
                && !c.active_fm
                && c.item_elapsed_days < SAME_DAY_REPEAT_CUTOFF_DAYS
            {
                continue;
            }
            let tcount = topic_used.get(c.topic_id.as_str()).copied().unwrap_or(0);
            if tcount >= topic_cap {
                continue;
            }
            seen_ids.insert(c.item_id.as_str());
            *topic_used.entry(c.topic_id.as_str()).or_default() += 1;
            total_used += c.est_secs;
            main_items.push((
                c.domain.clone(),
                PlannedItem {
                    item_id: c.item_id.clone(),
                    item_scope: "QUESTION".into(),
                    topic_id: c.topic_id.clone(),
                    bucket,
                    est_secs: c.est_secs,
                    rationale: rationale.clone(),
                },
            ));
        }
    }

    // Step C: Domain-interleaved presentation order (discriminative contrast).
    let mut items: Vec<PlannedItem> = Vec::with_capacity(main_items.len() + detox_items.len());
    let mut placed = vec![false; main_items.len()];
    let mut last_domain: Option<String> = None;
    for _ in 0..main_items.len() {
        let next_idx = main_items
            .iter()
            .enumerate()
            .find(|(i, (dom, _))| !placed[*i] && last_domain.as_deref() != Some(dom.as_str()))
            .or_else(|| main_items.iter().enumerate().find(|(i, _)| !placed[*i]))
            .map(|(i, _)| i);
        if let Some(i) = next_idx {
            placed[i] = true;
            last_domain = Some(main_items[i].0.clone());
            items.push(main_items[i].1.clone());
        }
    }
    items.extend(detox_items);

    let total_est_secs: u32 = items.iter().map(|i| i.est_secs).sum();
    DailyPlan {
        days_to_exam,
        target_retention: desired_r,
        budget_mins,
        total_est_mins: total_est_secs.div_ceil(60),
        items,
    }
}

/// Deterministic, finite-horizon MEMS + cross-bucket matroid daily queue. No `ORDER BY RANDOM()`.
pub fn build_daily_plan(
    conn: &mut Connection,
    fsrs: &FSRS,
    budget_mins: u32,
    now_ms: i64,
    exam_ms: Option<i64>,
) -> Result<DailyPlan> {
    build_daily_plan_with_config(
        conn,
        fsrs,
        budget_mins,
        now_ms,
        exam_ms,
        &SchedulerConfig::DEFAULT,
    )
}

/// Like [`build_daily_plan`] with an explicit [`SchedulerConfig`] (used by Successive Halving).
pub fn build_daily_plan_with_config(
    conn: &mut Connection,
    fsrs: &FSRS,
    budget_mins: u32,
    now_ms: i64,
    exam_ms: Option<i64>,
    cfg: &SchedulerConfig,
) -> Result<DailyPlan> {
    let days_to_exam = days_to_exam_horizon(exam_ms, now_ms);
    let desired_r = cfg.retention_policy.target(days_to_exam);
    let since_7d = now_ms.saturating_sub(7 * MS_PER_DAY_MS);

    // 1. Sync topic-level FSRS-7 memory projection incrementally (O(new attempts)).
    let topic_states = ensure_topic_fsrs_states(conn, fsrs)?;

    // 2. Load focus domains, 7d CONCEPT_GAP topics, and active topic metadata + prereq DAG.
    let focus_raw: Option<String> = conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key = 'focus_subjects'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let focus_domains: HashSet<String> = match focus_raw {
        Some(raw) => serde_json::from_str::<Vec<String>>(&raw)
            .map_err(|e| anyhow::anyhow!("invalid focus_subjects pref JSON: {e}"))?
            .into_iter()
            .collect(),
        None => HashSet::new(),
    };

    let mut topic_inputs: HashMap<String, TopicPlanInput> = HashMap::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT id, domain, cs_weight, est_study_mins
             FROM content.topics
             WHERE deprecated_2027 = 0 AND cs_weight > 0",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })? {
            let (id, domain, cs_weight, est_study_mins) = row?;
            let (r_now, delta_r_exam) =
                topic_delta_r_at_exam(fsrs, topic_states.get(&id).copied(), now_ms, days_to_exam)?;
            let focus_boosted = focus_domains.contains(&domain);
            topic_inputs.insert(
                id,
                TopicPlanInput {
                    domain,
                    cs_weight,
                    est_study_mins,
                    focus_boosted,
                    prereq_boost: 0.0,
                    prereq_for: None,
                    prereq_label: "Foundation drill",
                    r_now,
                    delta_r_exam,
                },
            );
        }
    }

    // 2-hop weak prerequisite propagation from recent CONCEPT_GAP attempts.
    let gap_topics: Vec<String> = {
        let mut gap_stmt = conn.prepare_cached(
            "SELECT DISTINCT topic_id FROM attempts
             WHERE error_tag = 'CONCEPT_GAP' AND attempted_at_ms >= ?1
             ORDER BY topic_id ASC",
        )?;
        gap_stmt
            .query_map(params![since_7d], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    if !gap_topics.is_empty() {
        let mut prereq_stmt = conn.prepare_cached(
            "SELECT p.prereq_id FROM content.topic_prereqs p
             JOIN content.topics t ON t.id = p.prereq_id
             JOIN content.topics g ON g.id = p.topic_id
             WHERE p.topic_id = ?1 AND t.deprecated_2027 = 0 AND g.deprecated_2027 = 0
             ORDER BY p.prereq_id ASC",
        )?;
        for failed_topic in gap_topics {
            let direct: Vec<String> = prereq_stmt
                .query_map(params![failed_topic], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for p1 in direct {
                let p1_mastery = topic_inputs.get(&p1).map_or(0.0, |t| t.r_now);
                if p1_mastery >= PREREQ_1HOP_MASTERY_THRESHOLD {
                    continue;
                }
                let second_hop: Vec<String> = prereq_stmt
                    .query_map(params![p1], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for p2 in second_hop {
                    if p2 != failed_topic
                        && topic_inputs
                            .get(&p2)
                            .is_some_and(|t| t.r_now < PREREQ_2HOP_MASTERY_THRESHOLD)
                        && let Some(ti) = topic_inputs.get_mut(&p2)
                        && cfg.prereq_2hop_boost > ti.prereq_boost
                    {
                        ti.prereq_boost = cfg.prereq_2hop_boost;
                        ti.prereq_for = Some(failed_topic.clone());
                        ti.prereq_label = "Deep foundation drill";
                    }
                }
                if let Some(ti) = topic_inputs.get_mut(&p1)
                    && cfg.prereq_1hop_boost > ti.prereq_boost
                {
                    ti.prereq_boost = cfg.prereq_1hop_boost;
                    ti.prereq_for = Some(failed_topic.clone());
                    ti.prereq_label = "Foundation drill";
                }
            }
        }
    }

    // 3. Unrecovered false-mastery set (keeps sticky false_mastery_flag audit trail intact).
    let unrecovered_fm: HashSet<String> = {
        let mut stmt = conn.prepare_cached(
            "WITH recent AS (
                SELECT a.item_id, a.is_correct, a.confidence,
                       ROW_NUMBER() OVER (
                         PARTITION BY a.item_id
                         ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
                       ) AS rn
                FROM attempts a
                JOIN fsrs_states f ON f.item_id = a.item_id
                WHERE f.false_mastery_flag = 1 AND a.is_skipped = 0
             )
             SELECT f.item_id
             FROM fsrs_states f
             LEFT JOIN (
                SELECT item_id,
                       COUNT(*) AS n,
                       SUM(CASE WHEN is_correct = 1 AND confidence = 'SURE' THEN 1 ELSE 0 END) AS ok_sure
                FROM recent
                WHERE rn <= 2
                GROUP BY item_id
             ) r ON r.item_id = f.item_id
             WHERE f.false_mastery_flag = 1
               AND NOT (COALESCE(r.n, 0) = 2 AND COALESCE(r.ok_sure, 0) = 2)",
        )?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?
    };

    // 4. Active Detox prescription & culprit topics.
    let detox_metrics = query_detox_metrics(conn, since_7d)?;
    let prescription = classify_detox(&detox_metrics);
    let target_q_type = prescription.target_q_type();
    let detox_reason = match prescription {
        DetoxPrescription::SkipDiscipline => "Skip-discipline / accuracy detox".to_string(),
        DetoxPrescription::MsqDeconstructor => {
            "MSQ decomposition detox (low recent MSQ accuracy)".to_string()
        }
        DetoxPrescription::CalcSprint => {
            "NAT precision detox (recent calculation slips)".to_string()
        }
        DetoxPrescription::SpeedLadder => "Speed-ladder / accuracy detox".to_string(),
    };
    let culprit_sql = match prescription {
        DetoxPrescription::SkipDiscipline => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND score_delta < 0
             GROUP BY topic_id
             ORDER BY ABS(SUM(score_delta)) DESC, topic_id ASC"
        }
        DetoxPrescription::MsqDeconstructor => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND q_type = 'MSQ' AND is_correct = 0
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
        DetoxPrescription::CalcSprint => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND error_tag = 'SILLY_CALC'
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
        DetoxPrescription::SpeedLadder => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND expected_ms > 0
               AND (CAST(elapsed_ms AS REAL) / expected_ms) > ?2
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
    };
    let culprit_topics: Vec<String> = if prescription == DetoxPrescription::SpeedLadder {
        conn.prepare_cached(culprit_sql)?
            .query_map(params![since_7d, SPEED_RATIO_SLOW_THRESHOLD], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        conn.prepare_cached(culprit_sql)?
            .query_map(params![since_7d], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };

    // 5. Load candidate gradeable active questions (single scan).
    let mut candidates: Vec<ItemPlanInput> = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT q.id, q.topic_id, t.domain, q.q_type, q.year, q.expected_secs,
                    f.stability, f.stability_fast, f.difficulty, f.last_review_ms
             FROM content.questions q
             JOIN content.topics t ON t.id = q.topic_id
             LEFT JOIN fsrs_states f ON f.item_id = q.id
             WHERE q.gradeable = 1 AND q.deprecated_2027 = 0 AND t.deprecated_2027 = 0 AND t.cs_weight > 0",
        )?;
        for row in stmt.query_map([], |r| {
            let item_id: String = r.get(0)?;
            let topic_id: String = r.get(1)?;
            let domain: String = r.get(2)?;
            let qt_str: String = r.get(3)?;
            let year: i64 = r.get::<_, Option<i64>>(4)?.unwrap_or(0);
            let est_secs = sql_i64_to_u32(5, r.get::<_, i64>(5)?)?;
            let state_opt: Option<(f64, f64, f64, i64)> = match r.get::<_, Option<f64>>(6)? {
                Some(s) => Some((s, r.get(7)?, r.get(8)?, r.get(9)?)),
                None => None,
            };
            Ok((item_id, topic_id, domain, qt_str, year, est_secs, state_opt))
        })? {
            let (item_id, topic_id, domain, qt_str, year, est_secs, state_opt) = row?;
            let q_type = QuestionType::from_str(&qt_str)?;
            let active_fm = unrecovered_fm.contains(&item_id);
            let (is_seen, item_elapsed_days, r_item_now, delta_r_item_exam) = match state_opt {
                Some((s, sf, d, last_ms)) => {
                    let elapsed =
                        ((now_ms.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32)).max(0.0);
                    let ms = MemoryState {
                        stability: s as f32,
                        stability_fast: sf as f32,
                        difficulty: d as f32,
                    };
                    let (r_now, delta) = if active_fm || elapsed >= SAME_DAY_REPEAT_CUTOFF_DAYS {
                        delta_r_at_exam(fsrs, ms, elapsed, days_to_exam, desired_r)?
                    } else {
                        (
                            fsrs.current_retrievability(ms, elapsed).clamp(0.0, 1.0),
                            0.0,
                        )
                    };
                    (true, elapsed, r_now, delta)
                }
                None => (false, 0.0, 0.0, 0.0),
            };
            candidates.push(ItemPlanInput {
                item_id,
                topic_id,
                domain,
                q_type,
                year,
                est_secs,
                is_seen,
                item_elapsed_days,
                r_item_now,
                delta_r_item_exam,
                active_fm,
            });
        }
    }

    let detox_input = DetoxPlanInput {
        prescription,
        target_q_type,
        reason: detox_reason,
        culprit_topics,
    };
    Ok(score_and_select_plan(
        cfg,
        budget_mins,
        days_to_exam,
        desired_r,
        &topic_inputs,
        &candidates,
        &detox_input,
    ))
}
