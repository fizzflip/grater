//! Deterministic, indexed diagnostic SQL views and detox prescriptions.
//!
//! All timestamps are milliseconds. Every query has a deterministic ORDER BY
//! tie-breaker; no `ORDER BY RANDOM()`.

use anyhow::Result;
use fsrs::FSRS;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub use gate_domain::DetoxPrescription;
use gate_domain::{
    DetoxMetrics, MS_PER_DAY_MS, QUADRANT_ACC_THRESHOLD, QUADRANT_MIN_ATTEMPTS,
    SPEED_RATIO_SLOW_THRESHOLD, classify_detox,
};
use gate_scheduler::topic_retrievabilities;
use gate_storage::{COMPLETED_NON_EMPTY_SESSION_PREDICATE, sql_i64_to_u32};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BleedRow {
    pub topic_id: String,
    pub neg_mistakes: u32,
    pub marks_bled: f64,
    pub reckless_guesses: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadrantRow {
    pub topic_id: String,
    pub attempts_n: u32,
    pub accuracy_pct: f64,
    pub speed_ratio: f64,
    pub quadrant: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationRow {
    pub confidence: String,
    pub total: u32,
    pub actual_acc_pct: f64,
    pub false_mastery_hits: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoiRow {
    pub topic_id: String,
    pub domain: String,
    pub cs_weight: f64,
    pub mastery: f64,
    pub roi_marks_per_hr: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticDashboard {
    pub bleed: Vec<BleedRow>,
    pub quadrants: Vec<QuadrantRow>,
    pub calibration: Vec<CalibrationRow>,
    pub top_roi: Vec<RoiRow>,
    pub recommended_detox: DetoxPrescription,
    pub detox_reason: String,
    pub mistakes_count: u32,
    pub sprints_count: u32,
}

/// Expected recoverable marks per study hour using live FSRS-7 topic retrievability
/// (single source of truth shared with `gate_scheduler::build_daily_plan`).
///
/// Lucky guesses (`fsrs_rating = 1`) never increment `real_correct_n`, keeping topic
/// mastery at `0.0` until a real correct retrieval occurs.
pub fn query_roi(conn: &mut Connection, now_ms: i64, limit: u32) -> Result<Vec<RoiRow>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let fsrs = FSRS::default();
    let retrievability = topic_retrievabilities(conn, &fsrs, now_ms)?;
    query_roi_with_recalls(conn, &retrievability, limit)
}

/// Computes ROI rows from precomputed live FSRS-7 topic retrievabilities (avoids redundant FSRS work).
pub fn query_roi_with_recalls(
    conn: &Connection,
    retrievability: &HashMap<String, f64>,
    limit: u32,
) -> Result<Vec<RoiRow>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut scored: Vec<(f64, RoiRow)> = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT id, domain, cs_weight, est_study_mins
             FROM content.topics
             WHERE deprecated_2027 = 0 AND cs_weight > 0",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let domain: String = r.get(1)?;
            let cs_weight: f64 = r.get(2)?;
            let est_mins: f64 = r.get(3)?;
            let mastery = retrievability.get(&id).copied().unwrap_or(0.0);
            let raw_roi = if est_mins > 0.0 {
                (cs_weight * (1.0 - mastery)) / (est_mins / 60.0)
            } else {
                0.0
            };
            scored.push((
                raw_roi,
                RoiRow {
                    topic_id: id,
                    domain,
                    cs_weight,
                    mastery,
                    roi_marks_per_hr: round_to(raw_roi, 3),
                },
            ));
        }
    }
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.topic_id.cmp(&b.1.topic_id))
    });
    Ok(scored
        .into_iter()
        .take(limit as usize)
        .map(|(_, row)| row)
        .collect())
}

fn format_detox_reason(
    prescription: DetoxPrescription,
    m: &DetoxMetrics,
    sure_calibration: Option<(u32, f64)>,
) -> String {
    match prescription {
        DetoxPrescription::SkipDiscipline => {
            let pct = m.bleed_mark_ratio() * 100.0;
            let tip = match sure_calibration {
                Some((total, acc_pct)) if total >= 5 && acc_pct < 65.0 => {
                    " (Tip: skip MCQs when confidence < 25% — negative marking turns guesses negative-EV.)"
                }
                _ => "",
            };
            format!(
                "Lost {:.2} marks ({pct:.1}% of MCQ marks, {} wild guesses) in the last 7 days.{tip}",
                m.total_bleed, m.reckless_wrong
            )
        }
        DetoxPrescription::MsqDeconstructor => {
            format!(
                "MSQ accuracy is {:.0}% ({} attempts). Drilling statement decomposition.",
                m.msq_acc * 100.0,
                m.msq_n
            )
        }
        DetoxPrescription::CalcSprint => {
            format!(
                "{}/{} recent mistakes were calculation slips. Drilling NAT precision.",
                m.calc_errs, m.wrong_n
            )
        }
        DetoxPrescription::SpeedLadder => {
            "No acute bleed or trap alert; optimizing solve speed on familiar topics.".into()
        }
    }
}

