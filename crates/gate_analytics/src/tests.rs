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
    let (mut engine, _dir) = fixture_db("diagnostics");
    let now = 1_766_000_000_000;

    // 2 wrong MCQ guesses on coa (-2/3 each) + 1 correct + 3 fast-wrong os
    for _ in 0..2 {
        insert_seed(
            &engine.conn,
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
        &engine.conn,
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
            &engine.conn,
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
            &engine.conn,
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

    let dash_14 = build_dashboard(&mut engine.conn, now, 14).unwrap();
    let bleed = &dash_14.bleed;
    assert_eq!(bleed[0].topic_id, "os.scheduling"); // 3 x 0.6667 = 2.0
    let coa_bleed = bleed
        .iter()
        .find(|r| r.topic_id == "coa.cache_mem")
        .unwrap();
    assert_eq!(coa_bleed.neg_mistakes, 2);
    assert!((coa_bleed.marks_bled - 1.33).abs() < 1e-9);
    assert_eq!(coa_bleed.reckless_guesses, 2);

    let cal = &dash_14.calibration;
    let sure = cal.iter().find(|r| r.confidence == "SURE").unwrap();
    assert_eq!(sure.total, 4);
    assert_eq!(sure.false_mastery_hits, 3);
    assert_eq!(sure.actual_acc_pct, 25.0);

    let quads = &dash_14.quadrants;
    assert_eq!(quads.len(), 3);
    assert_eq!(quads[0].quadrant, "FAST_WRONG");
    let ga_quad = quads.iter().find(|r| r.topic_id == "ga.quant").unwrap();
    assert_eq!(ga_quad.quadrant, "FAST_RIGHT");

    let roi = query_roi(&mut engine.conn, now, 10).unwrap();
    assert_eq!(roi.len(), 3, "deprecated topic excluded");
    // os.scheduling has 0 real correct attempts -> mastery 0.0 (highest ROI).
    assert_eq!(roi[0].topic_id, "os.scheduling");
    assert_eq!(roi[0].mastery, 0.0);
    assert!(roi[1..].iter().all(|r| r.mastery > 0.0 && r.mastery <= 1.0));

    assert_eq!(dash_14.recommended_detox, DetoxPrescription::SkipDiscipline);

    // Fresh window with MSQ failures -> MsqDeconstructor
    let (mut e2, _d2) = fixture_db("msq_detox");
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
        build_dashboard(&mut e2.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::MsqDeconstructor
    );

    // Fresh window with calculation slips -> CalcSprint
    let (mut e3, _d3) = fixture_db("calc_detox");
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
        build_dashboard(&mut e3.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::CalcSprint
    );

    // Empty window -> SpeedLadder
    let (mut e4, _d4) = fixture_db("speed_detox");
    assert_eq!(
        build_dashboard(&mut e4.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::SpeedLadder
    );
}

#[test]
fn window_cutoffs_and_skipped_exclusion() {
    let (mut engine, _dir) = fixture_db("windows_and_skipped");
    let now = 1_766_000_000_000;
    let since_7d = now - 7 * MS_PER_DAY_MS;
    let since_30d = now - 30 * MS_PER_DAY_MS;

    // Just before 7d cutoff: included in 14d dashboard bleed/quad/cal and 30d ROI, excluded from 7d detox.
    for _ in 0..3 {
        insert_seed(
            &engine.conn,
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
        &engine.conn,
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
        &engine.conn,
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
            &engine.conn,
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

    let d = build_dashboard(&mut engine.conn, now, 14).unwrap();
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
    // Smooth FSRS-7 decay replaces the old day-30 cliff (1ms difference stays continuous).
    assert!(ga_roi.mastery > 0.0 && os_roi.mastery > 0.0);
    assert!((ga_roi.mastery - os_roi.mastery).abs() < 1e-3);

    // Verify since_14d - 1 is excluded from bleed/quadrants/calibration in 7d dashboard, included in 14d.
    let d7 = build_dashboard(&mut engine.conn, now, 7).unwrap();
    assert!(d7.bleed.is_empty());
    assert_eq!(d.bleed.len(), 1);
    assert!(d7.quadrants.is_empty());
    assert!(d7.calibration.is_empty());

    // Edge windows: window_days = 0 and huge window_days / tiny now_ms must not overflow.
    let d_zero = build_dashboard(&mut engine.conn, now, 0).unwrap();
    assert!(d_zero.bleed.is_empty());
    let d_edge = build_dashboard(&mut engine.conn, 100, u32::MAX).unwrap();
    assert_eq!(d_edge.bleed.len(), 1);
}

#[test]
fn bleed_quadrants_and_calibration_edge_cases() {
    let (mut engine, _dir) = fixture_db("edges");
    let now = 1_766_000_000_000;

    // Equal rounded marks_bled (0.67) must tie-break by topic_id ASC.
    // Zero score_delta is excluded; non-GUESS negatives do not increment reckless_guesses.
    insert_seed(
        &engine.conn,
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
        &engine.conn,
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
        &engine.conn,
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
            &engine.conn,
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
        &engine.conn,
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
            &engine.conn,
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

    let d_edges = build_dashboard(&mut engine.conn, now, 1).unwrap();
    let bleed = &d_edges.bleed;
    assert_eq!(bleed.len(), 2);
    assert_eq!(bleed[0].topic_id, "coa.cache_mem");
    assert_eq!(bleed[0].marks_bled, 0.67);
    assert_eq!(bleed[0].neg_mistakes, 1);
    assert_eq!(bleed[0].reckless_guesses, 0);
    assert_eq!(bleed[1].topic_id, "os.scheduling");
    assert_eq!(bleed[1].marks_bled, 0.67);
    assert_eq!(bleed[1].neg_mistakes, 2);
    assert_eq!(bleed[1].reckless_guesses, 1);

    let quads = &d_edges.quadrants;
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
    let (mut e2, _d2) = fixture_db("quad_n2_zero");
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
        build_dashboard(&mut e2.conn, now, 1)
            .unwrap()
            .quadrants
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
    let q2 = build_dashboard(&mut e2.conn, now, 1).unwrap().quadrants;
    assert_eq!(q2.len(), 1);
    assert_eq!(q2[0].speed_ratio, 1.0);
    assert_eq!(q2[0].quadrant, "FAST_RIGHT");

    // Calibration rows sorted alphabetically: FIFTY, GUESS, SURE.
    let cal = &d_edges.calibration;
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
    let mut engine = StorageEngine::open(&user, &content, "dev_test".into()).unwrap();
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

    let roi_all = query_roi(&mut engine.conn, now, 100).unwrap();
    let ids: Vec<&str> = roi_all.iter().map(|r| r.topic_id.as_str()).collect();
    // Both t.z and t.a round to 1.000, but unrounded t.z (1.0004) > t.a (1.0001).
    assert_eq!(ids, vec!["t.lucky", "t.z", "t.a", "t.zero_mins"]);
    assert_eq!(roi_all[0].mastery, 0.0);
    assert_eq!(roi_all[0].roi_marks_per_hr, 4.0);
    assert_eq!(roi_all[1].roi_marks_per_hr, 1.0);
    assert_eq!(roi_all[2].roi_marks_per_hr, 1.0);
    assert_eq!(roi_all[3].roi_marks_per_hr, 0.0);

    assert!(query_roi(&mut engine.conn, now, 0).unwrap().is_empty());
    assert_eq!(query_roi(&mut engine.conn, now, 2).unwrap().len(), 2);

    // One real Sure right raises FSRS-7 topic recall above 0.0 and lowers ROI below 4.0.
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
            attempted_at_ms: now + 1000,
        },
    );
    let roi_after = query_roi(&mut engine.conn, now + 1000, 100).unwrap();
    let lucky_row = roi_after.iter().find(|r| r.topic_id == "t.lucky").unwrap();
    assert!(lucky_row.mastery > 0.0);
    assert!(lucky_row.roi_marks_per_hr < 4.0);
}

#[test]
fn detox_priority_thresholds_and_serde() {
    let now = 1_766_000_000_000;

    // Priority: SkipDiscipline beats MsqDeconstructor + CalcSprint.
    let (mut e1, _d1) = fixture_db("detox_prio");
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
        build_dashboard(&mut e1.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::SkipDiscipline
    );

    // Bleed 2.99 stays below 3.0; exact 9 * (-1/3) = 3.0 triggers SkipDiscipline.
    let (mut e2, _d2) = fixture_db("detox_bleed_boundary");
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
        build_dashboard(&mut e2.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::SpeedLadder
    );

    let (mut e3, _d3) = fixture_db("detox_bleed_exact");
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
        build_dashboard(&mut e3.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::SkipDiscipline
    );

    // MSQ: n=3 does not trigger; n=4 at 50% triggers; n=20 at 55% (11/20) does not trigger.
    let (mut e4, _d4) = fixture_db("detox_msq_boundary");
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
        build_dashboard(&mut e4.conn, now, 7)
            .unwrap()
            .recommended_detox,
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
        build_dashboard(&mut e4.conn, now, 7)
            .unwrap()
            .recommended_detox,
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
        build_dashboard(&mut e4.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::MsqDeconstructor
    );

    let (mut e5, _d5) = fixture_db("detox_msq_55");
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
        build_dashboard(&mut e5.conn, now, 7)
            .unwrap()
            .recommended_detox,
        DetoxPrescription::SpeedLadder
    );

    // CalcSprint: wrong_n=4 ignored; 1/5 (20%) ignored; 2/8 (25%) triggers; non-SILLY_CALC ignored.
    let (mut e6, _d6) = fixture_db("detox_calc_boundary");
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
        build_dashboard(&mut e6.conn, now, 7)
            .unwrap()
            .recommended_detox,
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
        build_dashboard(&mut e6.conn, now, 7)
            .unwrap()
            .recommended_detox,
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
        build_dashboard(&mut e6.conn, now, 7)
            .unwrap()
            .recommended_detox,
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
    let d = build_dashboard(&mut e6.conn, now, 14).unwrap();
    let json = serde_json::to_string(&d).unwrap();
    assert_eq!(
        serde_json::from_str::<DiagnosticDashboard>(&json).unwrap(),
        d
    );
}
