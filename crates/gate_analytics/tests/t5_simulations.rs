//! T5 integration tests & deterministic multi-phase diagnostics simulations.
//!
//! CI-safe: `out/content.db` is used when present, with synthetic fallbacks so
//! zero tests silently skip on clean checkouts.

use fsrs::FSRS;
use gate_analytics::{
    DetoxPrescription, build_dashboard, query_bleed, query_calibration, query_quadrants, query_roi,
    recommend_detox,
};
use gate_domain::{AnswerSpec, ConfidenceLevel, ErrorCategory, SyncEventPayload};
use gate_scheduler::{
    AttemptRequest, PlanBucket, UserResponse, build_daily_plan, evaluate_and_schedule,
};
use gate_storage::StorageEngine;
use rusqlite::params;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::Instant;

use gate_domain::MS_PER_DAY_MS;

use gate_test_support::{TempDirGuard, compiled_content_db, repo_root};

#[derive(Clone)]
struct QRow {
    id: String,
    topic_id: String,
    q_type: String,
    expected_ms: u64,
    answer: AnswerSpec,
}

fn load_questions(engine: &StorageEngine) -> Vec<QRow> {
    let mut stmt = engine
        .conn
        .prepare(
            "SELECT id, topic_id, q_type, expected_secs, answer_json
             FROM content.questions
             WHERE gradeable = 1 AND deprecated_2027 = 0
             ORDER BY id ASC",
        )
        .unwrap();
    stmt.query_map([], |r| {
        let ans_json: String = r.get(4)?;
        let answer: AnswerSpec = serde_json::from_str(&ans_json).expect("valid answer_json");
        Ok(QRow {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            q_type: r.get(2)?,
            expected_ms: (r.get::<_, i64>(3)? as u64).saturating_mul(1000),
            answer,
        })
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

fn correct_response(ans: &AnswerSpec) -> UserResponse {
    match ans {
        AnswerSpec::Mcq { alternatives } => UserResponse::Mcq {
            idx: alternatives[0],
        },
        AnswerSpec::Msq { alternatives } => UserResponse::Msq {
            mask: alternatives[0],
        },
        AnswerSpec::Nat { ranges } => UserResponse::Nat { value: ranges[0].0 },
    }
}

fn wrong_response(ans: &AnswerSpec) -> UserResponse {
    match ans {
        AnswerSpec::Mcq { alternatives } => {
            let bad = (0u8..4).find(|i| !alternatives.contains(i)).unwrap_or(4);
            UserResponse::Mcq { idx: bad }
        }
        AnswerSpec::Msq { alternatives } => {
            let bad = (1u8..16).find(|m| !alternatives.contains(m)).unwrap_or(0);
            UserResponse::Msq { mask: bad }
        }
        AnswerSpec::Nat { ranges } => {
            let max_hi = ranges
                .iter()
                .map(|(_, hi)| *hi)
                .fold(f64::NEG_INFINITY, f64::max);
            UserResponse::Nat {
                value: max_hi + 100.0,
            }
        }
    }
}

fn build_synthetic_content_db(path: &Path) {
    let conn = StorageEngine::create_content_db(path, "test_t5_syn", "test", 0).unwrap();
    let topics: [(&str, &str, f64, i64, i64); 14] = [
        ("t.01", "ga", 5.5, 45, 0),
        ("t.02", "ga", 4.5, 30, 0),
        ("t.03", "coa", 3.0, 60, 0),
        ("t.04", "os", 2.5, 50, 0),
        ("t.05", "alg", 2.5, 55, 0),
        ("t.06", "ds", 2.5, 45, 0),
        ("t.07", "toc", 3.0, 55, 0),
        ("t.08", "cn", 2.0, 40, 0),
        ("t.09", "dbms", 2.0, 45, 0),
        ("t.10", "dl", 2.0, 40, 0),
        ("t.11", "em", 2.5, 50, 0),
        ("t.12", "cd", 1.5, 45, 0),
        ("t.zero", "coa", 0.0, 30, 0),
        ("t.depr", "cn", 0.0, 15, 1),
    ];
    for (id, domain, weight, mins, depr) in topics {
        conn.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?1, ?3, ?4, ?5)",
            params![id, domain, weight, mins, depr],
        )
        .unwrap();
    }
    for (topic, prereq) in [
        ("t.03", "t.10"),
        ("t.04", "t.03"),
        ("t.05", "t.06"),
        ("t.07", "t.11"),
    ] {
        conn.execute(
            "INSERT INTO topic_prereqs (topic_id, prereq_id, strength) VALUES (?1, ?2, 1.0)",
            params![topic, prereq],
        )
        .unwrap();
    }
    let mcq_ans = serde_json::to_string(&AnswerSpec::Mcq {
        alternatives: vec![1],
    })
    .unwrap();
    let msq_ans = serde_json::to_string(&AnswerSpec::Msq {
        alternatives: vec![3],
    })
    .unwrap();
    let nat_ans = serde_json::to_string(&AnswerSpec::Nat {
        ranges: vec![(42.0, 42.0)],
    })
    .unwrap();
    for (ti, (tid, _, _, _, depr)) in topics.iter().enumerate() {
        if *depr == 1 {
            continue;
        }
        for qi in 0..12usize {
            let (q_type, neg_marks, ans) = match qi % 3 {
                0 => (
                    "MCQ",
                    if qi % 2 == 0 { -2.0 / 3.0 } else { -1.0 / 3.0 },
                    &mcq_ans,
                ),
                1 => ("MSQ", 0.0, &msq_ans),
                _ => ("NAT", 0.0, &nat_ans),
            };
            let marks = if qi % 2 == 0 { 2 } else { 1 };
            let expected_secs = if marks == 2 { 165 } else { 105 };
            let id = format!("SYN-{ti:02}-{qi:02}");
            conn.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    prompt_ast, answer_json, solution_ast
                 ) VALUES (?1,?2,?3,?4,?5,?6,3,1,'SYN',?7,0,'OFFICIAL','[]',?8,'[]')",
                params![
                    id,
                    tid,
                    q_type,
                    marks,
                    neg_marks,
                    expected_secs,
                    2020 + (qi % 7) as i64,
                    ans
                ],
            )
            .unwrap();
        }
    }
}