fn round_to(val: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (val * factor).round() / factor
}

/// Builds the full dashboard in a single indexed pass over `attempts` (instead of 5 separate scans).
pub fn build_dashboard(
    conn: &mut Connection,
    now_ms: i64,
    window_days: u32,
) -> Result<DiagnosticDashboard> {
    let fsrs = FSRS::default();
    let retrievability = topic_retrievabilities(conn, &fsrs, now_ms)?;
    build_dashboard_with_recalls(conn, now_ms, window_days, &retrievability)
}

/// Same as [`build_dashboard`], reusing caller-computed live FSRS-7 topic retrievabilities.
pub fn build_dashboard_with_recalls(
    conn: &Connection,
    now_ms: i64,
    window_days: u32,
    retrievability: &HashMap<String, f64>,
) -> Result<DiagnosticDashboard> {
    let since_ms = now_ms.saturating_sub(i64::from(window_days).saturating_mul(MS_PER_DAY_MS));
    let since_7d_ms = now_ms.saturating_sub(7 * MS_PER_DAY_MS);
    let min_since = since_ms.min(since_7d_ms);

    #[derive(Default)]
    struct TopicWin {
        neg_mistakes: u32,
        neg_sum: f64,
        reckless_guesses: u32,
        n: u32,
        correct_n: u64,
        speed_sum: f64,
        speed_n: u64,
    }
    #[derive(Default)]
    struct CalWin {
        total: u32,
        correct_n: u64,
        false_mastery: u32,
    }

    let mut topic_wins: HashMap<String, TopicWin> = HashMap::new();
    let mut cal_wins: BTreeMap<String, CalWin> = BTreeMap::new();

    let mut total_bleed = 0.0f64;
    let mut msq_n = 0i64;
    let mut msq_correct = 0i64;
    let mut wrong_n = 0i64;
    let mut calc_errs = 0i64;
    let mut mcq_n = 0i64;
    let mut mcq_marks_possible = 0.0f64;
    let mut reckless_wrong = 0i64;
    let mut mistakes_count = 0u32;

    {
        let mut stmt = conn.prepare_cached(
            "SELECT topic_id, q_type, score_delta, is_correct, is_skipped,
                    elapsed_ms, expected_ms, confidence, error_tag,
                    attempted_at_ms, marks
             FROM attempts
             WHERE attempted_at_ms >= ?1",
        )?;
        let mut rows = stmt.query(params![min_since])?;
        while let Some(r) = rows.next()? {
            let topic_id: String = r.get(0)?;
            let q_type: String = r.get(1)?;
            let score_delta: f64 = r.get(2)?;
            let is_correct: i64 = r.get(3)?;
            let is_skipped: i64 = r.get(4)?;
            let elapsed_ms: i64 = r.get(5)?;
            let expected_ms: i64 = r.get(6)?;
            let confidence: String = r.get(7)?;
            let error_tag: Option<String> = r.get(8)?;
            let ts: i64 = r.get(9)?;
            let marks: f64 = r.get(10)?;

            if is_skipped != 0 {
                continue;
            }
            if ts >= since_ms && (is_correct == 0 || error_tag.is_some()) {
                mistakes_count = mistakes_count.saturating_add(1);
            }

            if ts >= since_7d_ms {
                if score_delta < 0.0 {
                    total_bleed += -score_delta;
                    if confidence == "GUESS" {
                        reckless_wrong += 1;
                    }
                }
                if q_type == "MCQ" {
                    mcq_n += 1;
                    mcq_marks_possible += marks;
                } else if q_type == "MSQ" {
                    msq_n += 1;
                    if is_correct != 0 {
                        msq_correct += 1;
                    }
                }
                if is_correct == 0 {
                    wrong_n += 1;
                    if error_tag.as_deref() == Some("SILLY_CALC") {
                        calc_errs += 1;
                    }
                }
            }

            if ts >= since_ms {
                let tw = topic_wins.entry(topic_id).or_default();
                tw.n += 1;
                tw.correct_n += u64::from(is_correct != 0);
                if score_delta < 0.0 {
                    tw.neg_mistakes += 1;
                    tw.neg_sum += score_delta;
                    if confidence == "GUESS" {
                        tw.reckless_guesses += 1;
                    }
                }
                if expected_ms > 0 {
                    tw.speed_sum += (elapsed_ms as f64) / (expected_ms as f64);
                    tw.speed_n += 1;
                }

                let is_sure_wrong = confidence == "SURE" && is_correct == 0;
                let cw = cal_wins.entry(confidence).or_default();
                cw.total += 1;
                if is_correct != 0 {
                    cw.correct_n += 1;
                } else if is_sure_wrong {
                    cw.false_mastery += 1;
                }
            }
        }
    }

    let mut bleed = Vec::new();
    let mut quadrants = Vec::new();
    for (topic_id, tw) in topic_wins {
        let marks_bled = round_to(tw.neg_sum.abs(), 2);
        if marks_bled > 0.0 {
            bleed.push(BleedRow {
                topic_id: topic_id.clone(),
                neg_mistakes: tw.neg_mistakes,
                marks_bled,
                reckless_guesses: tw.reckless_guesses,
            });
        }
        if tw.n >= QUADRANT_MIN_ATTEMPTS {
            let acc = (tw.correct_n as f64) / f64::from(tw.n);
            let sr = if tw.speed_n > 0 {
                tw.speed_sum / (tw.speed_n as f64)
            } else {
                1.0
            };
            let quadrant = if acc >= QUADRANT_ACC_THRESHOLD && sr <= SPEED_RATIO_SLOW_THRESHOLD {
                "FAST_RIGHT"
            } else if acc >= QUADRANT_ACC_THRESHOLD {
                "SLOW_RIGHT"
            } else if sr <= SPEED_RATIO_SLOW_THRESHOLD {
                "FAST_WRONG"
            } else {
                "SLOW_WRONG"
            };
            quadrants.push(QuadrantRow {
                topic_id,
                attempts_n: tw.n,
                accuracy_pct: round_to(acc * 100.0, 1),
                speed_ratio: round_to(sr, 2),
                quadrant: quadrant.into(),
            });
        }
    }
    bleed.sort_by(|a, b| {
        b.marks_bled
            .total_cmp(&a.marks_bled)
            .then_with(|| a.topic_id.cmp(&b.topic_id))
    });
    quadrants.sort_by(|a, b| {
        a.accuracy_pct
            .total_cmp(&b.accuracy_pct)
            .then_with(|| a.topic_id.cmp(&b.topic_id))
    });

    let calibration: Vec<CalibrationRow> = cal_wins
        .into_iter()
        .map(|(confidence, cw)| CalibrationRow {
            confidence,
            total: cw.total,
            actual_acc_pct: round_to(((cw.correct_n as f64) / f64::from(cw.total)) * 100.0, 1),
            false_mastery_hits: cw.false_mastery,
        })
        .collect();

    let top_roi = query_roi_with_recalls(conn, retrievability, 10)?;

    let detox_metrics = DetoxMetrics {
        total_bleed,
        msq_n,
        msq_acc: if msq_n > 0 {
            (msq_correct as f64) / (msq_n as f64)
        } else {
            0.0
        },
        wrong_n,
        calc_errs,
        mcq_n,
        mcq_marks_possible,
        reckless_wrong,
    };
    let sure_cal = calibration
        .iter()
        .find(|c| c.confidence == "SURE")
        .map(|c| (c.total, c.actual_acc_pct));
    let recommended_detox = classify_detox(&detox_metrics);
    let detox_reason = format_detox_reason(recommended_detox, &detox_metrics, sure_cal);

    let sprints_sql = format!(
        "SELECT COUNT(*) FROM mock_sessions s WHERE {COMPLETED_NON_EMPTY_SESSION_PREDICATE}"
    );
    let sprints_count: i64 = conn.query_row(&sprints_sql, [], |r| r.get(0))?;

    Ok(DiagnosticDashboard {
        bleed,
        quadrants,
        calibration,
        top_roi,
        recommended_detox,
        detox_reason,
        mistakes_count,
        sprints_count: sql_i64_to_u32(0, sprints_count)?,
    })
}

#[cfg(test)]
mod tests;
