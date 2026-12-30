use super::*;
use fsrs::FSRS;
use gate_domain::{
    AnswerSpec, ConfidenceLevel, DetoxPrescription, ErrorCategory, MS_PER_DAY_MS, QuestionType,
    SyncEventPayload,
};
use gate_storage::StorageEngine;
use gate_test_support::TempDirGuard;
use rusqlite::params;
use std::collections::{HashMap, HashSet};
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
    // Topic-level FSRS-7 finite-horizon MEMS eliminated sensitivity to countdown
    // retention ratchets; constant 0.90 tied [0.88..0.92] and [0.88..0.94] identically
    // across 20 seeds while avoiding final-week churn.
    for d in [-5, 0, 1, 6, 7, 21, 22, 60, 61, 90] {
        assert_eq!(target_retention(d), 0.90, "days_to_exam={d}");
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
    let exam = now + 10 * MS_PER_DAY_MS; // 10 days out -> const 0.90 target, clamp cap 4d
    assert_eq!(target_retention(10), 0.90);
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
            exam_ms: Some(exam),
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
            exam_ms: Some(exam),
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
                exam_ms: Some(exam),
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

    let p1 = build_daily_plan(&mut engine.conn, &fsrs, 60, now, Some(exam)).unwrap();
    let p2 = build_daily_plan(&mut engine.conn, &fsrs, 60, now, Some(exam)).unwrap();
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
                exam_ms: Some(exam),
            },
        )
        .unwrap();
        engine
            .record_event(now + i as i64 * 1000, &payload)
            .unwrap();
    }

    let plan = build_daily_plan(&mut engine.conn, &fsrs, 60, now + 10_000, Some(exam)).unwrap();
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

    let mut engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
    let fsrs = FSRS::default();
    let now = 1_766_000_000_000;
    let err = build_daily_plan(
        &mut engine.conn,
        &fsrs,
        30,
        now,
        Some(now + 30 * MS_PER_DAY_MS),
    )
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
    let base_plan = build_daily_plan(&mut engine.conn, &fsrs, 30, now, Some(exam)).unwrap();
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
    let boosted_plan = build_daily_plan(&mut engine.conn, &fsrs, 30, now, Some(exam)).unwrap();
    let boosted_roi: Vec<_> = boosted_plan
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::RoiFrontier)
        .collect();
    assert_eq!(boosted_roi[0].topic_id, "os.sync");
    assert!(boosted_roi[0].rationale.contains("Focus boost"));
}