#[test]
fn ci_fixture_scheduler_roi_parity_and_detox_transitions() {
    let dir = TempDirGuard::new("parity");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    let c = StorageEngine::create_content_db(&content, "test_t5_parity", "test", 0).unwrap();
    for (id, weight, mins, depr) in [
        ("t.high", 6.0, 60, 0),
        ("t.mid", 4.0, 60, 0),
        ("t.low", 2.0, 60, 0),
        ("t.old", 0.0, 15, 1),
    ] {
        c.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, 'cs', ?1, ?2, ?3, ?4)",
            params![id, weight, mins, depr],
        )
        .unwrap();
    }
    let mcq_ans = serde_json::to_string(&AnswerSpec::Mcq {
        alternatives: vec![2],
    })
    .unwrap();
    let msq_ans = serde_json::to_string(&AnswerSpec::Msq {
        alternatives: vec![5],
    })
    .unwrap();
    let nat_ans = serde_json::to_string(&AnswerSpec::Nat {
        ranges: vec![(7.5, 7.5)],
    })
    .unwrap();
    for (tid, _, _, depr) in [
        ("t.high", 6.0, 60, 0),
        ("t.mid", 4.0, 60, 0),
        ("t.low", 2.0, 60, 0),
        ("t.old", 0.0, 15, 1),
    ] {
        if depr == 1 {
            continue;
        }
        for qi in 0..6usize {
            let (qt, neg, ans) = match qi % 3 {
                0 => ("MCQ", -2.0 / 3.0, &mcq_ans),
                1 => ("MSQ", 0.0, &msq_ans),
                _ => ("NAT", 0.0, &nat_ans),
            };
            c.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    prompt_ast, answer_json, solution_ast
                 ) VALUES (?1,?2,?3,2,?4,165,3,1,'FX',?5,0,'OFFICIAL','[]',?6,'[]')",
                params![format!("{tid}-Q{qi}"), tid, qt, neg, 2026 - qi as i64, ans],
            )
            .unwrap();
        }
    }
    drop(c);

    let mut eng = StorageEngine::open(&user, &content, "sim_dev".into()).unwrap();
    let fsrs = FSRS::default();
    let base = 1_766_000_000_000i64;
    let exam = base + 47 * MS_PER_DAY_MS;

    // 1. Fresh state: query_roi matches scheduler RoiFrontier top topic.
    let roi0 = query_roi(&eng.conn, base, 10).unwrap();
    assert_eq!(
        roi0.iter().map(|r| r.topic_id.as_str()).collect::<Vec<_>>(),
        vec!["t.high", "t.mid", "t.low"]
    );
    let plan0 = build_daily_plan(&eng.conn, &fsrs, 60, base, exam).unwrap();
    let b3_first0 = plan0
        .items
        .iter()
        .find(|i| i.bucket == PlanBucket::RoiFrontier)
        .unwrap();
    assert_eq!(b3_first0.topic_id, roi0[0].topic_id);

    // 2. Three lucky guesses on t.high -> mastery stays 0.0 in BOTH analytics and scheduler.
    let mut ts = base;
    for qi in [0, 1, 2] {
        ts += 60_000;
        let qid = format!("t.high-Q{qi}");
        let ans = match qi % 3 {
            0 => AnswerSpec::Mcq {
                alternatives: vec![2],
            },
            1 => AnswerSpec::Msq {
                alternatives: vec![5],
            },
            _ => AnswerSpec::Nat {
                ranges: vec![(7.5, 7.5)],
            },
        };
        let (v, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: &qid,
                response: &correct_response(&ans),
                confidence: ConfidenceLevel::Guess,
                elapsed_ms: 60_000,
                now_ms: ts,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(v.fsrs_rating, 1);
        eng.record_event(ts, &p).unwrap();
    }
    let roi_after_guess = query_roi(&eng.conn, ts, 10).unwrap();
    assert_eq!(roi_after_guess[0].topic_id, "t.high");
    assert_eq!(roi_after_guess[0].mastery, 0.0);
    assert_eq!(roi_after_guess[0].roi_marks_per_hr, 6.0);
    let plan_after_guess = build_daily_plan(&eng.conn, &fsrs, 60, ts, exam).unwrap();
    let roi_topics_after_guess: Vec<&str> = plan_after_guess
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::RoiFrontier)
        .map(|i| i.topic_id.as_str())
        .collect();
    // Global matroid selects t.high-Q0 (Detox 8% quota), then RoiFrontier Round 1 covers
    // unvisited t.mid and t.low before Round 2 leads with t.high-Q3 (ROI = 6.0).
    let detox_topics: std::collections::HashSet<&str> = plan_after_guess
        .items
        .iter()
        .filter(|i| i.bucket == PlanBucket::Detox)
        .map(|i| i.topic_id.as_str())
        .collect();
    assert_eq!(detox_topics.len(), 1, "{:?}", plan_after_guess.items);
    assert!(detox_topics.contains("t.high"));
    assert_eq!(roi_topics_after_guess[0], "t.mid");
    assert_eq!(roi_topics_after_guess[1], "t.low");
    assert_eq!(roi_topics_after_guess[2], "t.high");

    // 3. Three real Sure rights on t.high -> mastery 3/6 = 0.5 -> ROI 3.0 < t.mid 4.0 in BOTH.
    for qi in [3, 4, 5] {
        ts += 60_000;
        let qid = format!("t.high-Q{qi}");
        let ans = match qi % 3 {
            0 => AnswerSpec::Mcq {
                alternatives: vec![2],
            },
            1 => AnswerSpec::Msq {
                alternatives: vec![5],
            },
            _ => AnswerSpec::Nat {
                ranges: vec![(7.5, 7.5)],
            },
        };
        let (v, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: &qid,
                response: &correct_response(&ans),
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 90_000,
                now_ms: ts,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert!(v.fsrs_rating >= 3);
        eng.record_event(ts, &p).unwrap();
    }
    let roi_after_sure = query_roi(&eng.conn, ts, 10).unwrap();
    assert_eq!(roi_after_sure[0].topic_id, "t.mid");
    let high_after = roi_after_sure
        .iter()
        .find(|r| r.topic_id == "t.high")
        .unwrap();
    assert!(high_after.mastery > 0.5 && high_after.roi_marks_per_hr < 3.0);
    let plan_after_sure = build_daily_plan(&eng.conn, &fsrs, 60, ts, exam).unwrap();
    assert_eq!(
        plan_after_sure
            .items
            .iter()
            .find(|i| i.bucket == PlanBucket::RoiFrontier)
            .unwrap()
            .topic_id,
        "t.mid"
    );

    // 4. Rolling 7d detox transitions: SkipDiscipline -> MsqDeconstructor -> CalcSprint -> SpeedLadder.
    let mcq = AnswerSpec::Mcq {
        alternatives: vec![2],
    };
    let msq = AnswerSpec::Msq {
        alternatives: vec![5],
    };
    let nat = AnswerSpec::Nat {
        ranges: vec![(7.5, 7.5)],
    };
    // SkipDiscipline (5 * -2/3 = -3.33)
    for _ in 0..5 {
        ts += 60_000;
        let (_, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "t.low-Q0",
                response: &wrong_response(&mcq),
                confidence: ConfidenceLevel::Guess,
                elapsed_ms: 40_000,
                now_ms: ts,
                exam_ms: exam,
            },
        )
        .unwrap();
        eng.record_event(ts, &p).unwrap();
    }
    assert_eq!(
        recommend_detox(&eng.conn, ts - 7 * MS_PER_DAY_MS)
            .unwrap()
            .0,
        DetoxPrescription::SkipDiscipline
    );

    // Advance 8 days -> bleed ages out, MSQ failures trigger MsqDeconstructor.
    ts += 8 * MS_PER_DAY_MS;
    for _ in 0..4 {
        ts += 60_000;
        let (_, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "t.low-Q1",
                response: &wrong_response(&msq),
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 80_000,
                now_ms: ts,
                exam_ms: exam,
            },
        )
        .unwrap();
        eng.record_event(ts, &p).unwrap();
    }
    assert_eq!(
        recommend_detox(&eng.conn, ts - 7 * MS_PER_DAY_MS)
            .unwrap()
            .0,
        DetoxPrescription::MsqDeconstructor
    );

    // Advance 8 days -> MSQ ages out, 5 NAT misses with 2 SILLY_CALC (40%) trigger CalcSprint.
    ts += 8 * MS_PER_DAY_MS;
    for i in 0..5 {
        ts += 60_000;
        let (v, p) = evaluate_and_schedule(
            &eng.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "t.low-Q2",
                response: &wrong_response(&nat),
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 80_000,
                now_ms: ts,
                exam_ms: exam,
            },
        )
        .unwrap();
        eng.record_event(ts, &p).unwrap();
        if i < 2 {
            ts += 1_000;
            eng.record_event(
                ts,
                &SyncEventPayload::ErrorTag {
                    attempt_id: v.attempt_id,
                    tag: ErrorCategory::SillyCalc,
                },
            )
            .unwrap();
        }
    }
    assert_eq!(
        recommend_detox(&eng.conn, ts - 7 * MS_PER_DAY_MS)
            .unwrap()
            .0,
        DetoxPrescription::CalcSprint
    );

    // Advance 8 days -> everything ages out -> SpeedLadder fallback.
    ts += 8 * MS_PER_DAY_MS;
    assert_eq!(
        recommend_detox(&eng.conn, ts - 7 * MS_PER_DAY_MS)
            .unwrap()
            .0,
        DetoxPrescription::SpeedLadder
    );
}

