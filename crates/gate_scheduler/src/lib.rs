//! FSRS-7 auto-rating, exam-countdown scheduling, and deterministic daily planner.
//!
//! All grading and planning is pure Rust against local SQLite; no network or LLM.

use anyhow::{Context, Result, bail};
use fsrs::{FSRS, MemoryState};
use gate_domain::{
    AnswerSpec, ConfidenceLevel, DETOX_METRICS_SQL, DetoxPrescription, MS_PER_DAY_MS, QuestionType,
    ROI_SCORE_SQL, SyncEventPayload, classify_detox,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// ---------- Public API types ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UserResponse {
    Skipped,
    Mcq { idx: u8 },
    Msq { mask: u8 },
    Nat { value: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttemptVerdict {
    pub attempt_id: String,
    pub is_correct: bool,
    pub is_skipped: bool,
    pub score_delta: f64,
    pub fsrs_rating: u8,
    pub false_mastery: bool,
    pub next_interval_days: f32,
    pub next_due_ms: i64,
    pub correct_answer_display: String,
}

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

// ---------- Grading ----------

/// Grade a response against an AnswerSpec. `neg_marks` is stored negative (e.g. -1/3).
pub fn grade_response(
    answer: &AnswerSpec,
    response: &UserResponse,
    marks: u8,
    neg_marks: f64,
) -> (bool, bool, f64) {
    if matches!(response, UserResponse::Skipped) {
        return (false, true, 0.0);
    }
    let correct = match (answer, response) {
        (AnswerSpec::Mcq { alternatives }, UserResponse::Mcq { idx }) => alternatives.contains(idx),
        (AnswerSpec::Msq { alternatives }, UserResponse::Msq { mask }) => {
            alternatives.contains(mask)
        }
        (AnswerSpec::Nat { ranges }, UserResponse::Nat { value }) => {
            value.is_finite() && ranges.iter().any(|(lo, hi)| value >= lo && value <= hi)
        }
        _ => false,
    };
    let safe_neg = if neg_marks.is_finite() {
        neg_marks.min(0.0)
    } else {
        0.0
    };
    let delta = if correct { f64::from(marks) } else { safe_neg };
    (correct, false, delta)
}

/// Objective FSRS rating derived from correctness, confidence and time ratio.
/// Returns `(rating 1..=4, false_mastery)`.
#[must_use]
pub fn auto_fsrs_rating(
    is_correct: bool,
    confidence: ConfidenceLevel,
    elapsed_ms: u64,
    expected_ms: u64,
) -> (u8, bool) {
    let ratio = elapsed_ms as f64 / expected_ms.max(1) as f64;
    match (is_correct, confidence) {
        (false, ConfidenceLevel::Sure) => (1, true), // high-risk false mastery
        (false, _) => (1, false),
        (true, ConfidenceLevel::Guess) => (1, false), // never reward lucky guesses
        (true, ConfidenceLevel::Fifty) => (2, false),
        (true, ConfidenceLevel::Sure) if ratio > 1.4 => (2, false),
        (true, ConfidenceLevel::Sure) if ratio < 0.7 => (4, false),
        (true, ConfidenceLevel::Sure) => (3, false),
    }
}

/// Exam-countdown retention ratchet.
#[must_use]
pub fn target_retention(days_to_exam: i64) -> f32 {
    match days_to_exam {
        d if d > 60 => 0.88,
        22..=60 => 0.90,
        7..=21 => 0.94,
        _ => 0.96,
    }
}

// ---------- Scheduling ----------

/// Input bundle for [`evaluate_and_schedule`].
#[derive(Debug, Clone)]
pub struct AttemptRequest<'a> {
    pub session_id: Option<String>,
    pub item_id: &'a str,
    pub response: &'a UserResponse,
    pub confidence: ConfidenceLevel,
    pub elapsed_ms: u64,
    pub now_ms: i64,
    pub exam_ms: i64,
}

fn sql_i64_to_u32(col: usize, v: i64) -> rusqlite::Result<u32> {
    u32::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

fn sql_i64_to_u64(col: usize, v: i64) -> rusqlite::Result<u64> {
    u64::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

pub fn evaluate_and_schedule(
    conn: &Connection,
    fsrs: &FSRS,
    req: &AttemptRequest<'_>,
) -> Result<(AttemptVerdict, SyncEventPayload)> {
    let AttemptRequest {
        session_id,
        item_id,
        response,
        confidence,
        elapsed_ms,
        now_ms,
        exam_ms,
    } = req;
    let session_id = session_id.clone();
    let item_id = *item_id;
    let confidence = *confidence;
    let elapsed_ms = *elapsed_ms;
    let now_ms = *now_ms;
    let exam_ms = *exam_ms;
    let (
        topic_id,
        q_type_str,
        marks_opt,
        neg_marks,
        expected_secs,
        answer_json_opt,
        gradeable,
        deprecated_2027,
    ): (
        String,
        String,
        Option<i64>,
        f64,
        u64,
        Option<String>,
        i64,
        i64,
    ) = conn.query_row(
        "SELECT topic_id, q_type, marks, neg_marks, expected_secs, answer_json, gradeable, deprecated_2027
         FROM content.questions WHERE id = ?1",
        params![item_id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                sql_i64_to_u64(4, r.get::<_, i64>(4)?)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        },
    )?;
    if gradeable == 0 || deprecated_2027 != 0 {
        bail!("question {item_id} is not gradeable or is deprecated_2027");
    }
    let marks = match marks_opt {
        Some(m @ (1 | 2)) => u8::try_from(m).context("marks out of u8 range")?,
        other => bail!("question {item_id} has invalid gradeable marks: {other:?}"),
    };
    let answer_json =
        answer_json_opt.with_context(|| format!("question {item_id} missing answer_json"))?;
    let q_type = match q_type_str.as_str() {
        "MCQ" => QuestionType::Mcq,
        "MSQ" => QuestionType::Msq,
        "NAT" => QuestionType::Nat,
        other => bail!("unexpected gradeable q_type {other} for {item_id}"),
    };
    let response_matches = matches!(
        (q_type, response),
        (_, UserResponse::Skipped)
            | (QuestionType::Mcq, UserResponse::Mcq { .. })
            | (QuestionType::Msq, UserResponse::Msq { .. })
            | (QuestionType::Nat, UserResponse::Nat { .. })
    );
    if !response_matches {
        bail!("response variant mismatch for {item_id} (expected {q_type:?} or Skipped)");
    }
    let answer: AnswerSpec = serde_json::from_str(&answer_json)
        .with_context(|| format!("parsing answer_json for {item_id}"))?;
    let expected_ms = expected_secs.saturating_mul(1000);
    let (is_correct, is_skipped, score_delta) = grade_response(&answer, response, marks, neg_marks);
    let (fsrs_rating, false_mastery) = if is_skipped {
        (1, false)
    } else {
        auto_fsrs_rating(is_correct, confidence, elapsed_ms, expected_ms)
    };

    let prev: Option<(f64, f64, f64, i64)> = conn
        .query_row(
            "SELECT stability, stability_fast, difficulty, last_review_ms
             FROM fsrs_states WHERE item_id = ?1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (prev_state, elapsed_days_f32) = match prev {
        Some((s, sf, d, last_ms)) => (
            Some(MemoryState {
                stability: s as f32,
                stability_fast: sf as f32,
                difficulty: d as f32,
            }),
            (now_ms.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32),
        ),
        None => (None, 0.0),
    };

    let days_to_exam =
        (exam_ms.saturating_sub(now_ms) as f64 / MS_PER_DAY_MS as f64).floor() as i64;
    let desired_r = target_retention(days_to_exam);
    let next = fsrs.next_states_with_elapsed_days(prev_state, desired_r, elapsed_days_f32)?;
    let chosen = match fsrs_rating {
        1 => next.again,
        2 => next.hard,
        3 => next.good,
        _ => next.easy,
    };

    if !chosen.interval.is_finite()
        || !chosen.memory.stability.is_finite()
        || chosen.memory.stability <= 0.0
        || !chosen.memory.stability_fast.is_finite()
        || chosen.memory.stability_fast <= 0.0
        || !chosen.memory.difficulty.is_finite()
    {
        bail!("FSRS produced invalid state for {item_id}: {chosen:?}");
    }

    // Exam-day clamping: inside 30 days, force Again/Hard to resurface before exam morning.
    let mut interval_days = chosen.interval.max(0.5);
    if days_to_exam <= 30 && fsrs_rating <= 2 {
        let cap = ((days_to_exam as f32) * 0.4).floor().max(1.0);
        interval_days = interval_days.min(cap);
    }
    let next_due_ms = now_ms + (f64::from(interval_days) * MS_PER_DAY_MS as f64).round() as i64;
    let attempt_id = ulid::Ulid::generate().to_string();

    let payload = SyncEventPayload::Attempt {
        attempt_id: attempt_id.clone(),
        session_id,
        item_id: item_id.to_string(),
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
        prev_state: prev_state.map(|s| gate_domain::MemoryStateSnapshot {
            stability: s.stability,
            stability_fast: s.stability_fast,
            difficulty: s.difficulty,
        }),
        elapsed_days_f32,
        new_stability: chosen.memory.stability,
        new_stability_fast: chosen.memory.stability_fast,
        new_difficulty: chosen.memory.difficulty,
        next_due_ms,
    };
    let verdict = AttemptVerdict {
        attempt_id,
        is_correct,
        is_skipped,
        score_delta,
        fsrs_rating,
        false_mastery,
        next_interval_days: interval_days,
        next_due_ms,
        correct_answer_display: answer.format_display(),
    };
    Ok((verdict, payload))
}

// ---------- Daily planner ----------

struct PlanCounters {
    b1: u32,
    b2: u32,
    b3: u32,
    b4: u32,
}

/// Deterministic, time-boxed 3-bucket + detox daily queue. No `ORDER BY RANDOM()`.
pub fn build_daily_plan(
    conn: &Connection,
    fsrs: &FSRS,
    budget_mins: u32,
    now_ms: i64,
    exam_ms: i64,
) -> Result<DailyPlan> {
    let budget_secs = budget_mins.max(10) * 60;
    let days_to_exam =
        (exam_ms.saturating_sub(now_ms) as f64 / MS_PER_DAY_MS as f64).floor() as i64;
    let desired_r = target_retention(days_to_exam);
    let mut items: Vec<PlannedItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut used = PlanCounters {
        b1: 0,
        b2: 0,
        b3: 0,
        b4: 0,
    };
    let mut total_used = 0u32;

    // Bucket 1 (35%): Overdue decay rescue + sticky false-mastery.
    // Omit ORDER BY f.item_id and CROSS JOIN from fsrs_states so SQLite drives via idx_fsrs_due;
    // candidates.sort_by below enforces total deterministic ordering.
    let b1_cap = (f64::from(budget_secs) * 0.35) as u32;
    {
        let mut stmt = conn.prepare_cached(
            "SELECT f.item_id, q.topic_id, q.expected_secs, t.cs_weight,
                    f.stability, f.stability_fast, f.difficulty, f.last_review_ms, f.false_mastery_flag
             FROM fsrs_states f
             CROSS JOIN content.questions q ON q.id = f.item_id
             CROSS JOIN content.topics t ON t.id = q.topic_id
             WHERE q.gradeable = 1 AND q.deprecated_2027 = 0 AND f.due_at_ms <= ?1",
        )?;
        let rows = stmt.query_map(params![now_ms + MS_PER_DAY_MS / 2], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                sql_i64_to_u32(2, r.get::<_, i64>(2)?)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)? as f32,
                r.get::<_, f64>(5)? as f32,
                r.get::<_, f64>(6)? as f32,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)? != 0,
            ))
        })?;
        let mut candidates: Vec<(f32, PlannedItem)> = Vec::new();
        for row in rows {
            let (id, topic_id, est, weight, s, sf, d, last_ms, fm) = row?;
            let elapsed = (now_ms.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32);
            let retr = fsrs.current_retrievability(
                MemoryState {
                    stability: s,
                    stability_fast: sf,
                    difficulty: d,
                },
                elapsed,
            );
            if retr < desired_r || fm {
                let urgency =
                    (desired_r - retr).max(0.05) * weight as f32 * if fm { 2.0 } else { 1.0 };
                candidates.push((
                    urgency,
                    PlannedItem {
                        item_id: id,
                        item_scope: "QUESTION".into(),
                        topic_id,
                        bucket: PlanBucket::DecayRescue,
                        est_secs: est,
                        rationale: if fm {
                            "False-mastery misconception rescue".into()
                        } else {
                            format!(
                                "Predicted recall {:.0}% < target {:.0}%",
                                retr * 100.0,
                                desired_r * 100.0
                            )
                        },
                    },
                ));
            }
        }
        candidates.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.item_id.cmp(&b.1.item_id))
        });
        for (_, item) in candidates {
            if used.b1 + item.est_secs > b1_cap && used.b1 > 0 {
                break;
            }
            if total_used + item.est_secs > budget_secs && total_used > 0 {
                continue;
            }
            if seen.insert(item.item_id.clone()) {
                used.b1 += item.est_secs;
                total_used += item.est_secs;
                items.push(item);
            }
        }
    }

    // Bucket 2 (20%): 1-hop prerequisite remediation for recent CONCEPT_GAPs.
    // Direct SQL lookup skips graph allocation entirely when gap_topics is empty.
    let b2_cap = (f64::from(budget_secs) * 0.20) as u32;
    let since_7d = now_ms - 7 * MS_PER_DAY_MS;
    {
        let mut gap_stmt = conn.prepare_cached(
            "SELECT DISTINCT topic_id FROM attempts
             WHERE error_tag = 'CONCEPT_GAP' AND attempted_at_ms >= ?1
             ORDER BY topic_id ASC",
        )?;
        let gap_topics: Vec<String> = gap_stmt
            .query_map(params![since_7d], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !gap_topics.is_empty() && used.b2 < b2_cap {
            let mut prereq_stmt = conn.prepare_cached(
                "SELECT p.prereq_id FROM content.topic_prereqs p
                 JOIN content.topics t ON t.id = p.prereq_id
                 JOIN content.topics g ON g.id = p.topic_id
                 WHERE p.topic_id = ?1 AND t.deprecated_2027 = 0 AND g.deprecated_2027 = 0
                 ORDER BY p.prereq_id ASC",
            )?;
            let mut mastery_map: HashMap<String, f64> = HashMap::new();
            let mut m_stmt = conn.prepare_cached(
                "SELECT topic_id, COALESCE(AVG(CASE WHEN fsrs_rating = 1 THEN 0.0 ELSE is_correct END), 0.0)
                 FROM attempts
                 WHERE is_skipped = 0
                 GROUP BY topic_id",
            )?;
            for row in
                m_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?
            {
                let (tid, acc) = row?;
                mastery_map.insert(tid, acc);
            }
            let mut q_stmt = conn.prepare_cached(
                "SELECT q.id, q.expected_secs FROM content.questions q
                 LEFT JOIN fsrs_states f ON f.item_id = q.id
                 WHERE q.topic_id = ?1 AND q.gradeable = 1 AND q.deprecated_2027 = 0
                 ORDER BY (f.item_id IS NOT NULL) ASC, q.year DESC, q.id ASC LIMIT 2",
            )?;
            for failed_topic in gap_topics {
                if used.b2 >= b2_cap {
                    break;
                }
                let prereqs: Vec<String> = prereq_stmt
                    .query_map(params![failed_topic], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for prereq_id in prereqs {
                    if used.b2 >= b2_cap {
                        break;
                    }
                    let mastery = mastery_map.get(&prereq_id).copied().unwrap_or(0.0);
                    if mastery >= 0.75 {
                        continue;
                    }
                    for row in q_stmt.query_map(params![prereq_id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                        ))
                    })? {
                        let row = row?;
                        if used.b2 + row.1 > b2_cap && used.b2 > 0 {
                            break;
                        }
                        if total_used + row.1 > budget_secs && total_used > 0 {
                            continue;
                        }
                        if seen.insert(row.0.clone()) {
                            used.b2 += row.1;
                            total_used += row.1;
                            items.push(PlannedItem {
                                item_id: row.0,
                                item_scope: "QUESTION".into(),
                                topic_id: prereq_id.clone(),
                                bucket: PlanBucket::PrereqRemediation,
                                est_secs: row.1,
                                rationale: format!(
                                    "Foundation drill before retrying {failed_topic}"
                                ),
                            });
                        }
                    }
                }
            }
        }
    }

    // Bucket 4 (15%): deterministic detox tail aligned with gate_analytics::recommend_detox.
    let b4_cap = (f64::from(budget_secs) * 0.15) as u32;
    let (total_bleed, msq_n, msq_acc, wrong_n, calc_errs): (f64, i64, f64, i64, i64) = conn
        .query_row(DETOX_METRICS_SQL, params![since_7d], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
    let detox = classify_detox(total_bleed, msq_n, msq_acc, wrong_n, calc_errs);
    let detox_qtype = detox.target_q_type();
    let detox_reason = match detox {
        DetoxPrescription::SkipDiscipline => "Skip-discipline / accuracy detox".to_string(),
        DetoxPrescription::MsqDeconstructor => {
            "MSQ decomposition detox (low recent MSQ accuracy)".to_string()
        }
        DetoxPrescription::CalcSprint => {
            "NAT precision detox (recent calculation slips)".to_string()
        }
        DetoxPrescription::SpeedLadder => "Speed-ladder / accuracy detox".to_string(),
    };
    let mut b4_items = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT q.id, q.topic_id, q.expected_secs FROM content.questions q
             LEFT JOIN fsrs_states f ON f.item_id = q.id
             WHERE q.gradeable = 1 AND q.deprecated_2027 = 0 AND q.q_type = ?1
             ORDER BY (f.item_id IS NOT NULL) ASC, q.year DESC, q.id ASC LIMIT 8",
        )?;
        for row in stmt.query_map(params![detox_qtype], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                sql_i64_to_u32(2, r.get::<_, i64>(2)?)?,
            ))
        })? {
            let row = row?;
            if used.b4 + row.2 > b4_cap && used.b4 > 0 {
                break;
            }
            if total_used + row.2 > budget_secs && total_used > 0 {
                continue;
            }
            if seen.insert(row.0.clone()) {
                used.b4 += row.2;
                total_used += row.2;
                b4_items.push(PlannedItem {
                    item_id: row.0,
                    item_scope: "QUESTION".into(),
                    topic_id: row.1,
                    bucket: PlanBucket::Detox,
                    est_secs: row.2,
                    rationale: detox_reason.clone(),
                });
            }
        }
    }

    // Bucket 3 (remainder): ROI frontier, deterministic ordering.
    let since_30d = now_ms - 30 * MS_PER_DAY_MS;
    let b3_cap = budget_secs.saturating_sub(total_used);
    {
        let mut q_stmt = conn.prepare_cached(
            "SELECT q.id, q.expected_secs FROM content.questions q
             LEFT JOIN fsrs_states f ON f.item_id = q.id
             WHERE q.topic_id = ?1 AND q.gradeable = 1 AND q.deprecated_2027 = 0
             ORDER BY (f.item_id IS NOT NULL) ASC, q.year DESC, q.id ASC LIMIT 3",
        )?;
        let focus_domains: HashSet<String> = conn
            .query_row(
                "SELECT val_json FROM user_prefs WHERE key = 'focus_subjects'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|list| list.into_iter().collect())
            .unwrap_or_default();
        let roi_sql = format!(
            "WITH topic_mastery AS (
                SELECT topic_id,
                       AVG(CASE WHEN fsrs_rating = 1 THEN 0.0 ELSE is_correct END) AS recent_acc
                FROM attempts
                WHERE attempted_at_ms >= ?1 AND is_skipped = 0
                GROUP BY topic_id
             )
             SELECT t.id, t.domain, t.cs_weight, t.est_study_mins, COALESCE(m.recent_acc, 0.0) AS mastery
             FROM content.topics t
             LEFT JOIN topic_mastery m ON m.topic_id = t.id
             WHERE t.deprecated_2027 = 0 AND t.cs_weight > 0
             ORDER BY {ROI_SCORE_SQL} DESC, t.id ASC"
        );
        let mut roi_stmt = conn.prepare_cached(&roi_sql)?;
        let mut roi_topics: Vec<(String, String, f64, f64, f64, bool, f64)> = roi_stmt
            .query_map(params![since_30d], |r| {
                let id: String = r.get(0)?;
                let domain: String = r.get(1)?;
                let weight: f64 = r.get(2)?;
                let est_mins: f64 = r.get(3)?;
                let mastery: f64 = r.get(4)?;
                let raw_roi = if est_mins > 0.0 {
                    (weight * (1.0 - mastery)) / (est_mins / 60.0)
                } else {
                    0.0
                };
                let boosted = focus_domains.contains(&domain);
                let eff_roi = if boosted { raw_roi * 1.15 } else { raw_roi };
                Ok((id, domain, mastery, weight, est_mins, boosted, eff_roi))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !focus_domains.is_empty() {
            roi_topics.sort_by(|a, b| b.6.total_cmp(&a.6).then_with(|| a.0.cmp(&b.0)));
        }
        for (topic_id, _domain, mastery, _weight, _est_mins, boosted, eff_roi) in roi_topics {
            if used.b3 >= b3_cap {
                break;
            }
            let roi = if boosted { eff_roi / 1.15 } else { eff_roi };
            for row in q_stmt.query_map(params![topic_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    sql_i64_to_u32(1, r.get::<_, i64>(1)?)?,
                ))
            })? {
                let row = row?;
                if used.b3 + row.1 > b3_cap || total_used + row.1 > budget_secs {
                    continue;
                }
                if seen.insert(row.0.clone()) {
                    used.b3 += row.1;
                    total_used += row.1;
                    items.push(PlannedItem {
                        item_id: row.0,
                        item_scope: "QUESTION".into(),
                        topic_id: topic_id.clone(),
                        bucket: PlanBucket::RoiFrontier,
                        est_secs: row.1,
                        rationale: if boosted {
                            format!(
                                "Focus boost · ROI ({roi:.2} marks/hr, mastery {:.0}%)",
                                mastery * 100.0
                            )
                        } else {
                            format!(
                                "High ROI ({roi:.2} marks/hr, mastery {:.0}%)",
                                mastery * 100.0
                            )
                        },
                    });
                }
            }
        }
    }
    items.extend(b4_items);
    let total_est_secs: u32 = items.iter().map(|i| i.est_secs).sum();
    Ok(DailyPlan {
        days_to_exam,
        target_retention: desired_r,
        budget_mins,
        total_est_mins: total_est_secs.div_ceil(60),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_domain::ErrorCategory;
    use gate_storage::StorageEngine;
    use gate_test_support::TempDirGuard;
    use std::path::Path;

    fn fixture_engine(name: &str, content_db: &Path) -> (StorageEngine, TempDirGuard) {
        let dir = TempDirGuard::new(name);
        let user = dir.path().join("user.db");
        let engine = StorageEngine::open(&user, content_db, "dev_test".into()).unwrap();
        (engine, dir)
    }

    #[test]
    fn grade_response_handles_alternatives_ranges_and_penalties() {
        let mcq = AnswerSpec::Mcq {
            alternatives: vec![2, 3],
        };
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 3 }, 2, -0.6667),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 1 }, 2, -0.6667),
            (false, false, -0.6667)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Skipped, 2, -0.6667),
            (false, true, 0.0)
        );

        let msq = AnswerSpec::Msq {
            alternatives: vec![12, 13],
        };
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 12 }, 1, 0.0),
            (true, false, 1.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 4 }, 1, 0.0),
            (false, false, 0.0)
        );

        let nat = AnswerSpec::Nat {
            ranges: vec![(13.3, 13.3), (13.5, 13.5)],
        };
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: 13.5 }, 2, 0.0),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: f64::NAN }, 2, 0.0),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(
                &nat,
                &UserResponse::Nat {
                    value: f64::INFINITY
                },
                2,
                0.0
            ),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: 13.3 }, 2, 0.0),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 4 }, 2, f64::NAN),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 0 }, 1, 0.0),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 16 }, 1, 0.0),
            (false, false, 0.0)
        );
    }

    #[test]
    fn auto_rating_matrix_and_retention_ratchet() {
        let e = 100_000;
        assert_eq!(
            auto_fsrs_rating(false, ConfidenceLevel::Sure, 90_000, e),
            (1, true)
        );
        assert_eq!(
            auto_fsrs_rating(false, ConfidenceLevel::Guess, 90_000, e),
            (1, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Guess, 10_000, e),
            (1, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Fifty, 90_000, e),
            (2, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 140_000, e),
            (3, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 140_100, e),
            (2, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 70_000, e),
            (3, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 69_900, e),
            (4, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 0, 0),
            (4, false)
        );
        for (d, r) in [
            (-5, 0.96),
            (0, 0.96),
            (1, 0.96),
            (6, 0.96),
            (7, 0.94),
            (21, 0.94),
            (22, 0.90),
            (60, 0.90),
            (61, 0.88),
            (90, 0.88),
        ] {
            assert_eq!(target_retention(d), r, "days_to_exam={d}");
        }
    }

    #[test]
    fn evaluate_and_schedule_clamps_exam_and_uses_fractional_elapsed() {
        let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
        let content = root.join("out/content.db");
        if !content.is_file() {
            return;
        }
        let (mut engine, _dir) = fixture_engine("evaluate", &content);
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 10 * MS_PER_DAY_MS; // 10 days out -> ratchet 0.94, clamp cap 4d
        assert_eq!(target_retention(10), 0.94);
        let item = "CS-2026-S1-Q1";
        let (v1, p1) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: item,
                response: &UserResponse::Skipped,
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 0,
                now_ms: now,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(v1.fsrs_rating, 1);
        assert!(
            v1.next_interval_days <= 4.0 + 1e-6,
            "exam clamp violated: {}",
            v1.next_interval_days
        );
        let SyncEventPayload::Attempt {
            prev_state,
            elapsed_days_f32,
            ..
        } = &p1
        else {
            panic!("expected Attempt payload");
        };
        assert!(prev_state.is_none());
        assert_eq!(*elapsed_days_f32, 0.0);
        engine.record_event(now, &p1).unwrap();

        // Same-day second attempt: elapsed_days_f32 must be fractional, not 0.
        let later = now + 43_200_000; // 12 hours
        let (v2, p2) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: item,
                response: &UserResponse::Skipped,
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 0,
                now_ms: later,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(v2.fsrs_rating, 1);
        let SyncEventPayload::Attempt {
            prev_state,
            elapsed_days_f32,
            ..
        } = &p2
        else {
            panic!("expected Attempt payload");
        };
        assert!((*elapsed_days_f32 - 0.5).abs() < 1e-6);
        assert!(prev_state.is_some());
        assert!(v2.next_due_ms > later);
    }

    #[test]
    fn daily_plan_is_deterministic_and_respects_budget() {
        let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
        let content = root.join("out/content.db");
        if !content.is_file() {
            return;
        }
        let (mut engine, _dir) = fixture_engine("plan", &content);
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 47 * MS_PER_DAY_MS;
        // Seed real wrong Sure attempts (matching each item's q_type) so DecayRescue and Bucket 2 have genuine signal.
        let mut first_attempt_id = None;
        for (i, item) in ["CS-2026-S1-Q1", "CS-2026-S1-Q2", "CS-2026-S1-Q3"]
            .iter()
            .enumerate()
        {
            let q_type: String = engine
                .conn
                .query_row(
                    "SELECT q_type FROM content.questions WHERE id = ?1",
                    params![item],
                    |r| r.get(0),
                )
                .unwrap();
            let wrong = match q_type.as_str() {
                "MCQ" => UserResponse::Mcq { idx: 9 },
                "MSQ" => UserResponse::Msq { mask: 0 },
                _ => UserResponse::Nat { value: f64::NAN },
            };
            let (verdict, payload) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: item,
                    response: &wrong,
                    confidence: ConfidenceLevel::Sure,
                    elapsed_ms: 60_000,
                    now_ms: now + i as i64 * 1000,
                    exam_ms: exam,
                },
            )
            .unwrap();
            assert!(verdict.false_mastery);
            if first_attempt_id.is_none() {
                first_attempt_id = Some(verdict.attempt_id);
            }
            engine
                .record_event(now + i as i64 * 1000, &payload)
                .unwrap();
        }
        engine
            .record_event(
                now + 10_000,
                &SyncEventPayload::ErrorTag {
                    attempt_id: first_attempt_id.unwrap(),
                    tag: ErrorCategory::ConceptGap,
                },
            )
            .unwrap();

        let p1 = build_daily_plan(&engine.conn, &fsrs, 60, now, exam).unwrap();
        let p2 = build_daily_plan(&engine.conn, &fsrs, 60, now, exam).unwrap();
        assert_eq!(p1.items.len(), p2.items.len());
        assert_eq!(p1.total_est_mins, p2.total_est_mins);
        assert_eq!(p1.target_retention, 0.90);
        assert!(
            p1.total_est_mins <= 60,
            "plan exceeded budget: {}",
            p1.total_est_mins
        );
        let ids: HashSet<&str> = p1.items.iter().map(|i| i.item_id.as_str()).collect();
        assert_eq!(ids.len(), p1.items.len(), "duplicate planned items");
        assert!(p1.items.iter().any(|i| i.bucket == PlanBucket::DecayRescue));
        assert!(p1.items.iter().any(|i| i.bucket == PlanBucket::RoiFrontier));
    }

    #[test]
    fn daily_plan_serves_msq_detox_for_msq_deconstructor() {
        let dir = TempDirGuard::new("msq_detox_parity");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "detox_test", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('os.sync', 'os', 'Sync', 3.0, 60, 0)",
                [],
            )
            .unwrap();
        for (id, q_type, ans) in [
            ("MSQ-1", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-2", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-3", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-4", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-5", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MCQ-1", "MCQ", r#"{"mode":"mcq","alternatives":[0]}"#),
        ] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1, 'os.sync', ?2, 2, 0.0, 120, 3, 2026,
                             ?3, 'OFFICIAL', 1, 0, '[]', '[]', ?1)",
                    params![id, q_type, ans],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 45 * MS_PER_DAY_MS;
        // 4 zero-penalty wrong MSQ attempts -> total_bleed = 0, msq_n = 4, msq_acc = 0.0.
        for (i, id) in ["MSQ-1", "MSQ-2", "MSQ-3", "MSQ-4"].iter().enumerate() {
            let (_, payload) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: id,
                    response: &UserResponse::Msq { mask: 2 },
                    confidence: ConfidenceLevel::Fifty,
                    elapsed_ms: 90_000,
                    now_ms: now + i as i64 * 1000,
                    exam_ms: exam,
                },
            )
            .unwrap();
            engine
                .record_event(now + i as i64 * 1000, &payload)
                .unwrap();
        }

        let plan = build_daily_plan(&engine.conn, &fsrs, 60, now + 10_000, exam).unwrap();
        let detox_items: Vec<_> = plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::Detox)
            .collect();
        assert!(!detox_items.is_empty(), "expected at least one Detox item");
        for item in detox_items {
            assert!(
                item.item_id.starts_with("MSQ-"),
                "expected MSQ detox item, got {}",
                item.item_id
            );
            assert!(item.rationale.contains("MSQ"), "{}", item.rationale);
        }
    }

    #[test]
    fn daily_plan_propagates_negative_expected_secs_error() {
        let dir = TempDirGuard::new("neg_expected_secs");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "corrupt", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('ga.quant', 'ga', 'Quant', 5.0, 60, 0)",
                [],
            )
            .unwrap();
        cconn
            .execute(
                "INSERT INTO questions
                    (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                     answer_json, answer_source, gradeable, deprecated_2027,
                     prompt_ast, solution_ast, source_label)
                 VALUES ('BAD-1', 'ga.quant', 'MCQ', 1, -0.33, -10, 3, 2026,
                         '{\"mode\":\"mcq\",\"alternatives\":[0]}', 'OFFICIAL', 1, 0,
                         '[]', '[]', 'BAD-1')",
                [],
            )
            .unwrap();
        drop(cconn);

        let engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let err = build_daily_plan(&engine.conn, &fsrs, 30, now, now + 30 * MS_PER_DAY_MS)
            .expect_err("negative expected_secs must not be silently dropped");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("Conversion error") && msg.contains("number too small"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn daily_plan_boosts_focus_subjects_deterministically() {
        let dir = TempDirGuard::new("focus_boost");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "focus", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('ga.quant', 'ga', 'Quant', 5.0, 60, 0),
                        ('os.sync', 'os', 'Sync', 4.6, 60, 0)",
                [],
            )
            .unwrap();
        for (id, topic, q_type, ans) in [
            (
                "GA-1",
                "ga.quant",
                "MSQ",
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "OS-1",
                "os.sync",
                "MSQ",
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
        ] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1, ?2, ?3, 1, 0.0, 90, 3, 2026,
                             ?4, 'OFFICIAL', 1, 0,
                             '[]', '[]', ?1)",
                    params![id, topic, q_type, ans],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 45 * MS_PER_DAY_MS;
        let base_plan = build_daily_plan(&engine.conn, &fsrs, 30, now, exam).unwrap();
        let base_roi: Vec<_> = base_plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::RoiFrontier)
            .collect();
        assert_eq!(base_roi[0].topic_id, "ga.quant");

        // Boost `os`: 4.6 * 1.15 = 5.29 > 5.0 -> os.sync moves ahead deterministically.
        engine
            .record_event(
                now,
                &SyncEventPayload::PrefUpdated {
                    key: "focus_subjects".into(),
                    val_json: r#"["os"]"#.into(),
                },
            )
            .unwrap();
        let boosted_plan = build_daily_plan(&engine.conn, &fsrs, 30, now, exam).unwrap();
        let boosted_roi: Vec<_> = boosted_plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::RoiFrontier)
            .collect();
        assert_eq!(boosted_roi[0].topic_id, "os.sync");
        assert!(boosted_roi[0].rationale.contains("Focus boost"));
    }
}