#[test]
fn false_mastery_graduation_and_skip_floor() {
    let dir = gate_test_support::TempDirGuard::new("fm_grad");
    let content_path = dir.path().join("content.db");
    let user_path = dir.path().join("user.db");
    let cconn =
        StorageEngine::create_content_db(&content_path, "fm-grad", "test", 1_766_000_000_000)
            .unwrap();
    cconn
        .execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES ('os.mem','os','Mem',10.0,60,0)",
            [],
        )
        .unwrap();
    cconn
        .execute(
            "INSERT INTO questions
                (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                 answer_json, answer_source, gradeable, deprecated_2027,
                 prompt_ast, solution_ast, source_label)
             VALUES ('q1','os.mem','MCQ',2,-0.6667,120,3,2026,'{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]','q1'),
                    ('q2','os.mem','MCQ',2,-0.6667,120,3,2026,'{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]','q2')",
            [],
        )
        .unwrap();
    drop(cconn);

    let mut engine = StorageEngine::open(&user_path, &content_path, "dev_fm".into()).unwrap();
    let fsrs = FSRS::default();
    let now = 1_766_000_000_000;
    let exam = now + 20 * MS_PER_DAY_MS;

    // 1. Skipped MCQ outside final 10 days gets 2.0d floor.
    let (vs, ps) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q2",
            response: &UserResponse::Skipped,
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 5_000,
            now_ms: now,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    assert_eq!(vs.fsrs_rating, 1);
    assert!(
        vs.next_interval_days >= 2.0,
        "got {}",
        vs.next_interval_days
    );
    engine.record_event(now, &ps).unwrap();

    // 2. Wrong + SURE triggers false-mastery rescue in Bucket 1.
    let (v0, p0) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q1",
            response: &UserResponse::Mcq { idx: 0 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 60_000,
            now_ms: now + 1000,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    assert!(v0.false_mastery);
    engine.record_event(now + 1000, &p0).unwrap();

    let plan1 = build_daily_plan(&mut engine.conn, &fsrs, 30, now + 2000, Some(exam)).unwrap();
    let q1_b1 = plan1
        .items
        .iter()
        .find(|i| i.item_id == "q1" && i.bucket == PlanBucket::DecayRescue)
        .expect("q1 must be rescued initially");
    assert!(q1_b1.rationale.contains("False-mastery"));

    // 3. One Correct + SURE is not yet graduated.
    let (_, p1) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q1",
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 60_000,
            now_ms: now + MS_PER_DAY_MS,
            exam_ms: Some(exam + MS_PER_DAY_MS),
        },
    )
    .unwrap();
    engine.record_event(now + MS_PER_DAY_MS, &p1).unwrap();
    let plan2 = build_daily_plan(
        &mut engine.conn,
        &fsrs,
        30,
        now + MS_PER_DAY_MS + 1000,
        Some(exam),
    )
    .unwrap();
    assert!(
        plan2
            .items
            .iter()
            .any(|i| i.item_id == "q1" && i.rationale.contains("False-mastery"))
    );

    // 4. Hesitant Correct + FIFTY resets streak; still not graduated.
    let (_, pf) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q1",
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Fifty,
            elapsed_ms: 60_000,
            now_ms: now + 2 * MS_PER_DAY_MS,
            exam_ms: Some(exam + 2 * MS_PER_DAY_MS),
        },
    )
    .unwrap();
    engine.record_event(now + 2 * MS_PER_DAY_MS, &pf).unwrap();

    // 5. Two consecutive Correct + SURE graduate q1 from the 2.0x override
    // while keeping fsrs_states.false_mastery_flag = 1 for audit history.
    for day in [3i64, 5] {
        let ts = now + day * MS_PER_DAY_MS;
        let (_, pok) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q1",
                response: &UserResponse::Mcq { idx: 1 },
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 60_000,
                now_ms: ts,
                exam_ms: Some(ts + 60 * MS_PER_DAY_MS),
            },
        )
        .unwrap();
        engine.record_event(ts, &pok).unwrap();
    }
    let fm_flag: i64 = engine
        .conn
        .query_row(
            "SELECT false_mastery_flag FROM fsrs_states WHERE item_id = 'q1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fm_flag, 1, "audit flag must remain sticky");
    let plan_grad = build_daily_plan(
        &mut engine.conn,
        &fsrs,
        30,
        now + 6 * MS_PER_DAY_MS,
        Some(now + 66 * MS_PER_DAY_MS),
    )
    .unwrap();
    assert!(
        !plan_grad
            .items
            .iter()
            .any(|i| i.item_id == "q1" && i.rationale.contains("False-mastery")),
        "recovered item must graduate from False-mastery override"
    );
}