struct LoggedAttempt {
    ts: i64,
    topic_id: String,
    is_skipped: bool,
    is_correct: bool,
    score_delta: f64,
    confidence: ConfidenceLevel,
}

#[test]
fn sim_47_day_diagnostics_and_replay_equivalence() {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let dir = TempDirGuard::new("47d");
    let (content_path, source_label) = if let Some(real_content) = compiled_content_db(&root) {
        (real_content, "compiled content pack")
    } else {
        let p = dir.path().join("content.db");
        build_synthetic_content_db(&p);
        (p, "synthetic")
    };
    let user = dir.path().join("user.db");
    let mut eng = StorageEngine::open(&user, &content_path, "sim_47d".into()).unwrap();
    let fsrs = FSRS::default();
    let all_q = load_questions(&eng);
    let mcqs: Vec<&QRow> = all_q.iter().filter(|q| q.q_type == "MCQ").collect();
    let msqs: Vec<&QRow> = all_q.iter().filter(|q| q.q_type == "MSQ").collect();
    let nats: Vec<&QRow> = all_q.iter().filter(|q| q.q_type == "NAT").collect();
    assert!(!mcqs.is_empty() && !msqs.is_empty() && !nats.is_empty());

    let deprecated_topics: HashSet<String> = {
        let mut s = eng
            .conn
            .prepare("SELECT id FROM content.topics WHERE deprecated_2027 = 1 OR cs_weight <= 0")
            .unwrap();
        s.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };

    let base_ms = 1_766_000_000_000i64;
    let exam_ms = base_ms + 47 * MS_PER_DAY_MS;
    let mut log: Vec<LoggedAttempt> = Vec::new();
    let mut seen_phases = Vec::new();
    let mut timings_ms = Vec::new();
    let mut cursor = 0usize;
    let mut final_now_ms = base_ms;

    for day_idx in 0..47i64 {
        let days_to_exam = 47 - day_idx;
        let mut now_ms = base_ms + day_idx * MS_PER_DAY_MS;

        // 4 distinct behavior phases so every DetoxPrescription triggers cleanly.
        let batch: Vec<(
            &QRow,
            UserResponse,
            ConfidenceLevel,
            u64,
            Option<ErrorCategory>,
        )> = if days_to_exam >= 36 {
            // Phase 1: reckless MCQ guessing + 2 Sure rights
            let mut v = Vec::new();
            for k in 0..8 {
                let q = mcqs[(cursor + k) % mcqs.len()];
                if k < 6 {
                    v.push((
                        q,
                        wrong_response(&q.answer),
                        ConfidenceLevel::Guess,
                        q.expected_ms / 2,
                        None,
                    ));
                } else {
                    v.push((
                        q,
                        correct_response(&q.answer),
                        ConfidenceLevel::Sure,
                        q.expected_ms,
                        None,
                    ));
                }
            }
            v
        } else if days_to_exam >= 24 {
            // Phase 2: MSQ struggle (zero bleed)
            let mut v = Vec::new();
            for k in 0..6 {
                let q = msqs[(cursor + k) % msqs.len()];
                if k < 5 {
                    v.push((
                        q,
                        wrong_response(&q.answer),
                        ConfidenceLevel::Fifty,
                        q.expected_ms * 13 / 10,
                        None,
                    ));
                } else {
                    v.push((
                        q,
                        correct_response(&q.answer),
                        ConfidenceLevel::Sure,
                        q.expected_ms,
                        None,
                    ));
                }
            }
            v
        } else if days_to_exam >= 12 {
            // Phase 3: NAT calculation slips (zero bleed, no MSQ)
            let mut v = Vec::new();
            for k in 0..6 {
                let q = nats[(cursor + k) % nats.len()];
                if k < 4 {
                    v.push((
                        q,
                        wrong_response(&q.answer),
                        ConfidenceLevel::Sure,
                        q.expected_ms * 6 / 10,
                        Some(ErrorCategory::SillyCalc),
                    ));
                } else {
                    v.push((
                        q,
                        correct_response(&q.answer),
                        ConfidenceLevel::Sure,
                        q.expected_ms * 13 / 10,
                        None,
                    ));
                }
            }
            v
        } else {
            // Phase 4: disciplined accurate review + 1 daily skip
            let mut v = Vec::new();
            for k in 0..6 {
                let q = &all_q[(cursor + k) % all_q.len()];
                let elapsed = if k % 2 == 0 {
                    q.expected_ms * 6 / 10
                } else {
                    q.expected_ms * 13 / 10
                };
                v.push((
                    q,
                    correct_response(&q.answer),
                    ConfidenceLevel::Sure,
                    elapsed,
                    None,
                ));
            }
            let q_skip = &all_q[(cursor + 6) % all_q.len()];
            v.push((
                q_skip,
                UserResponse::Skipped,
                ConfidenceLevel::Sure,
                15_000,
                None,
            ));
            v
        };
        cursor += 7;

        for (q, resp, conf, elapsed_ms, tag) in batch {
            now_ms += 60_000;
            let (verdict, payload) = evaluate_and_schedule(
                &eng.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: &q.id,
                    response: &resp,
                    confidence: conf,
                    elapsed_ms,
                    now_ms,
                    exam_ms,
                },
            )
            .unwrap();
            eng.record_event(now_ms, &payload).unwrap();
            if let Some(err_tag) = tag {
                now_ms += 1_000;
                eng.record_event(
                    now_ms,
                    &SyncEventPayload::ErrorTag {
                        attempt_id: verdict.attempt_id,
                        tag: err_tag,
                    },
                )
                .unwrap();
            }
            log.push(LoggedAttempt {
                ts: now_ms,
                topic_id: q.topic_id.clone(),
                is_skipped: verdict.is_skipped,
                is_correct: verdict.is_correct,
                score_delta: verdict.score_delta,
                confidence: conf,
            });
        }
        final_now_ms = now_ms;

        // Verify daily dashboard determinism and record latency.
        let t0 = Instant::now();
        let d1 = build_dashboard(&eng.conn, now_ms, 14).unwrap();
        timings_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        let d2 = build_dashboard(&eng.conn, now_ms, 14).unwrap();
        assert_eq!(
            serde_json::to_string(&d1).unwrap(),
            serde_json::to_string(&d2).unwrap()
        );

        // Ground-truth parity for 14-day window.
        let since_14d = now_ms - 14 * MS_PER_DAY_MS;
        let mut expected_bleed: BTreeMap<String, (u32, f64, u32)> = BTreeMap::new();
        let mut expected_cal: BTreeMap<&'static str, (u32, u32)> = BTreeMap::new();
        for a in log.iter().filter(|a| a.ts >= since_14d && !a.is_skipped) {
            if a.score_delta < 0.0 {
                let entry = expected_bleed.entry(a.topic_id.clone()).or_default();
                entry.0 += 1;
                entry.1 += -a.score_delta;
                if a.confidence == ConfidenceLevel::Guess {
                    entry.2 += 1;
                }
            }
            let c_entry = expected_cal.entry(a.confidence.as_str()).or_default();
            c_entry.0 += 1;
            if a.confidence == ConfidenceLevel::Sure && !a.is_correct {
                c_entry.1 += 1;
            }
        }
        let bleed_actual = query_bleed(&eng.conn, since_14d).unwrap();
        assert_eq!(bleed_actual.len(), expected_bleed.len());
        for row in &bleed_actual {
            let (nm, mb, rg) = expected_bleed[&row.topic_id];
            let mb_round = (mb * 100.0).round() / 100.0;
            assert_eq!(row.neg_mistakes, nm);
            assert!((row.marks_bled - mb_round).abs() < 1e-9);
            assert_eq!(row.reckless_guesses, rg);
        }
        for pair in bleed_actual.windows(2) {
            assert!(
                pair[0].marks_bled > pair[1].marks_bled
                    || (pair[0].marks_bled == pair[1].marks_bled
                        && pair[0].topic_id < pair[1].topic_id)
            );
        }
        let cal_actual = query_calibration(&eng.conn, since_14d).unwrap();
        assert_eq!(cal_actual.len(), expected_cal.len());
        for row in &cal_actual {
            let (tot, fm) = expected_cal[row.confidence.as_str()];
            assert_eq!(row.total, tot);
            assert_eq!(row.false_mastery_hits, fm);
        }
        for row in query_quadrants(&eng.conn, since_14d).unwrap() {
            assert!(row.attempts_n >= 3);
            assert!(row.accuracy_pct.is_finite() && row.speed_ratio.is_finite());
            assert!(matches!(
                row.quadrant.as_str(),
                "FAST_RIGHT" | "SLOW_RIGHT" | "FAST_WRONG" | "SLOW_WRONG"
            ));
        }
        assert!(d1.top_roi.len() <= 10);
        for row in &d1.top_roi {
            assert!(!deprecated_topics.contains(&row.topic_id));
            assert!(row.roi_marks_per_hr.is_finite() && row.mastery.is_finite());
        }
        for pair in d1.top_roi.windows(2) {
            assert!(pair[0].roi_marks_per_hr >= pair[1].roi_marks_per_hr);
        }

        // Phase endpoint assertions.
        match days_to_exam {
            36 => {
                assert_eq!(d1.recommended_detox, DetoxPrescription::SkipDiscipline);
                seen_phases.push(d1.recommended_detox.as_str());
            }
            24 => {
                assert_eq!(d1.recommended_detox, DetoxPrescription::MsqDeconstructor);
                seen_phases.push(d1.recommended_detox.as_str());
            }
            12 => {
                assert_eq!(d1.recommended_detox, DetoxPrescription::CalcSprint);
                seen_phases.push(d1.recommended_detox.as_str());
            }
            1 => {
                assert_eq!(d1.recommended_detox, DetoxPrescription::SpeedLadder);
                seen_phases.push(d1.recommended_detox.as_str());
            }
            _ => {}
        }
    }

    assert_eq!(
        seen_phases,
        vec![
            "SKIP_DISCIPLINE",
            "MSQ_DECONSTRUCTOR",
            "CALC_SPRINT",
            "SPEED_LADDER"
        ]
    );

    // Exact replay equivalence for BOTH DiagnosticDashboard and DailyPlan.
    let dash_before =
        serde_json::to_string(&build_dashboard(&eng.conn, final_now_ms, 14).unwrap()).unwrap();
    let plan_before = serde_json::to_string(
        &build_daily_plan(&eng.conn, &fsrs, 60, final_now_ms, exam_ms).unwrap(),
    )
    .unwrap();
    eng.replay_all_events().unwrap();
    let dash_after =
        serde_json::to_string(&build_dashboard(&eng.conn, final_now_ms, 14).unwrap()).unwrap();
    let plan_after = serde_json::to_string(
        &build_daily_plan(&eng.conn, &fsrs, 60, final_now_ms, exam_ms).unwrap(),
    )
    .unwrap();
    assert_eq!(dash_before, dash_after);
    assert_eq!(plan_before, plan_after);

    let quads_final = query_quadrants(&eng.conn, final_now_ms - 14 * MS_PER_DAY_MS).unwrap();
    let avg_ms = timings_ms.iter().sum::<f64>() / timings_ms.len() as f64;
    let max_ms = timings_ms.iter().copied().fold(0.0_f64, f64::max);
    println!(
        "[sim_47_day_diagnostics_and_replay_equivalence] source={source_label} attempts={} phases={seen_phases:?} quadrants={} avg_ms={avg_ms:.2} max_ms={max_ms:.2}",
        log.len(),
        quads_final.len(),
    );
}

