//! Deterministic, indexed diagnostic SQL views and detox prescriptions.
//!
//! All timestamps are milliseconds. Every query has a deterministic ORDER BY
//! tie-breaker; no `ORDER BY RANDOM()`.

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub use gate_domain::DetoxPrescription;
use gate_domain::{DETOX_METRICS_SQL, MS_PER_DAY_MS, ROI_SCORE_SQL, classify_detox};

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

fn to_u32(col: usize, v: i64) -> rusqlite::Result<u32> {
    u32::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

/// Negative-marking bleed per topic over a rolling window.
pub fn query_bleed(conn: &Connection, since_ms: i64) -> Result<Vec<BleedRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT
            topic_id,
            COUNT(*) FILTER (WHERE score_delta < 0) AS neg_mistakes,
            ROUND(ABS(SUM(CASE WHEN score_delta < 0 THEN score_delta ELSE 0 END)), 2) AS marks_bled,
            COUNT(*) FILTER (WHERE score_delta < 0 AND confidence = 'GUESS') AS reckless_guesses
         FROM attempts
         WHERE attempted_at_ms >= ?1 AND is_skipped = 0
         GROUP BY topic_id
         HAVING marks_bled > 0
         ORDER BY marks_bled DESC, topic_id ASC",
    )?;
    let rows = stmt
        .query_map(params![since_ms], |r| {
            Ok(BleedRow {
                topic_id: r.get(0)?,
                neg_mistakes: to_u32(1, r.get::<_, i64>(1)?)?,
                marks_bled: r.get(2)?,
                reckless_guesses: to_u32(3, r.get::<_, i64>(3)?)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Speed x Accuracy quadrants per topic (min 3 non-skipped attempts).
pub fn query_quadrants(conn: &Connection, since_ms: i64) -> Result<Vec<QuadrantRow>> {
    let mut stmt = conn.prepare_cached(
        "WITH stats AS (
            SELECT topic_id, COUNT(*) AS n, AVG(is_correct) AS acc,
                   AVG(CAST(elapsed_ms AS REAL) / NULLIF(expected_ms, 0)) AS speed_ratio
            FROM attempts
            WHERE is_skipped = 0 AND attempted_at_ms >= ?1
            GROUP BY topic_id
            HAVING n >= 3
         )
         SELECT topic_id, n,
                ROUND(acc * 100.0, 1) AS accuracy_pct,
                ROUND(COALESCE(speed_ratio, 1.0), 2) AS speed_ratio,
             CASE
                 WHEN acc >= 0.70 AND COALESCE(speed_ratio, 1.0) <= 1.10 THEN 'FAST_RIGHT'
                 WHEN acc >= 0.70 AND COALESCE(speed_ratio, 1.0) >  1.10 THEN 'SLOW_RIGHT'
                 WHEN acc <  0.70 AND COALESCE(speed_ratio, 1.0) <= 1.10 THEN 'FAST_WRONG'
                 ELSE 'SLOW_WRONG'
             END AS quadrant
         FROM stats
         ORDER BY accuracy_pct ASC, topic_id ASC",
    )?;
    let rows = stmt
        .query_map(params![since_ms], |r| {
            Ok(QuadrantRow {
                topic_id: r.get(0)?,
                attempts_n: to_u32(1, r.get::<_, i64>(1)?)?,
                accuracy_pct: r.get(2)?,
                speed_ratio: r.get(3)?,
                quadrant: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Confidence calibration and false-mastery hits (Sure + wrong).
pub fn query_calibration(conn: &Connection, since_ms: i64) -> Result<Vec<CalibrationRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT confidence, COUNT(*) AS total,
                ROUND(AVG(is_correct) * 100.0, 1) AS actual_acc_pct,
                SUM(CASE WHEN confidence = 'SURE' AND is_correct = 0 THEN 1 ELSE 0 END) AS false_mastery
         FROM attempts
         WHERE is_skipped = 0 AND attempted_at_ms >= ?1
         GROUP BY confidence
         ORDER BY confidence ASC",
    )?;
    let rows = stmt
        .query_map(params![since_ms], |r| {
            Ok(CalibrationRow {
                confidence: r.get(0)?,
                total: to_u32(1, r.get::<_, i64>(1)?)?,
                actual_acc_pct: r.get(2)?,
                false_mastery_hits: to_u32(3, r.get::<_, i64>(3)?)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Expected recoverable marks per study hour (same formula as gate_scheduler's ROI bucket).
///
/// Lucky guesses (`fsrs_rating = 1`) count as `0.0` mastery. Ordering uses the
/// unrounded ROI expression so rankings match `gate_scheduler::build_daily_plan`.
pub fn query_roi(conn: &Connection, since_30d_ms: i64, limit: u32) -> Result<Vec<RoiRow>> {
    let sql = format!(
        "WITH topic_mastery AS (
            SELECT topic_id,
                   AVG(CASE WHEN fsrs_rating = 1 THEN 0.0 ELSE is_correct END) AS recent_acc
            FROM attempts
            WHERE attempted_at_ms >= ?1 AND is_skipped = 0
            GROUP BY topic_id
         )
         SELECT t.id, t.domain, t.cs_weight, COALESCE(m.recent_acc, 0.0) AS mastery,
                ROUND({ROI_SCORE_SQL}, 3) AS roi
         FROM content.topics t
         LEFT JOIN topic_mastery m ON m.topic_id = t.id
         WHERE t.deprecated_2027 = 0 AND t.cs_weight > 0
         ORDER BY {ROI_SCORE_SQL} DESC,
                  t.id ASC
         LIMIT ?2"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt
        .query_map(params![since_30d_ms, i64::from(limit)], |r| {
            Ok(RoiRow {
                topic_id: r.get(0)?,
                domain: r.get(1)?,
                cs_weight: r.get(2)?,
                mastery: r.get(3)?,
                roi_marks_per_hr: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn format_detox_reason(
    prescription: DetoxPrescription,
    total_bleed: f64,
    msq_n: i64,
    msq_acc: f64,
    wrong_n: i64,
    calc_errs: i64,
) -> String {
    match prescription {
        DetoxPrescription::SkipDiscipline => {
            format!("Lost {total_bleed:.2} marks to negative marking in the last 7 days.")
        }
        DetoxPrescription::MsqDeconstructor => {
            format!(
                "MSQ accuracy is {:.0}% ({msq_n} attempts). Drilling statement decomposition.",
                msq_acc * 100.0
            )
        }
        DetoxPrescription::CalcSprint => {
            format!(
                "{calc_errs}/{wrong_n} recent mistakes were calculation slips. Drilling NAT precision."
            )
        }
        DetoxPrescription::SpeedLadder => {
            "No acute bleed or trap alert; optimizing solve speed on familiar topics.".into()
        }
    }
}

/// Picks the single highest-impact detox drill over a rolling 7-day window.
///
/// Priority: `SkipDiscipline` (`bleed >= 3.0`), then `MsqDeconstructor` (`n >= 4 && acc < 0.55`),
/// then `CalcSprint` (`wrong >= 5 && calc_errs >= 25%`), else `SpeedLadder` fallback.
pub fn recommend_detox(conn: &Connection, since_7d_ms: i64) -> Result<(DetoxPrescription, String)> {
    let (total_bleed, msq_n, msq_acc, wrong_n, calc_errs): (f64, i64, f64, i64, i64) = conn
        .query_row(DETOX_METRICS_SQL, params![since_7d_ms], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
    let prescription = classify_detox(total_bleed, msq_n, msq_acc, wrong_n, calc_errs);
    let reason = format_detox_reason(
        prescription,
        total_bleed,
        msq_n,
        msq_acc,
        wrong_n,
        calc_errs,
    );
    Ok((prescription, reason))
}

fn round_to(val: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (val * factor).round() / factor
}

/// Builds the full dashboard in a single indexed pass over `attempts` (instead of 5 separate scans).
pub fn build_dashboard(
    conn: &Connection,
    now_ms: i64,
    window_days: u32,
) -> Result<DiagnosticDashboard> {
    let since_ms = now_ms.saturating_sub(i64::from(window_days).saturating_mul(MS_PER_DAY_MS));
    let since_7d_ms = now_ms.saturating_sub(7 * MS_PER_DAY_MS);
    let since_30d_ms = now_ms.saturating_sub(30 * MS_PER_DAY_MS);
    let min_since = since_ms.min(since_7d_ms).min(since_30d_ms);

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
    #[derive(Default)]
    struct MasteryWin {
        sum: f64,
        n: u64,
    }

    let mut topic_wins: HashMap<String, TopicWin> = HashMap::new();
    let mut cal_wins: BTreeMap<String, CalWin> = BTreeMap::new();
    let mut roi_mastery: HashMap<String, MasteryWin> = HashMap::new();

    let mut total_bleed = 0.0f64;
    let mut msq_n = 0i64;
    let mut msq_correct = 0i64;
    let mut wrong_n = 0i64;
    let mut calc_errs = 0i64;
    let mut mistakes_count = 0u32;

    {
        let mut stmt = conn.prepare_cached(
            "SELECT topic_id, q_type, score_delta, is_correct, is_skipped,
                    elapsed_ms, expected_ms, confidence, error_tag, fsrs_rating,
                    attempted_at_ms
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
            let fsrs_rating: i64 = r.get(9)?;
            let ts: i64 = r.get(10)?;

            if ts >= since_ms && (is_correct == 0 || error_tag.is_some()) {
                mistakes_count = mistakes_count.saturating_add(1);
            }
            if is_skipped != 0 {
                continue;
            }

            if ts >= since_7d_ms {
                if score_delta < 0.0 {
                    total_bleed += -score_delta;
                }
                if q_type == "MSQ" {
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

            if ts >= since_30d_ms {
                let m = roi_mastery.entry(topic_id.clone()).or_default();
                m.sum += if fsrs_rating == 1 {
                    0.0
                } else {
                    is_correct as f64
                };
                m.n += 1;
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
                if expected_ms != 0 {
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
        if tw.n >= 3 {
            let acc = (tw.correct_n as f64) / f64::from(tw.n);
            let sr = if tw.speed_n > 0 {
                tw.speed_sum / (tw.speed_n as f64)
            } else {
                1.0
            };
            let quadrant = if acc >= 0.70 && sr <= 1.10 {
                "FAST_RIGHT"
            } else if acc >= 0.70 {
                "SLOW_RIGHT"
            } else if sr <= 1.10 {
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

    let mut roi_scored: Vec<(f64, RoiRow)> = Vec::new();
    {
        let mut tstmt = conn.prepare_cached(
            "SELECT id, domain, cs_weight, est_study_mins
             FROM content.topics
             WHERE deprecated_2027 = 0 AND cs_weight > 0",
        )?;
        let mut trows = tstmt.query([])?;
        while let Some(r) = trows.next()? {
            let id: String = r.get(0)?;
            let domain: String = r.get(1)?;
            let cs_weight: f64 = r.get(2)?;
            let est_mins: f64 = r.get(3)?;
            let mastery = roi_mastery.get(&id).map_or(0.0, |m| m.sum / (m.n as f64));
            let raw_roi = if est_mins > 0.0 {
                (cs_weight * (1.0 - mastery)) / (est_mins / 60.0)
            } else {
                0.0
            };
            roi_scored.push((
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
    roi_scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.topic_id.cmp(&b.1.topic_id))
    });
    let top_roi: Vec<RoiRow> = roi_scored
        .into_iter()
        .take(10)
        .map(|(_, row)| row)
        .collect();

    let msq_acc = if msq_n > 0 {
        (msq_correct as f64) / (msq_n as f64)
    } else {
        0.0
    };
    let recommended_detox = classify_detox(total_bleed, msq_n, msq_acc, wrong_n, calc_errs);
    let detox_reason = format_detox_reason(
        recommended_detox,
        total_bleed,
        msq_n,
        msq_acc,
        wrong_n,
        calc_errs,
    );

    let sprints_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM mock_sessions s
         WHERE s.finished_at_ms IS NOT NULL
           AND EXISTS (SELECT 1 FROM attempts a WHERE a.session_id = s.session_id)",
        [],
        |r| r.get(0),
    )?;

    Ok(DiagnosticDashboard {
        bleed,
        quadrants,
        calibration,
        top_roi,
        recommended_detox,
        detox_reason,
        mistakes_count,
        sprints_count: to_u32(0, sprints_count)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_storage::StorageEngine;
    use gate_test_support::TempDirGuard;

    fn fixture_db(name: &str) -> (StorageEngine, TempDirGuard) {
        let dir = TempDirGuard::new(name);
        let content = dir.path().join("content.db");
        let user = dir.path().join("user.db");
        let conn = StorageEngine::create_content_db(&content, "test_analytics", "test", 0).unwrap();
        conn.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES ('coa.cache_mem','coa','Cache',3.0,60,0),
                    ('os.scheduling','os','Scheduling',1.5,40,0),
                    ('ga.quant','ga','Quant',5.5,45,0),
                    ('cn.legacy_proto','cn','Legacy',0.0,15,1)",
            [],
        )
        .unwrap();
        drop(conn);
        let engine = StorageEngine::open(&user, &content, "dev_test".into()).unwrap();
        (engine, dir)
    }

    struct SeedAttempt<'a> {
        topic_id: &'a str,
        q_type: &'a str,
        score_delta: f64,
        is_correct: i64,
        is_skipped: i64,
        confidence: &'a str,
        error_tag: Option<&'a str>,
        fsrs_rating: i64,
        elapsed_ms: i64,
        expected_ms: i64,
        attempted_at_ms: i64,
    }

    fn insert_seed(conn: &Connection, s: SeedAttempt<'_>) {
        conn.execute(
            "INSERT INTO attempts (
                attempt_id, item_id, topic_id, q_type, marks, score_delta,
                is_correct, is_skipped, elapsed_ms, expected_ms, confidence,
                error_tag, fsrs_rating, attempted_at_ms
             ) VALUES (?1,?2,?3,?4,2,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                ulid::Ulid::generate().to_string(),
                ulid::Ulid::generate().to_string(),
                s.topic_id,
                s.q_type,
                s.score_delta,
                s.is_correct,
                s.is_skipped,
                s.elapsed_ms,
                s.expected_ms,
                s.confidence,
                s.error_tag,
                s.fsrs_rating,
                s.attempted_at_ms,
            ],
        )
        .unwrap();
    }

    #[test]
    fn diagnostics_and_all_detox_branches() {
        let (engine, _dir) = fixture_db("diagnostics");
        let conn = &engine.conn;
        let now = 1_766_000_000_000;
        let since = now - 14 * MS_PER_DAY_MS;

        // 2 wrong MCQ guesses on coa (-2/3 each) + 1 correct + 3 fast-wrong os
        for _ in 0..2 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "coa.cache_mem",
                    q_type: "MCQ",
                    score_delta: -0.6667,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "GUESS",
                    error_tag: None,
                    fsrs_rating: 3,
                    elapsed_ms: 60_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "coa.cache_mem",
                q_type: "MCQ",
                score_delta: 2.0,
                is_correct: 1,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 3,
                elapsed_ms: 100_000,
                expected_ms: 165_000,
                attempted_at_ms: now,
            },
        );
        for _ in 0..3 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "os.scheduling",
                    q_type: "MCQ",
                    score_delta: -0.6667,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: Some("SILLY_CALC"),
                    fsrs_rating: 3,
                    elapsed_ms: 50_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }
        for _ in 0..3 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: 2.0,
                    is_correct: 1,
                    is_skipped: 0,
                    confidence: "FIFTY",
                    error_tag: None,
                    fsrs_rating: 3,
                    elapsed_ms: 100_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }

        let bleed = query_bleed(conn, since).unwrap();
        assert_eq!(bleed[0].topic_id, "os.scheduling"); // 3 x 0.6667 = 2.0
        let coa_bleed = bleed
            .iter()
            .find(|r| r.topic_id == "coa.cache_mem")
            .unwrap();
        assert_eq!(coa_bleed.neg_mistakes, 2);
        assert!((coa_bleed.marks_bled - 1.33).abs() < 1e-9);
        assert_eq!(coa_bleed.reckless_guesses, 2);

        let cal = query_calibration(conn, since).unwrap();
        let sure = cal.iter().find(|r| r.confidence == "SURE").unwrap();
        assert_eq!(sure.total, 4);
        assert_eq!(sure.false_mastery_hits, 3);
        assert_eq!(sure.actual_acc_pct, 25.0);

        let quads = query_quadrants(conn, since).unwrap();
        assert_eq!(quads.len(), 3);
        assert_eq!(quads[0].quadrant, "FAST_WRONG");
        let ga_quad = quads.iter().find(|r| r.topic_id == "ga.quant").unwrap();
        assert_eq!(ga_quad.quadrant, "FAST_RIGHT");

        let roi = query_roi(conn, now - 30 * MS_PER_DAY_MS, 10).unwrap();
        assert_eq!(roi.len(), 3, "deprecated topic excluded");
        // os.scheduling has mastery 0 and 1.5m/40min -> ROI 2.25 > coa's 2.0
        assert_eq!(roi[0].topic_id, "os.scheduling");

        assert_eq!(
            recommend_detox(conn, now - 7 * MS_PER_DAY_MS).unwrap().0,
            DetoxPrescription::SkipDiscipline
        );

        // Fresh window with MSQ failures -> MsqDeconstructor
        let (e2, _d2) = fixture_db("msq_detox");
        for _ in 0..4 {
            insert_seed(
                &e2.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "MSQ",
                    score_delta: 0.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "FIFTY",
                    error_tag: None,
                    fsrs_rating: 3,
                    elapsed_ms: 90_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e2.conn, now - 7 * MS_PER_DAY_MS)
                .unwrap()
                .0,
            DetoxPrescription::MsqDeconstructor
        );

        // Fresh window with calculation slips -> CalcSprint
        let (e3, _d3) = fixture_db("calc_detox");
        for _ in 0..5 {
            insert_seed(
                &e3.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: 0.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: Some("SILLY_CALC"),
                    fsrs_rating: 3,
                    elapsed_ms: 90_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e3.conn, now - 7 * MS_PER_DAY_MS)
                .unwrap()
                .0,
            DetoxPrescription::CalcSprint
        );

        // Empty window -> SpeedLadder
        let (e4, _d4) = fixture_db("speed_detox");
        assert_eq!(
            recommend_detox(&e4.conn, now - 7 * MS_PER_DAY_MS)
                .unwrap()
                .0,
            DetoxPrescription::SpeedLadder
        );
    }

    #[test]
    fn window_cutoffs_and_skipped_exclusion() {
        let (engine, _dir) = fixture_db("windows_and_skipped");
        let conn = &engine.conn;
        let now = 1_766_000_000_000;
        let since_7d = now - 7 * MS_PER_DAY_MS;
        let since_14d = now - 14 * MS_PER_DAY_MS;
        let since_30d = now - 30 * MS_PER_DAY_MS;

        // Just before 7d cutoff: included in 14d dashboard bleed/quad/cal and 30d ROI, excluded from 7d detox.
        for _ in 0..3 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "coa.cache_mem",
                    q_type: "MCQ",
                    score_delta: -2.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "GUESS",
                    error_tag: None,
                    fsrs_rating: 1,
                    elapsed_ms: 200_000,
                    expected_ms: 100_000,
                    attempted_at_ms: since_7d - 1,
                },
            );
        }
        // Exactly at 30d cutoff (inclusive) vs 1ms before (exclusive) for ROI.
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "NAT",
                score_delta: 2.0,
                is_correct: 1,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 3,
                elapsed_ms: 100_000,
                expected_ms: 100_000,
                attempted_at_ms: since_30d,
            },
        );
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "os.scheduling",
                q_type: "NAT",
                score_delta: 2.0,
                is_correct: 1,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 3,
                elapsed_ms: 100_000,
                expected_ms: 100_000,
                attempted_at_ms: since_30d - 1,
            },
        );
        // Synthetic corrupted skipped rows must be ignored by all 5 queries.
        for _ in 0..5 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "os.scheduling",
                    q_type: "MSQ",
                    score_delta: -2.0,
                    is_correct: 0,
                    is_skipped: 1,
                    confidence: "SURE",
                    error_tag: Some("SILLY_CALC"),
                    fsrs_rating: 1,
                    elapsed_ms: 5_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }

        let d = build_dashboard(conn, now, 14).unwrap();
        assert_eq!(d.bleed.len(), 1);
        assert_eq!(d.bleed[0].topic_id, "coa.cache_mem");
        assert_eq!(d.bleed[0].marks_bled, 6.0);
        assert_eq!(d.quadrants.len(), 1);
        assert_eq!(d.quadrants[0].quadrant, "SLOW_WRONG");
        assert_eq!(d.calibration.len(), 1);
        assert_eq!(d.calibration[0].confidence, "GUESS");
        assert_eq!(d.calibration[0].false_mastery_hits, 0);
        // 7d detox sees none of the bleed at since_7d - 1 and none of the skipped rows.
        assert_eq!(d.recommended_detox, DetoxPrescription::SpeedLadder);

        let ga_roi = d.top_roi.iter().find(|r| r.topic_id == "ga.quant").unwrap();
        let os_roi = d
            .top_roi
            .iter()
            .find(|r| r.topic_id == "os.scheduling")
            .unwrap();
        assert_eq!(ga_roi.mastery, 1.0, "since_30d is inclusive");
        assert_eq!(os_roi.mastery, 0.0, "since_30d - 1 is exclusive");

        // Verify since_14d - 1 is excluded from bleed/quadrants/calibration.
        assert!(query_bleed(conn, since_7d).unwrap().is_empty());
        assert!(query_bleed(conn, since_14d).unwrap().len() == 1);
        assert!(query_quadrants(conn, since_7d).unwrap().is_empty());
        assert!(query_calibration(conn, since_7d).unwrap().is_empty());

        // Edge windows: window_days = 0 and huge window_days / tiny now_ms must not overflow.
        let d_zero = build_dashboard(conn, now, 0).unwrap();
        assert!(d_zero.bleed.is_empty());
        let d_edge = build_dashboard(conn, 100, u32::MAX).unwrap();
        assert_eq!(d_edge.bleed.len(), 1);
    }

    #[test]
    fn bleed_quadrants_and_calibration_edge_cases() {
        let (engine, _dir) = fixture_db("edges");
        let conn = &engine.conn;
        let now = 1_766_000_000_000;

        // Equal rounded marks_bled (0.67) must tie-break by topic_id ASC.
        // Zero score_delta is excluded; non-GUESS negatives do not increment reckless_guesses.
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "os.scheduling",
                q_type: "MCQ",
                score_delta: -1.0 / 3.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "FIFTY",
                error_tag: None,
                fsrs_rating: 1,
                elapsed_ms: 110_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "os.scheduling",
                q_type: "MCQ",
                score_delta: -1.0 / 3.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "GUESS",
                error_tag: None,
                fsrs_rating: 1,
                elapsed_ms: 110_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "coa.cache_mem",
                q_type: "MCQ",
                score_delta: -2.0 / 3.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 1,
                elapsed_ms: 182_000,
                expected_ms: 165_000,
                attempted_at_ms: now,
            },
        );
        // 2 more attempts on coa -> n=3, speed_ratio = 1.1030 (displays 1.1, classifies > 1.10).
        for _ in 0..2 {
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "coa.cache_mem",
                    q_type: "NAT",
                    score_delta: 2.0,
                    is_correct: 1,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: None,
                    fsrs_rating: 3,
                    elapsed_ms: 182_000,
                    expected_ms: 165_000,
                    attempted_at_ms: now,
                },
            );
        }
        // Zero score_delta attempt + 10-attempt exact 0.70/1.10 boundary on ga.quant (with expected_ms=0 test on os).
        insert_seed(
            conn,
            SeedAttempt {
                topic_id: "os.scheduling",
                q_type: "NAT",
                score_delta: 0.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "FIFTY",
                error_tag: None,
                fsrs_rating: 1,
                elapsed_ms: 110_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        for i in 0..10 {
            let correct = i64::from(i < 7);
            insert_seed(
                conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: if correct == 1 { 2.0 } else { 0.0 },
                    is_correct: correct,
                    is_skipped: 0,
                    confidence: if i == 9 { "GUESS" } else { "FIFTY" },
                    error_tag: None,
                    fsrs_rating: if correct == 1 { 3 } else { 1 },
                    elapsed_ms: 110_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }

        let bleed = query_bleed(conn, now - MS_PER_DAY_MS).unwrap();
        assert_eq!(bleed.len(), 2);
        assert_eq!(bleed[0].topic_id, "coa.cache_mem");
        assert_eq!(bleed[0].marks_bled, 0.67);
        assert_eq!(bleed[0].neg_mistakes, 1);
        assert_eq!(bleed[0].reckless_guesses, 0);
        assert_eq!(bleed[1].topic_id, "os.scheduling");
        assert_eq!(bleed[1].marks_bled, 0.67);
        assert_eq!(bleed[1].neg_mistakes, 2);
        assert_eq!(bleed[1].reckless_guesses, 1);

        let quads = query_quadrants(conn, now - MS_PER_DAY_MS).unwrap();
        let coa = quads
            .iter()
            .find(|r| r.topic_id == "coa.cache_mem")
            .unwrap();
        assert_eq!(coa.speed_ratio, 1.1);
        // Unrounded 182_000/165_000 = 1.1030 > 1.10 -> SLOW_WRONG (acc 66.7 < 70).
        assert_eq!(coa.quadrant, "SLOW_WRONG");
        let ga = quads.iter().find(|r| r.topic_id == "ga.quant").unwrap();
        assert_eq!(ga.accuracy_pct, 70.0);
        assert_eq!(ga.speed_ratio, 1.1);
        assert_eq!(ga.quadrant, "FAST_RIGHT");

        // n=2 excluded, expected_ms=0 falls back to speed_ratio=1.0 once n=3.
        let (e2, _d2) = fixture_db("quad_n2_zero");
        for _ in 0..2 {
            insert_seed(
                &e2.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: 2.0,
                    is_correct: 1,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: None,
                    fsrs_rating: 3,
                    elapsed_ms: 999_999,
                    expected_ms: 0,
                    attempted_at_ms: now,
                },
            );
        }
        assert!(
            query_quadrants(&e2.conn, now - MS_PER_DAY_MS)
                .unwrap()
                .is_empty()
        );
        insert_seed(
            &e2.conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "NAT",
                score_delta: 2.0,
                is_correct: 1,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 3,
                elapsed_ms: 999_999,
                expected_ms: 0,
                attempted_at_ms: now,
            },
        );
        let q2 = query_quadrants(&e2.conn, now - MS_PER_DAY_MS).unwrap();
        assert_eq!(q2.len(), 1);
        assert_eq!(q2[0].speed_ratio, 1.0);
        assert_eq!(q2[0].quadrant, "FAST_RIGHT");

        // Calibration rows sorted alphabetically: FIFTY, GUESS, SURE.
        let cal = query_calibration(conn, now - MS_PER_DAY_MS).unwrap();
        let keys: Vec<&str> = cal.iter().map(|r| r.confidence.as_str()).collect();
        assert_eq!(keys, vec!["FIFTY", "GUESS", "SURE"]);
        assert_eq!(cal[0].false_mastery_hits, 0);
        assert_eq!(cal[1].false_mastery_hits, 0);
        assert_eq!(cal[2].false_mastery_hits, 1);
        assert_eq!(cal[2].total, 3);
    }

    #[test]
    fn roi_lucky_guess_zero_mins_raw_tie_break_and_limits() {
        let dir = TempDirGuard::new("roi_edges");
        let content = dir.path().join("content.db");
        let user = dir.path().join("user.db");
        let c = StorageEngine::create_content_db(&content, "test_roi", "test", 0).unwrap();
        c.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES ('t.zero_mins','coa','Zero mins',2.0,0,0),
                    ('t.zero_wt','coa','Zero wt',0.0,30,0),
                    ('t.depr','cn','Depr',5.0,30,1),
                    ('t.a','os','Tie A',1.0001,60,0),
                    ('t.z','os','Tie Z',1.0004,60,0),
                    ('t.lucky','ga','Lucky',4.0,60,0)",
            [],
        )
        .unwrap();
        drop(c);
        let engine = StorageEngine::open(&user, &content, "dev_test".into()).unwrap();
        let now = 1_766_000_000_000;

        // Lucky guess (is_correct=1, fsrs_rating=1) must NOT inflate mastery.
        for _ in 0..3 {
            insert_seed(
                &engine.conn,
                SeedAttempt {
                    topic_id: "t.lucky",
                    q_type: "MCQ",
                    score_delta: 2.0,
                    is_correct: 1,
                    is_skipped: 0,
                    confidence: "GUESS",
                    error_tag: None,
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }

        let roi_all = query_roi(&engine.conn, now - 30 * MS_PER_DAY_MS, 100).unwrap();
        let ids: Vec<&str> = roi_all.iter().map(|r| r.topic_id.as_str()).collect();
        // Both t.z and t.a round to 1.000, but unrounded t.z (1.0004) > t.a (1.0001).
        assert_eq!(ids, vec!["t.lucky", "t.z", "t.a", "t.zero_mins"]);
        assert_eq!(roi_all[0].mastery, 0.0);
        assert_eq!(roi_all[0].roi_marks_per_hr, 4.0);
        assert_eq!(roi_all[1].roi_marks_per_hr, 1.0);
        assert_eq!(roi_all[2].roi_marks_per_hr, 1.0);
        assert_eq!(roi_all[3].roi_marks_per_hr, 0.0);

        assert!(
            query_roi(&engine.conn, now - 30 * MS_PER_DAY_MS, 0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            query_roi(&engine.conn, now - 30 * MS_PER_DAY_MS, 2)
                .unwrap()
                .len(),
            2
        );

        // One real Sure right lowers mastery-weighted ROI from 4.0 to 3.0 (1/4 = 0.25).
        insert_seed(
            &engine.conn,
            SeedAttempt {
                topic_id: "t.lucky",
                q_type: "MCQ",
                score_delta: 2.0,
                is_correct: 1,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: None,
                fsrs_rating: 3,
                elapsed_ms: 60_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        let roi_after = query_roi(&engine.conn, now - 30 * MS_PER_DAY_MS, 1).unwrap();
        assert_eq!(roi_after[0].mastery, 0.25);
        assert_eq!(roi_after[0].roi_marks_per_hr, 3.0);
    }

    #[test]
    fn detox_priority_thresholds_and_serde() {
        let now = 1_766_000_000_000;
        let since = now - 7 * MS_PER_DAY_MS;

        // Priority: SkipDiscipline beats MsqDeconstructor + CalcSprint.
        let (e1, _d1) = fixture_db("detox_prio");
        for _ in 0..5 {
            insert_seed(
                &e1.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "MSQ",
                    score_delta: -2.0 / 3.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "GUESS",
                    error_tag: Some("SILLY_CALC"),
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e1.conn, since).unwrap().0,
            DetoxPrescription::SkipDiscipline
        );

        // Bleed 2.99 stays below 3.0; exact 9 * (-1/3) = 3.0 triggers SkipDiscipline.
        let (e2, _d2) = fixture_db("detox_bleed_boundary");
        insert_seed(
            &e2.conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "MCQ",
                score_delta: -2.99,
                is_correct: 0,
                is_skipped: 0,
                confidence: "GUESS",
                error_tag: None,
                fsrs_rating: 1,
                elapsed_ms: 60_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        assert_eq!(
            recommend_detox(&e2.conn, since).unwrap().0,
            DetoxPrescription::SpeedLadder
        );

        let (e3, _d3) = fixture_db("detox_bleed_exact");
        for _ in 0..9 {
            insert_seed(
                &e3.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "MCQ",
                    score_delta: -1.0 / 3.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "GUESS",
                    error_tag: None,
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e3.conn, since).unwrap().0,
            DetoxPrescription::SkipDiscipline
        );

        // MSQ: n=3 does not trigger; n=4 at 50% triggers; n=20 at 55% (11/20) does not trigger.
        let (e4, _d4) = fixture_db("detox_msq_boundary");
        for _ in 0..3 {
            insert_seed(
                &e4.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "MSQ",
                    score_delta: 0.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "FIFTY",
                    error_tag: None,
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e4.conn, since).unwrap().0,
            DetoxPrescription::SpeedLadder
        );
        insert_seed(
            &e4.conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "MSQ",
                score_delta: 0.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "FIFTY",
                error_tag: Some("SILLY_CALC"),
                fsrs_rating: 1,
                elapsed_ms: 60_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        assert_eq!(
            recommend_detox(&e4.conn, since).unwrap().0,
            DetoxPrescription::MsqDeconstructor
        );

        // MSQ beats CalcSprint when both hold (5 wrong MSQs tagged SILLY_CALC).
        insert_seed(
            &e4.conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "MSQ",
                score_delta: 0.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "FIFTY",
                error_tag: Some("SILLY_CALC"),
                fsrs_rating: 1,
                elapsed_ms: 60_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        assert_eq!(
            recommend_detox(&e4.conn, since).unwrap().0,
            DetoxPrescription::MsqDeconstructor
        );

        let (e5, _d5) = fixture_db("detox_msq_55");
        for i in 0..20 {
            let correct = i64::from(i < 11);
            insert_seed(
                &e5.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "MSQ",
                    score_delta: if correct == 1 { 2.0 } else { 0.0 },
                    is_correct: correct,
                    is_skipped: 0,
                    confidence: "FIFTY",
                    error_tag: None,
                    fsrs_rating: if correct == 1 { 2 } else { 1 },
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e5.conn, since).unwrap().0,
            DetoxPrescription::SpeedLadder
        );

        // CalcSprint: wrong_n=4 ignored; 1/5 (20%) ignored; 2/8 (25%) triggers; non-SILLY_CALC ignored.
        let (e6, _d6) = fixture_db("detox_calc_boundary");
        for i in 0..4 {
            insert_seed(
                &e6.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: 0.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: Some(if i == 0 { "SILLY_CALC" } else { "CONCEPT_GAP" }),
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e6.conn, since).unwrap().0,
            DetoxPrescription::SpeedLadder
        );
        // 5th wrong (non-calc) -> 1/5 = 20% < 25%.
        insert_seed(
            &e6.conn,
            SeedAttempt {
                topic_id: "ga.quant",
                q_type: "NAT",
                score_delta: 0.0,
                is_correct: 0,
                is_skipped: 0,
                confidence: "SURE",
                error_tag: Some("MISREAD"),
                fsrs_rating: 1,
                elapsed_ms: 60_000,
                expected_ms: 100_000,
                attempted_at_ms: now,
            },
        );
        assert_eq!(
            recommend_detox(&e6.conn, since).unwrap().0,
            DetoxPrescription::SpeedLadder
        );
        // Add 2 non-calc + 1 calc -> 2/8 = 25% exact triggers.
        for tag in ["MISREAD", "FORGOT_FORMULA", "SILLY_CALC"] {
            insert_seed(
                &e6.conn,
                SeedAttempt {
                    topic_id: "ga.quant",
                    q_type: "NAT",
                    score_delta: 0.0,
                    is_correct: 0,
                    is_skipped: 0,
                    confidence: "SURE",
                    error_tag: Some(tag),
                    fsrs_rating: 1,
                    elapsed_ms: 60_000,
                    expected_ms: 100_000,
                    attempted_at_ms: now,
                },
            );
        }
        assert_eq!(
            recommend_detox(&e6.conn, since).unwrap().0,
            DetoxPrescription::CalcSprint
        );

        // DetoxPrescription::as_str and DiagnosticDashboard serde round-trip with PartialEq.
        for (p, s) in [
            (DetoxPrescription::SkipDiscipline, "SKIP_DISCIPLINE"),
            (DetoxPrescription::MsqDeconstructor, "MSQ_DECONSTRUCTOR"),
            (DetoxPrescription::CalcSprint, "CALC_SPRINT"),
            (DetoxPrescription::SpeedLadder, "SPEED_LADDER"),
        ] {
            assert_eq!(p.as_str(), s);
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<DetoxPrescription>(&json).unwrap(), p);
        }
        let d = build_dashboard(&e6.conn, now, 14).unwrap();
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(
            serde_json::from_str::<DiagnosticDashboard>(&json).unwrap(),
            d
        );
    }
}