#[test]
fn two_hop_prereq_pass1_coverage_and_culprit_detox() {
    let dir = gate_test_support::TempDirGuard::new("sched_root");
    let content_path = dir.path().join("content.db");
    let user_path = dir.path().join("user.db");
    let cconn =
        StorageEngine::create_content_db(&content_path, "sched-root", "test", 1_766_000_000_000)
            .unwrap();
    for (id, weight) in [("t.a", 10.0), ("t.b", 12.0), ("t.c", 15.0)] {
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES (?1,'cs',?1,?2,60,0)",
                params![id, weight],
            )
            .unwrap();
    }
    // 2-hop chain: t.c -> t.b -> t.a
    cconn
        .execute(
            "INSERT INTO topic_prereqs (topic_id, prereq_id, strength)
             VALUES ('t.c','t.b',1.0), ('t.b','t.a',1.0)",
            [],
        )
        .unwrap();
    for (id, tid, qt, year, ans) in [
        (
            "c1",
            "t.c",
            "MSQ",
            2026,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "c2",
            "t.c",
            "MCQ",
            2026,
            r#"{"mode":"mcq","alternatives":[1]}"#,
        ),
        (
            "b1",
            "t.b",
            "MCQ",
            2026,
            r#"{"mode":"mcq","alternatives":[1]}"#,
        ),
        (
            "a1",
            "t.a",
            "MSQ",
            2018,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a2",
            "t.a",
            "MSQ",
            2019,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "b2",
            "t.b",
            "MSQ",
            2026,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a3",
            "t.a",
            "MSQ",
            2017,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a4",
            "t.a",
            "MSQ",
            2016,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a5",
            "t.a",
            "MSQ",
            2015,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a6",
            "t.a",
            "MSQ",
            2014,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a7",
            "t.a",
            "MSQ",
            2013,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
        (
            "a8",
            "t.a",
            "MSQ",
            2012,
            r#"{"mode":"msq","alternatives":[1]}"#,
        ),
    ] {
        cconn
            .execute(
                "INSERT INTO questions
                    (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                     answer_json, answer_source, gradeable, deprecated_2027,
                     prompt_ast, solution_ast, source_label)
                 VALUES (?1,?2,?3,2,0.0,120,3,?4,?5,'OFFICIAL',1,0,'[]','[]',?1)",
                params![id, tid, qt, year, ans],
            )
            .unwrap();
    }
    drop(cconn);

    let mut engine = StorageEngine::open(&user_path, &content_path, "dev_root".into()).unwrap();
    let fsrs = FSRS::default();
    let now = 1_766_000_000_000;
    let exam = now + 45 * MS_PER_DAY_MS;

    // Pass 1 ROI coverage visits all 3 unvisited topics before taking a 2nd item from t.c.
    let p_cov = build_daily_plan(&mut engine.conn, &fsrs, 20, now, Some(exam)).unwrap();
    let roi_topics: Vec<&str> = p_cov
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::RoiFrontier)
        .map(|i| i.topic_id.as_str())
        .collect();
    let unique: HashSet<&str> = roi_topics.iter().copied().collect();
    assert_eq!(
        unique.len(),
        3,
        "expected all 3 topics covered in pass 1: {roi_topics:?}"
    );

    // 4 wrong MSQs on older topic t.a + CONCEPT_GAP on t.c:
    // -> Bucket 2 orders root t.a before t.b
    // -> Bucket 4 MSQ detox picks older culprit t.a over newer non-culprit b2 (2026)
    for (i, qid) in ["a1", "a2", "a3", "a4"].into_iter().enumerate() {
        let ts = now + (i as i64) * 1000;
        let (_, p) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: qid,
                response: &UserResponse::Msq { mask: 0 },
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 90_000,
                now_ms: ts,
                exam_ms: Some(exam),
            },
        )
        .unwrap();
        engine.record_event(ts, &p).unwrap();
    }
    let (vc, pc) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "c2",
            response: &UserResponse::Mcq { idx: 0 },
            confidence: ConfidenceLevel::Fifty,
            elapsed_ms: 90_000,
            now_ms: now + 5000,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    engine.record_event(now + 5000, &pc).unwrap();
    engine
        .record_event(
            now + 5500,
            &SyncEventPayload::ErrorTag {
                attempt_id: vc.attempt_id,
                tag: ErrorCategory::ConceptGap,
            },
        )
        .unwrap();

    let p2 = build_daily_plan(&mut engine.conn, &fsrs, 60, now + 10_000, Some(exam)).unwrap();
    let b2_items: Vec<&PlannedItem> = p2
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::PrereqRemediation)
        .collect();
    // Global matroid already placed culprit t.a in Detox (Round 1), so PrereqRemediation
    // puts 1-hop t.b in Round 1 and elevates 2-hop root t.a ("Deep foundation drill") ahead
    // of remaining items in Round 2.
    assert_eq!(
        b2_items.first().map(|i| i.topic_id.as_str()),
        Some("t.b"),
        "Round 1 PrereqRemediation covers t.b while t.a sits in Detox: {b2_items:?}"
    );
    assert!(
        b2_items
            .iter()
            .any(|i| i.topic_id == "t.a" && i.rationale.contains("Deep foundation drill")),
        "2-hop root t.a must receive Deep foundation drill rationale: {b2_items:?}"
    );
    let detox: Vec<&PlannedItem> = p2
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::Detox)
        .collect();
    assert!(!detox.is_empty());
    assert_eq!(
        detox.first().map(|i| i.topic_id.as_str()),
        Some("t.a"),
        "culprit MSQ detox must pick older t.a first: {detox:?}"
    );
    let detox_topics: HashSet<&str> = detox.iter().map(|i| i.topic_id.as_str()).collect();
    assert_eq!(
        detox_topics.len(),
        detox.len(),
        "Detox must cap at 1 Q/topic/day: {detox:?}"
    );
    assert_eq!(
        detox.get(1).map(|i| i.topic_id.as_str()),
        Some("t.c"),
        "fallback must prefer highest cs_weight (t.c=15 > t.b=12): {detox:?}"
    );
}

