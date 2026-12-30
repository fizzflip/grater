//! T4 integration tests and FSRS-7 multi-day exam-countdown simulations.
//!
//! All tests run without requiring `out/content.db` (building a self-contained
//! fixture pack when absent), while `sim_47_day_exam_countdown` automatically
//! uses the real compiled `out/content.db` when present locally.

use fsrs::FSRS;
use gate_domain::{ConfidenceLevel, ErrorCategory, MS_PER_DAY_MS, SyncEventPayload};
use gate_scheduler::{
    AttemptRequest, DailyPlan, PlanBucket, UserResponse, build_daily_plan, evaluate_and_schedule,
    target_retention,
};
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, XorShift64, compiled_content_db, repo_root};
use rusqlite::params;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

fn build_fixture_content_db(path: &Path) {
    let conn =
        StorageEngine::create_content_db(path, "t4-fixture", "test", 1_766_000_000_000).unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    for (id, domain, title, weight, mins, dep) in [
        ("coa.cache_mem", "coa", "Cache", 25.0, 60, 0),
        ("os.proc_threads", "os", "Processes", 20.0, 40, 0),
        ("os.virt_mem", "os", "Virtual Memory", 30.0, 60, 0),
        ("alg.sort_hash", "alg", "Sorting", 15.0, 45, 0),
        ("dl.boolean_kmap", "dl", "Boolean", 10.0, 40, 0),
        ("cn.legacy_proto", "cn", "Legacy", 0.0, 15, 1),
    ] {
        tx.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, domain, title, weight, mins, dep],
        )
        .unwrap();
    }
    tx.execute(
        "INSERT INTO topic_prereqs (topic_id, prereq_id, strength)
         VALUES ('os.virt_mem', 'coa.cache_mem', 1.0),
                ('os.virt_mem', 'os.proc_threads', 1.0)",
        [],
    )
    .unwrap();

    let active_topics = [
        "coa.cache_mem",
        "os.proc_threads",
        "os.virt_mem",
        "alg.sort_hash",
        "dl.boolean_kmap",
    ];
    for (ti, topic) in active_topics.iter().enumerate() {
        for qi in 0..36usize {
            let (q_type, ans) = match qi % 3 {
                0 => ("MCQ", r#"{"mode":"mcq","alternatives":[1]}"#),
                1 => ("MSQ", r#"{"mode":"msq","alternatives":[5]}"#),
                _ => ("NAT", r#"{"mode":"nat","ranges":[[4.0,4.0]]}"#),
            };
            let marks = if qi % 2 == 0 { 1 } else { 2 };
            let neg = if q_type == "MCQ" {
                -(marks as f64) / 3.0
            } else {
                0.0
            };
            let secs = if marks == 2 { 165 } else { 90 };
            let year = 2026 - (qi % 6) as i64;
            let qid = format!("FX-{ti}-{qi:02}");
            tx.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    discrepancy_ids, prompt_ast, answer_json, solution_ast
                 ) VALUES (?1,?2,?3,?4,?5,?6,3,1,'FX',?7,0,'OFFICIAL','[]','[]',?8,'[]')",
                params![qid, topic, q_type, marks, neg, secs, year, ans],
            )
            .unwrap();
        }
    }
    // Non-gradeable / deprecated / legacy rows to exercise guardrails.
    for (id, topic, q_type, marks, dep, src, ans) in [
        (
            "BAD-DERIVED",
            "coa.cache_mem",
            "MCQ",
            Some(1i64),
            0,
            "DERIVED",
            Some(r#"{"mode":"mcq","alternatives":[0]}"#),
        ),
        (
            "BAD-DISC",
            "coa.cache_mem",
            "MCQ",
            Some(2i64),
            0,
            "DISCREPANCY",
            Some(r#"{"mode":"mcq","alternatives":[0]}"#),
        ),
        (
            "BAD-EXCL",
            "cn.legacy_proto",
            "MCQ",
            Some(1i64),
            1,
            "EXCLUDED",
            Some(r#"{"mode":"mcq","alternatives":[0]}"#),
        ),
        (
            "BAD-LEGACY",
            "coa.cache_mem",
            "DESCRIPTIVE",
            None,
            0,
            "DERIVED",
            None,
        ),
    ] {
        tx.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                gradeable, source_label, year, deprecated_2027, answer_source,
                discrepancy_ids, prompt_ast, answer_json, solution_ast
             ) VALUES (?1,?2,?3,?4,0.0,90,3,0,'BAD',2020,?5,?6,'[]','[]',?7,'[]')",
            params![id, topic, q_type, marks, dep, src, ans],
        )
        .unwrap();
    }
    tx.commit().unwrap();
}

fn plan_signature(plan: &DailyPlan) -> Vec<(String, String, PlanBucket, u32)> {
    plan.items
        .iter()
        .map(|i| (i.item_id.clone(), i.topic_id.clone(), i.bucket, i.est_secs))
        .collect()
}

fn dump_user_state(eng: &StorageEngine) -> (Vec<String>, Vec<String>) {
    let attempts = eng
        .conn
        .prepare("SELECT attempt_id, item_id, score_delta, fsrs_rating, error_tag FROM attempts ORDER BY attempt_id")
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{:.5}|{}|{:?}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    let states = eng
        .conn
        .prepare("SELECT item_id, stability, stability_fast, difficulty, due_at_ms, reps, lapses, false_mastery_flag FROM fsrs_states ORDER BY item_id")
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{:.5}|{:.5}|{:.5}|{}|{}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    (attempts, states)
}

#[test]
fn sim_fsrs7_fractional_elapsed_and_curves() {
    let fsrs = FSRS::default();
    let init = fsrs
        .next_states_with_elapsed_days(None, 0.90, 0.0)
        .unwrap()
        .good
        .memory;
    assert!(init.stability.is_finite() && init.stability > 0.0);
    assert!(init.difficulty.is_finite());

    let elapsed_points = [0.0_f32, 0.02, 0.25, 0.5, 1.0, 3.0, 7.0];
    let mut prev_r = f32::INFINITY;
    for &days in &elapsed_points {
        let r = fsrs.current_retrievability(init, days);
        assert!(r.is_finite() && (0.0..=1.0).contains(&r), "r={r}");
        assert!(
            r < prev_r,
            "retrievability not strictly decreasing: {r} >= {prev_r}"
        );
        prev_r = r;
    }

    // Fractional elapsed 0.5 must produce a distinct next state from 0.0.
    let s0 = fsrs
        .next_states_with_elapsed_days(Some(init), 0.90, 0.0)
        .unwrap()
        .good
        .memory;
    let s_half = fsrs
        .next_states_with_elapsed_days(Some(init), 0.90, 0.5)
        .unwrap()
        .good
        .memory;
    assert!(
        (s0.stability - s_half.stability).abs() > 1e-4,
        "fractional elapsed_days ignored: s0={} s_half={}",
        s0.stability,
        s_half.stability
    );

    // Repeated Good reviews grow stability monotonically; Again reduces it.
    let mut state = init;
    let mut last_s = state.stability;
    for _ in 0..4 {
        let next = fsrs
            .next_states_with_elapsed_days(Some(state), 0.90, state.stability.max(1.0))
            .unwrap()
            .good;
        assert!(
            next.memory.stability > last_s,
            "stability failed to grow: {} <= {last_s}",
            next.memory.stability
        );
        last_s = next.memory.stability;
        state = next.memory;
    }
    let lapsed = fsrs
        .next_states_with_elapsed_days(Some(state), 0.90, state.stability)
        .unwrap()
        .again;
    assert!(lapsed.memory.stability < last_s);
    println!(
        "[sim_fsrs7_fractional_elapsed_and_curves] init_s={:.2} after_4_good_s={last_s:.2} after_lapse_s={:.2} r_0_5d={:.3}",
        init.stability,
        lapsed.memory.stability,
        fsrs.current_retrievability(init, 0.5)
    );
}

#[test]
fn all_four_buckets_detox_switch_and_lucky_guess_mastery() {
    let dir = TempDirGuard::new("buckets");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    build_fixture_content_db(&content);
    let mut eng = StorageEngine::open(&user, &content, "dev_t4".into()).unwrap();
    let fsrs = FSRS::default();
    let now = 1_766_000_000_000_i64;
    let exam = now + 45 * MS_PER_DAY_MS;

    // 1. Guardrails: reject non-gradeable, deprecated, legacy, unknown, and mismatched responses.
    for bad_id in [
        "BAD-DERIVED",
        "BAD-DISC",
        "BAD-EXCL",
        "BAD-LEGACY",
        "NO-SUCH-Q",
    ] {
        assert!(
            evaluate_and_schedule(
                &eng.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: bad_id,
                    response: &UserResponse::Skipped,
                    confidence: ConfidenceLevel::Sure,
                    elapsed_ms: 0,
                    now_ms: now,
                    exam_ms: Some(exam),
                },
            )
            .is_err(),
            "expected error for {bad_id}"
        );
    }
    assert!(
        evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "FX-0-00", // MCQ
                response: &UserResponse::Nat { value: 4.0 },
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 60_000,
                now_ms: now,
                exam_ms: Some(exam),
            },
        )
        .is_err()
    );

    // 2. Lucky guess (Correct + GUESS) on coa.cache_mem keeps mastery at 0.0 (not 100%).
    let (v_guess, p_guess) = evaluate_and_schedule(
        &eng.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "FX-0-00", // MCQ alt=[1]
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Guess,
            elapsed_ms: 20_000,
            now_ms: now,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    assert_eq!(v_guess.fsrs_rating, 1);
    eng.record_event(now, &p_guess).unwrap();

    // 3. Master os.proc_threads (>= 0.75) so Bucket 2 skips it.
    let (_, p_master) = evaluate_and_schedule(
        &eng.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "FX-1-00",
            response: &UserResponse::Mcq { idx: 1 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 80_000,
            now_ms: now + 1000,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    eng.record_event(now + 1000, &p_master).unwrap();

    // 4. Wrong Sure attempt on os.virt_mem tagged CONCEPT_GAP triggers Bucket 2 for coa.cache_mem only.
    let (v_gap, p_gap) = evaluate_and_schedule(
        &eng.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: "FX-2-00",
            response: &UserResponse::Mcq { idx: 0 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 90_000,
            now_ms: now + 2000,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    assert!(v_gap.false_mastery);
    eng.record_event(now + 2000, &p_gap).unwrap();
    eng.record_event(
        now + 3000,
        &SyncEventPayload::ErrorTag {
            attempt_id: v_gap.attempt_id,
            tag: ErrorCategory::ConceptGap,
        },
    )
    .unwrap();

    let plan_mcq = build_daily_plan(&mut eng.conn, &fsrs, 60, now + 4000, Some(exam)).unwrap();
    assert!(
        plan_mcq
            .items
            .iter()
            .any(|i| i.bucket == PlanBucket::DecayRescue)
    );
    assert!(
        plan_mcq
            .items
            .iter()
            .any(|i| i.bucket == PlanBucket::PrereqRemediation && i.topic_id == "coa.cache_mem")
    );
    assert!(
        !plan_mcq
            .items
            .iter()
            .any(|i| i.bucket == PlanBucket::PrereqRemediation && i.topic_id == "os.proc_threads")
    );
    assert!(
        plan_mcq
            .items
            .iter()
            .any(|i| i.bucket == PlanBucket::RoiFrontier)
    );
    assert!(plan_mcq.items.iter().any(|i| i.bucket == PlanBucket::Detox));
    assert!(
        plan_mcq
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::Detox)
            .all(|i| i.rationale.contains("Speed-ladder"))
    );

    // 5. Add 5 wrong attempts with 3 SILLY_CALC (3/6 total wrong = 50% >= 25%) -> Detox switches to NAT precision.
    for i in 0..5usize {
        let qid = format!("FX-3-{:02}", i * 3); // MCQ
        let (v, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: &qid,
                response: &UserResponse::Mcq { idx: 0 },
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 90_000,
                now_ms: now + 10_000 + i as i64 * 1000,
                exam_ms: Some(exam),
            },
        )
        .unwrap();
        eng.record_event(now + 10_000 + i as i64 * 1000, &p)
            .unwrap();
        if i < 3 {
            eng.record_event(
                now + 10_500 + i as i64 * 1000,
                &SyncEventPayload::ErrorTag {
                    attempt_id: v.attempt_id,
                    tag: ErrorCategory::SillyCalc,
                },
            )
            .unwrap();
        }
    }
    let plan_nat = build_daily_plan(&mut eng.conn, &fsrs, 60, now + 20_000, Some(exam)).unwrap();
    let nat_detox: Vec<_> = plan_nat
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::Detox)
        .collect();
    assert!(!nat_detox.is_empty());
    assert!(
        nat_detox
            .iter()
            .all(|i| i.rationale.contains("NAT precision"))
    );

    // 6. Answering Detox items makes next plan advance past them (no stuck repeats).
    let first_detox_id = nat_detox[0].item_id.clone();
    let (_, p_detox_done) = evaluate_and_schedule(
        &eng.conn,
        &fsrs,
        &AttemptRequest {
            session_id: None,
            item_id: &first_detox_id,
            response: &UserResponse::Nat { value: 4.0 },
            confidence: ConfidenceLevel::Sure,
            elapsed_ms: 80_000,
            now_ms: now + 30_000,
            exam_ms: Some(exam),
        },
    )
    .unwrap();
    eng.record_event(now + 30_000, &p_detox_done).unwrap();
    let plan_after = build_daily_plan(&mut eng.conn, &fsrs, 60, now + 31_000, Some(exam)).unwrap();
    assert!(
        !plan_after
            .items
            .iter()
            .any(|i| i.bucket == PlanBucket::Detox && i.item_id == first_detox_id),
        "Detox repeated already-answered item {first_detox_id}"
    );

    // 7. Budget invariants across 0 / 10 / 30 / 60 / 90 / 120 mins.
    for budget in [0u32, 10, 30, 60, 90, 120] {
        let p = build_daily_plan(&mut eng.conn, &fsrs, budget, now + 31_000, Some(exam)).unwrap();
        let effective = budget.max(10);
        let sum_secs: u32 = p.items.iter().map(|i| i.est_secs).sum();
        assert!(
            sum_secs <= effective * 60,
            "budget={budget}m overflowed: {sum_secs}s > {}s",
            effective * 60
        );
        assert!(p.total_est_mins <= effective);
        let ids: HashSet<&str> = p.items.iter().map(|i| i.item_id.as_str()).collect();
        assert_eq!(ids.len(), p.items.len());
    }
}

#[test]
fn sim_47_day_exam_countdown() {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let dir = TempDirGuard::new("47day");
    let content_path = if let Some(real_content) = compiled_content_db(&root) {
        real_content
    } else {
        let fx = dir.path().join("content.db");
        build_fixture_content_db(&fx);
        fx
    };
    let user_path = dir.path().join("user_state.db");
    let mut eng = StorageEngine::open(&user_path, &content_path, "sim_47d".into()).unwrap();
    let fsrs = FSRS::default();
    let mut rng = XorShift64(0x2027_0207_CAFE_BABE);

    let start_ms = 1_766_361_600_000_i64; // arbitrary UTC day 0 (47 days to exam)
    let exam_ms = start_ms + 47 * MS_PER_DAY_MS;

    let mut total_attempts = 0usize;
    let mut total_correct = 0usize;
    let mut total_bleed = 0.0f64;
    let mut total_fm = 0usize;
    let mut unique_seen: HashSet<String> = HashSet::new();
    let mut bucket_counts: HashMap<&'static str, usize> = HashMap::new();
    let mut retentions_seen: Vec<f32> = Vec::new();
    let mut plan_total_ms = 0.0f64;

    for day in 0..47i64 {
        let now_ms = start_ms + day * MS_PER_DAY_MS;
        let days_left = 47 - day;
        let t0 = Instant::now();
        let plan = build_daily_plan(&mut eng.conn, &fsrs, 60, now_ms, Some(exam_ms)).unwrap();
        plan_total_ms += t0.elapsed().as_secs_f64() * 1000.0;
        let plan_repeat =
            build_daily_plan(&mut eng.conn, &fsrs, 60, now_ms, Some(exam_ms)).unwrap();
        assert_eq!(plan_signature(&plan), plan_signature(&plan_repeat));
        assert_eq!(plan.target_retention, target_retention(days_left));
        if retentions_seen.last() != Some(&plan.target_retention) {
            retentions_seen.push(plan.target_retention);
        }
        assert!(plan.total_est_mins <= 60);
        let ids: HashSet<&str> = plan.items.iter().map(|i| i.item_id.as_str()).collect();
        assert_eq!(ids.len(), plan.items.len());

        for (idx, item) in plan.items.iter().enumerate() {
            let b_name = match item.bucket {
                PlanBucket::DecayRescue => "DecayRescue",
                PlanBucket::PrereqRemediation => "PrereqRemediation",
                PlanBucket::RoiFrontier => "RoiFrontier",
                PlanBucket::Detox => "Detox",
            };
            *bucket_counts.entry(b_name).or_default() += 1;
            unique_seen.insert(item.item_id.clone());

            let (q_type, ans_json): (String, String) = eng
                .conn
                .query_row(
                    "SELECT q_type, answer_json FROM content.questions WHERE id = ?1",
                    params![item.item_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let ans: gate_domain::AnswerSpec = serde_json::from_str(&ans_json).unwrap();
            let p_correct = if item.topic_id.starts_with("os.") || item.topic_id.starts_with("coa.")
            {
                48
            } else {
                72
            };
            let want_correct = rng.gen_range(100) < p_correct;
            let response = match (&ans, want_correct) {
                (gate_domain::AnswerSpec::Mcq { alternatives }, true) => UserResponse::Mcq {
                    idx: alternatives[0],
                },
                (gate_domain::AnswerSpec::Mcq { alternatives }, false) => UserResponse::Mcq {
                    idx: (alternatives[0] + 1) % 4,
                },
                (gate_domain::AnswerSpec::Msq { alternatives }, true) => UserResponse::Msq {
                    mask: alternatives[0],
                },
                (gate_domain::AnswerSpec::Msq { alternatives }, false) => UserResponse::Msq {
                    mask: alternatives[0] ^ 1,
                },
                (gate_domain::AnswerSpec::Nat { ranges }, true) => {
                    UserResponse::Nat { value: ranges[0].0 }
                }
                (gate_domain::AnswerSpec::Nat { ranges }, false) => UserResponse::Nat {
                    value: ranges[0].1 + 10.0,
                },
            };
            let conf = match rng.gen_range(10) {
                0 => ConfidenceLevel::Guess,
                1..=3 => ConfidenceLevel::Fifty,
                _ => ConfidenceLevel::Sure,
            };
            let elapsed_ms = (item.est_secs as u64) * (500 + rng.gen_range(1100) as u64);
            let ts = now_ms + idx as i64 * 1000;
            let (verdict, payload) = evaluate_and_schedule(
                &eng.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: Some(format!("day_{day:02}")),
                    item_id: &item.item_id,
                    response: &response,
                    confidence: conf,
                    elapsed_ms,
                    now_ms: ts,
                    exam_ms: Some(exam_ms),
                },
            )
            .unwrap();
            assert!(verdict.next_interval_days.is_finite() && verdict.next_interval_days >= 0.5);
            if days_left <= 30 && verdict.fsrs_rating <= 2 {
                let cap = ((days_left as f32) * 0.4).floor().max(1.0);
                assert!(verdict.next_interval_days <= cap + 1e-5);
            }
            eng.record_event(ts, &payload).unwrap();
            total_attempts += 1;
            if verdict.is_correct {
                total_correct += 1;
            } else {
                total_bleed += verdict.score_delta;
                if verdict.false_mastery {
                    total_fm += 1;
                }
                let tag = if q_type == "NAT" && rng.gen_range(2) == 0 {
                    ErrorCategory::SillyCalc
                } else {
                    ErrorCategory::ConceptGap
                };
                eng.record_event(
                    ts + 500,
                    &SyncEventPayload::ErrorTag {
                        attempt_id: verdict.attempt_id,
                        tag,
                    },
                )
                .unwrap();
            }
        }
    }

    assert_eq!(retentions_seen, vec![0.90]);
    assert!(
        unique_seen.len() >= 100,
        "planner stalled: only {} unique",
        unique_seen.len()
    );
    assert!(bucket_counts.get("DecayRescue").copied().unwrap_or(0) > 0);
    assert!(bucket_counts.get("PrereqRemediation").copied().unwrap_or(0) > 0);
    assert!(bucket_counts.get("RoiFrontier").copied().unwrap_or(0) > 0);
    assert!(bucket_counts.get("Detox").copied().unwrap_or(0) > 0);

    let pre = dump_user_state(&eng);
    let plan_pre = plan_signature(
        &build_daily_plan(
            &mut eng.conn,
            &fsrs,
            60,
            exam_ms - MS_PER_DAY_MS,
            Some(exam_ms),
        )
        .unwrap(),
    );
    eng.replay_all_events().unwrap();
    let post = dump_user_state(&eng);
    let plan_post = plan_signature(
        &build_daily_plan(
            &mut eng.conn,
            &fsrs,
            60,
            exam_ms - MS_PER_DAY_MS,
            Some(exam_ms),
        )
        .unwrap(),
    );
    assert_eq!(pre, post);
    assert_eq!(plan_pre, plan_post);

    println!(
        "[sim_47_day_exam_countdown] source={} attempts={total_attempts} unique={} acc={:.1}% bleed={total_bleed:.2} fm={total_fm} retentions={retentions_seen:?} buckets={bucket_counts:?} plan_avg_ms={:.2}",
        if content_path.ends_with("out/content.db") {
            "out/content.db"
        } else {
            "fixture"
        },
        unique_seen.len(),
        100.0 * total_correct as f64 / total_attempts as f64,
        plan_total_ms / 47.0,
    );
}