#[test]
fn sim_scale_5000_attempts_dashboard_latency() {
    let dir = TempDirGuard::new("scale5k");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    let c = StorageEngine::create_content_db(&content, "test_scale5k", "test", 0).unwrap();
    for i in 0..54usize {
        c.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?1, ?3, ?4, 0)",
            params![
                format!("topic.{i:02}"),
                format!("d{}", i % 11),
                1.0 + (i % 5) as f64 * 0.5,
                30 + (i % 4) as i64 * 10
            ],
        )
        .unwrap();
    }
    for i in 0..2usize {
        c.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, 'cn', ?1, 0.0, 15, 1)",
            params![format!("depr.{i}")],
        )
        .unwrap();
    }
    drop(c);

    let mut eng = StorageEngine::open(&user, &content, "scale_dev".into()).unwrap();
    let base_ms = 1_766_000_000_000i64;
    let tx = eng.conn.transaction().unwrap();
    for i in 0..5_000usize {
        let tid = format!("topic.{:02}", i % 54);
        let q_type = match i % 3 {
            0 => "MCQ",
            1 => "MSQ",
            _ => "NAT",
        };
        let is_skipped = i64::from(i % 20 == 0);
        let is_correct = if is_skipped == 1 {
            0
        } else {
            i64::from(i % 3 != 0)
        };
        let score_delta = if is_skipped == 1 {
            0.0
        } else if is_correct == 1 {
            2.0
        } else if q_type == "MCQ" {
            -2.0 / 3.0
        } else {
            0.0
        };
        let conf = match i % 5 {
            0 => "GUESS",
            1 => "FIFTY",
            _ => "SURE",
        };
        let err_tag: Option<&str> = if is_correct == 0 && is_skipped == 0 && i % 4 == 0 {
            Some("SILLY_CALC")
        } else {
            None
        };
        let rating = if is_correct == 1 && conf != "GUESS" {
            3
        } else {
            1
        };
        let ts = base_ms - (i as i64) * 600_000;
        tx.execute(
            "INSERT INTO attempts (
                attempt_id, item_id, topic_id, q_type, marks, score_delta,
                is_correct, is_skipped, elapsed_ms, expected_ms, confidence,
                error_tag, fsrs_rating, attempted_at_ms
             ) VALUES (?1,?2,?3,?4,2,?5,?6,?7,?8,165000,?9,?10,?11,?12)",
            params![
                ulid::Ulid::generate().to_string(),
                format!("Q-{i}"),
                tid,
                q_type,
                score_delta,
                is_correct,
                is_skipped,
                90_000 + (i % 150_000) as i64,
                conf,
                err_tag,
                rating,
                ts,
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();

    let mut timings = Vec::new();
    let baseline =
        serde_json::to_string(&build_dashboard(&eng.conn, base_ms, 30).unwrap()).unwrap();
    for _ in 0..20 {
        let t0 = Instant::now();
        let d = build_dashboard(&eng.conn, base_ms, 30).unwrap();
        timings.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(serde_json::to_string(&d).unwrap(), baseline);
        assert!(!d.bleed.is_empty());
        assert!(!d.quadrants.is_empty());
        assert_eq!(d.calibration.len(), 3);
        assert_eq!(d.top_roi.len(), 10);
    }
    let avg_ms = timings.iter().sum::<f64>() / timings.len() as f64;
    let max_ms = timings.iter().copied().fold(0.0_f64, f64::max);
    println!(
        "[sim_scale_5000_attempts_dashboard_latency] rows=5000 avg_ms={avg_ms:.2} max_ms={max_ms:.2}"
    );
    assert!(max_ms < 2_000.0, "dashboard too slow: {max_ms:.2} ms");
}