#[test]
fn topic_fsrs_states_incremental_out_of_order_and_lucky_guesses() {
    let dir = TempDirGuard::new("topic_fsrs");
    let content_path = dir.path().join("content.db");
    let user_path = dir.path().join("user.db");
    let cconn = StorageEngine::create_content_db(&content_path, "topic-fsrs", "test", 0).unwrap();
    cconn
        .execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES ('os.vm','os','VM',10.0,60,0)",
            [],
        )
        .unwrap();
    for id in ["q1", "q2", "q3"] {
        cconn
            .execute(
                "INSERT INTO questions
                    (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                     answer_json, answer_source, gradeable, deprecated_2027,
                     prompt_ast, solution_ast, source_label)
                 VALUES (?1,'os.vm','MCQ',2,-0.6667,120,3,2026,
                         '{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]',?1)",
                params![id],
            )
            .unwrap();
    }
    drop(cconn);

    let mut engine = StorageEngine::open(&user_path, &content_path, "dev_tfs".into()).unwrap();
    let fsrs = FSRS::default();
    let now = 1_766_000_000_000i64;
    let exam = now + 45 * MS_PER_DAY_MS;

    // Lucky guess must keep topic retrievability at 0.0.
    let (_, pg) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q1",
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Guess,
            elapsed_ms: 20_000,
            now_ms: now,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    engine.record_event(now, &pg).unwrap();
    let r0 = topic_retrievabilities(&mut engine.conn, &fsrs, now + 1000).unwrap();
    assert_eq!(r0.get("os.vm").copied().unwrap_or(0.0), 0.0);

    // Real spaced Sure right on day 5 raises topic retrievability > 0.0.
    let ts5 = now + 5 * MS_PER_DAY_MS;
    let (_, p2) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q2",
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 90_000,
            now_ms: ts5,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    engine.record_event(ts5, &p2).unwrap();
    let inc_state = ensure_topic_fsrs_states(&mut engine.conn, &fsrs).unwrap()["os.vm"];
    assert_eq!(inc_state.real_correct_n, 1);
    assert!(inc_state.retrievability_at(&fsrs, ts5) > 0.5);
    assert!(
        inc_state.retrievability_at(&fsrs, ts5 + 35 * MS_PER_DAY_MS)
            < inc_state.retrievability_at(&fsrs, ts5 + 2 * MS_PER_DAY_MS),
        "topic recall must decay smoothly over time"
    );

    // Out-of-order attempt on day 2 invalidates topic_fsrs_states and matches full replay.
    let ts2 = now + 2 * MS_PER_DAY_MS;
    let (_, p3) = evaluate_and_schedule(
        &engine.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "q3",
            response: &UserResponse::Mcq { idx: 0 },
            confidence: ConfidenceLevel::Fifty,
            elapsed_ms: 90_000,
            now_ms: ts2,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    engine.record_event(ts2, &p3).unwrap();
    let after_ooo = ensure_topic_fsrs_states(&mut engine.conn, &fsrs).unwrap()["os.vm"];
    engine.replay_all_events().unwrap();
    let after_replay = ensure_topic_fsrs_states(&mut engine.conn, &fsrs).unwrap()["os.vm"];
    assert_eq!(after_ooo, after_replay);

    // Pure read-only handle matches materializing path even with unmaterialized deltas.
    engine
        .conn
        .execute("DELETE FROM topic_fsrs_states", [])
        .unwrap();
    let mut ro = gate_storage::StorageEngine::open_user_readonly(
        &dir.path().join("user.db"),
        &dir.path().join("content.db"),
    )
    .unwrap();
    let ro_recalls = topic_retrievabilities_readonly(&mut ro, &fsrs, ts2 + MS_PER_DAY_MS).unwrap();
    let rw_recalls = topic_retrievabilities(&mut engine.conn, &fsrs, ts2 + MS_PER_DAY_MS).unwrap();
    assert_eq!(ro_recalls, rw_recalls);
}

