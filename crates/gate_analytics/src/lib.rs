//! Deterministic, indexed diagnostic SQL views and detox prescriptions.
//!
//! All timestamps are milliseconds. Every query has a deterministic ORDER BY
//! tie-breaker; no `ORDER BY RANDOM()`.

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

const MS_PER_DAY: i64 = 86_400_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BleedRow {
    pub topic_id: String,
    pub neg_mistakes: u32,
    pub marks_bled: f64,
    pub reckless_guesses: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuadrantRow {
    pub topic_id: String,
    pub attempts_n: u32,
    pub accuracy_pct: f64,
    pub speed_ratio: f64,
    pub quadrant: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationRow {
    pub confidence: String,
    pub total: u32,
    pub actual_acc_pct: f64,
    pub false_mastery_hits: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoiRow {
    pub topic_id: String,
    pub domain: String,
    pub cs_weight: f64,
    pub mastery: f64,
    pub roi_marks_per_hr: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DetoxPrescription {
    SkipDiscipline,
    MsqDeconstructor,
    CalcSprint,
    SpeedLadder,
}

impl DetoxPrescription {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SkipDiscipline => "SKIP_DISCIPLINE",
            Self::MsqDeconstructor => "MSQ_DECONSTRUCTOR",
            Self::CalcSprint => "CALC_SPRINT",
            Self::SpeedLadder => "SPEED_LADDER",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticDashboard {
    pub bleed: Vec<BleedRow>,
    pub quadrants: Vec<QuadrantRow>,
    pub calibration: Vec<CalibrationRow>,
    pub top_roi: Vec<RoiRow>,
    pub recommended_detox: DetoxPrescription,
    pub detox_reason: String,
}

/// Negative-marking bleed per topic over a rolling window.
pub fn query_bleed(conn: &Connection, since_ms: i64) -> Result<Vec<BleedRow>> {
    let mut stmt = conn.prepare(
        "SELECT
            topic_id,
            COUNT(*) FILTER (WHERE score_delta < 0) AS neg_mistakes,
            ROUND(ABS(SUM(CASE WHEN score_delta < 0 THEN score_delta ELSE 0 END)), 2) AS marks_bled,
            COUNT(*) FILTER (WHERE score_delta < 0 AND confidence = 'GUESS') AS reckless_guesses
         FROM attempts
         WHERE attempted_at_ms >= ?1
         GROUP BY topic_id
         HAVING marks_bled > 0
         ORDER BY marks_bled DESC, topic_id ASC",
    )?;
    let rows = stmt
        .query_map(params![since_ms], |r| {
            Ok(BleedRow {
                topic_id: r.get(0)?,
                neg_mistakes: r.get::<_, i64>(1)? as u32,
                marks_bled: r.get(2)?,
                reckless_guesses: r.get::<_, i64>(3)? as u32,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Speed x Accuracy quadrants per topic (min 3 non-skipped attempts).
pub fn query_quadrants(conn: &Connection, since_ms: i64) -> Result<Vec<QuadrantRow>> {
    let mut stmt = conn.prepare(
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
                attempts_n: r.get::<_, i64>(1)? as u32,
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
    let mut stmt = conn.prepare(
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
                total: r.get::<_, i64>(1)? as u32,
                actual_acc_pct: r.get(2)?,
                false_mastery_hits: r.get::<_, i64>(3)? as u32,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Expected recoverable marks per study hour (same formula as gate_scheduler's ROI bucket).
pub fn query_roi(conn: &Connection, since_30d_ms: i64, limit: u32) -> Result<Vec<RoiRow>> {
    let mut stmt = conn.prepare(
        "WITH topic_mastery AS (
            SELECT topic_id, AVG(is_correct) AS recent_acc
            FROM attempts
            WHERE attempted_at_ms >= ?1 AND is_skipped = 0
            GROUP BY topic_id
         )
         SELECT t.id, t.domain, t.cs_weight, COALESCE(m.recent_acc, 0.0) AS mastery,
                ROUND((t.cs_weight * (1.0 - COALESCE(m.recent_acc, 0.0))) / (t.est_study_mins / 60.0), 3) AS roi
         FROM content.topics t
         LEFT JOIN topic_mastery m ON m.topic_id = t.id
         WHERE t.deprecated_2027 = 0 AND t.cs_weight > 0
         ORDER BY roi DESC, t.id ASC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![since_30d_ms, limit as i64], |r| {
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

/// Picks the single highest-impact detox drill over a rolling 7-day window.
pub fn recommend_detox(conn: &Connection, since_7d_ms: i64) -> Result<(DetoxPrescription, String)> {
    let total_bleed: f64 = conn.query_row(
        "SELECT COALESCE(ABS(SUM(CASE WHEN score_delta < 0 THEN score_delta ELSE 0 END)), 0.0)
         FROM attempts WHERE attempted_at_ms >= ?1",
        params![since_7d_ms],
        |r| r.get(0),
    )?;
    if total_bleed >= 3.0 {
        return Ok((
            DetoxPrescription::SkipDiscipline,
            format!("Lost {total_bleed:.2} marks to negative marking in the last 7 days."),
        ));
    }

    let (msq_n, msq_acc): (i64, f64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(AVG(is_correct), 1.0)
         FROM attempts WHERE q_type = 'MSQ' AND is_skipped = 0 AND attempted_at_ms >= ?1",
        params![since_7d_ms],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if msq_n >= 4 && msq_acc < 0.55 {
        return Ok((
            DetoxPrescription::MsqDeconstructor,
            format!(
                "MSQ accuracy is {:.0}% ({msq_n} attempts). Drilling statement decomposition.",
                msq_acc * 100.0
            ),
        ));
    }

    let (wrong_n, calc_errs): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(CASE WHEN error_tag = 'SILLY_CALC' THEN 1 ELSE 0 END), 0)
         FROM attempts WHERE is_correct = 0 AND is_skipped = 0 AND attempted_at_ms >= ?1",
        params![since_7d_ms],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if wrong_n >= 5 && calc_errs * 4 >= wrong_n {
        return Ok((
            DetoxPrescription::CalcSprint,
            format!(
                "{calc_errs}/{wrong_n} recent mistakes were calculation slips. Drilling NAT precision."
            ),
        ));
    }

    Ok((
        DetoxPrescription::SpeedLadder,
        "No acute bleed or trap alert; optimizing solve speed on familiar topics.".into(),
    ))
}

pub fn build_dashboard(
    conn: &Connection,
    now_ms: i64,
    window_days: u32,
) -> Result<DiagnosticDashboard> {
    let since_ms = now_ms - i64::from(window_days) * MS_PER_DAY;
    let since_7d_ms = now_ms - 7 * MS_PER_DAY;
    let since_30d_ms = now_ms - 30 * MS_PER_DAY;
    let (recommended_detox, detox_reason) = recommend_detox(conn, since_7d_ms)?;
    Ok(DiagnosticDashboard {
        bleed: query_bleed(conn, since_ms)?,
        quadrants: query_quadrants(conn, since_ms)?,
        calibration: query_calibration(conn, since_ms)?,
        top_roi: query_roi(conn, since_30d_ms, 10)?,
        recommended_detox,
        detox_reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_storage::StorageEngine;
    use std::path::{Path, PathBuf};

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("grater_t5_{name}_{}", ulid::Ulid::new()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_db(name: &str) -> (StorageEngine, TempDirGuard) {
        let dir = TempDirGuard::new(name);
        let content = dir.path().join("content.db");
        let user = dir.path().join("user.db");
        let conn = StorageEngine::create_content_db(&content).unwrap();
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

    #[allow(clippy::too_many_arguments)]
    fn insert_attempt(
        conn: &Connection,
        topic_id: &str,
        q_type: &str,
        score_delta: f64,
        is_correct: i64,
        confidence: &str,
        error_tag: Option<&str>,
        elapsed_ms: i64,
        expected_ms: i64,
    ) {
        conn.execute(
            "INSERT INTO attempts (
                attempt_id, item_id, topic_id, q_type, marks, score_delta,
                is_correct, is_skipped, elapsed_ms, expected_ms, confidence,
                error_tag, fsrs_rating, attempted_at_ms
             ) VALUES (?1,?2,?3,?4,2,?5,?6,0,?7,?8,?9,?10,3,1766000000000)",
            params![
                ulid::Ulid::new().to_string(),
                ulid::Ulid::new().to_string(),
                topic_id,
                q_type,
                score_delta,
                is_correct,
                elapsed_ms,
                expected_ms,
                confidence,
                error_tag
            ],
        )
        .unwrap();
    }

    #[test]
    fn diagnostics_and_all_detox_branches() {
        let (engine, _dir) = fixture_db("diagnostics");
        let conn = &engine.conn;
        let now = 1_766_000_000_000;
        let since = now - 14 * MS_PER_DAY;

        // 2 wrong MCQ guesses on coa (-2/3 each) + 1 correct + 3 fast-wrong os
        insert_attempt(
            conn,
            "coa.cache_mem",
            "MCQ",
            -0.6667,
            0,
            "GUESS",
            None,
            60_000,
            165_000,
        );
        insert_attempt(
            conn,
            "coa.cache_mem",
            "MCQ",
            -0.6667,
            0,
            "GUESS",
            None,
            60_000,
            165_000,
        );
        insert_attempt(
            conn,
            "coa.cache_mem",
            "MCQ",
            2.0,
            1,
            "SURE",
            None,
            100_000,
            165_000,
        );
        for _ in 0..3 {
            insert_attempt(
                conn,
                "os.scheduling",
                "MCQ",
                -0.6667,
                0,
                "SURE",
                Some("SILLY_CALC"),
                50_000,
                165_000,
            );
        }
        for _ in 0..3 {
            insert_attempt(
                conn, "ga.quant", "NAT", 2.0, 1, "FIFTY", None, 100_000, 165_000,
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

        let roi = query_roi(conn, now - 30 * MS_PER_DAY, 10).unwrap();
        assert_eq!(roi.len(), 3, "deprecated topic excluded");
        // os.scheduling has mastery 0 and 1.5m/40min -> ROI 2.25 > coa's 2.0
        assert_eq!(roi[0].topic_id, "os.scheduling");

        assert_eq!(
            recommend_detox(conn, now - 7 * MS_PER_DAY).unwrap().0,
            DetoxPrescription::SkipDiscipline
        );

        // Fresh window with MSQ failures -> MsqDeconstructor
        let (e2, _d2) = fixture_db("msq_detox");
        for _ in 0..4 {
            insert_attempt(
                &e2.conn, "ga.quant", "MSQ", 0.0, 0, "FIFTY", None, 90_000, 165_000,
            );
        }
        assert_eq!(
            recommend_detox(&e2.conn, now - 7 * MS_PER_DAY).unwrap().0,
            DetoxPrescription::MsqDeconstructor
        );

        // Fresh window with calculation slips -> CalcSprint
        let (e3, _d3) = fixture_db("calc_detox");
        for _ in 0..5 {
            insert_attempt(
                &e3.conn,
                "ga.quant",
                "NAT",
                0.0,
                0,
                "SURE",
                Some("SILLY_CALC"),
                90_000,
                165_000,
            );
        }
        assert_eq!(
            recommend_detox(&e3.conn, now - 7 * MS_PER_DAY).unwrap().0,
            DetoxPrescription::CalcSprint
        );

        // Empty window -> SpeedLadder
        let (e4, _d4) = fixture_db("speed_detox");
        assert_eq!(
            recommend_detox(&e4.conn, now - 7 * MS_PER_DAY).unwrap().0,
            DetoxPrescription::SpeedLadder
        );
    }

    #[test]
    fn full_corpus_dashboard_is_deterministic() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let content = root.join("out/content.db");
        if !content.is_file() {
            return;
        }
        let dir = TempDirGuard::new("full_dashboard");
        let engine =
            StorageEngine::open(&dir.path().join("user.db"), &content, "dev_test".into()).unwrap();
        let now = 1_766_000_000_000;
        insert_attempt(
            &engine.conn,
            "coa.cache_mem",
            "MCQ",
            -0.6667,
            0,
            "GUESS",
            None,
            80_000,
            165_000,
        );

        let d1 = build_dashboard(&engine.conn, now, 14).unwrap();
        let d2 = build_dashboard(&engine.conn, now, 14).unwrap();
        assert_eq!(
            serde_json::to_string(&d1).unwrap(),
            serde_json::to_string(&d2).unwrap()
        );
        assert_eq!(d1.top_roi.len(), 10);
        assert_eq!(d1.bleed.len(), 1);
    }
}