#[test]
fn cross_bucket_matroid_mems_and_domain_interleaving() {
    let fsrs = FSRS::default();
    let stable_mem = fsrs
        .next_states_with_elapsed_days(None, 0.90, 0.0)
        .unwrap()
        .easy
        .memory;
    let weak_mem = fsrs
        .next_states_with_elapsed_days(None, 0.90, 0.0)
        .unwrap()
        .again
        .memory;
    let (_, d_stable) = delta_r_at_exam(&fsrs, stable_mem, 1.0, 30, 0.90).unwrap();
    let (_, d_weak) = delta_r_at_exam(&fsrs, weak_mem, 1.0, 30, 0.90).unwrap();
    assert!(
        d_weak > d_stable,
        "imminent-lapse item must have higher exam gain: {d_weak} <= {d_stable}"
    );

    let mut topics = HashMap::new();
    for (id, dom, w) in [
        ("os.a", "os", 10.0),
        ("os.b", "os", 9.0),
        ("cn.a", "cn", 8.0),
        ("db.a", "db", 7.0),
        ("alg.a", "alg", 6.0),
    ] {
        topics.insert(
            id.to_string(),
            TopicPlanInput {
                domain: dom.to_string(),
                cs_weight: w,
                est_study_mins: 60.0,
                focus_boosted: false,
                prereq_boost: 0.0,
                prereq_for: None,
                prereq_label: "Foundation drill",
                r_now: 0.0,
                delta_r_exam: 0.55,
            },
        );
    }
    let mut candidates = Vec::new();
    for (tid, dom) in [
        ("os.a", "os"),
        ("os.b", "os"),
        ("cn.a", "cn"),
        ("db.a", "db"),
        ("alg.a", "alg"),
    ] {
        for qi in 0..3 {
            candidates.push(ItemPlanInput {
                item_id: format!("{tid}-Q{qi}"),
                topic_id: tid.to_string(),
                domain: dom.to_string(),
                q_type: QuestionType::Mcq,
                year: 2026 - qi,
                est_secs: 120,
                is_seen: false,
                item_elapsed_days: 0.0,
                r_item_now: 0.0,
                delta_r_item_exam: 0.0,
                active_fm: false,
            });
        }
    }
    let detox = DetoxPlanInput {
        prescription: DetoxPrescription::SkipDiscipline,
        target_q_type: QuestionType::Mcq,
        reason: "detox".into(),
        culprit_topics: vec!["os.a".into()],
    };
    // 8 min (clamped to 10 min = 5 items) -> 4 distinct topics before any topic repeats.
    let plan = score_and_select_plan(
        &SchedulerConfig::DEFAULT,
        10,
        30,
        0.90,
        &topics,
        &candidates,
        &detox,
    );
    let main: Vec<&PlannedItem> = plan
        .items
        .iter()
        .filter(|i| i.bucket != PlanBucket::Detox)
        .collect();
    let all_topics: HashSet<&str> = plan.items.iter().map(|i| i.topic_id.as_str()).collect();
    assert_eq!(
        all_topics.len(),
        5,
        "all 5 topics must be covered across buckets with zero massing"
    );
    // Verify os.a (already taken by Detox) is never duplicated in Round 1 when 3 others exist.
    assert_eq!(
        main.iter().filter(|i| i.topic_id == "os.a").count(),
        0,
        "Round 1 must avoid duplicating Detox topic os.a: {plan:?}"
    );
    // Domain interleaving must separate os.b from same-domain neighbor when cn.a/db.a exist.
    assert_ne!(
        main[0].topic_id.split('.').next(),
        main[1].topic_id.split('.').next(),
        "consecutive main items should interleave domains: {main:?}"
    );
}
