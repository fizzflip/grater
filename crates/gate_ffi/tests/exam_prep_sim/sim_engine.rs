//! Full SQLite-backed simulation engine and held-out mock exam evaluator.

use fsrs::FSRS;
use gate_analytics::build_dashboard;
use gate_domain::{
    ConfidenceLevel, DetoxPrescription, ErrorCategory, MS_PER_DAY_MS, QuestionType,
    SyncEventPayload,
};
use gate_scheduler::{
    AttemptRequest, DailyPlan, PlanBucket, SchedulerConfig, build_daily_plan_with_config,
    evaluate_and_schedule_with_policy, grade_response,
};
use gate_storage::{DETOX_METRICS_SQL, StorageEngine};
use gate_test_support::{TempDirGuard, XorShift64};
use rusqlite::params;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::corpus::{CorpusSplit, QuestionInfo};
use crate::learner::{Archetype, ForgettingLaw, Learner, Strategy};
use crate::rng_stats::{crn_answer_rng, std_normal_cdf};

#[derive(Clone, Default)]
pub(crate) struct ExamScore {
    pub(crate) net_marks: f64,
    pub(crate) no_skip_net_marks: f64,
    pub(crate) by_domain: BTreeMap<String, f64>,
    pub(crate) by_qtype: BTreeMap<&'static str, f64>,
}

#[derive(Clone, Default)]
pub(crate) struct SimMetrics {
    pub(crate) attempts: usize,
    pub(crate) unique_items: usize,
    pub(crate) syllabus_cov_pct: f64,
    pub(crate) weighted_exam_recall: f64,
    pub(crate) seen_topic_recall: f64,
    pub(crate) mock_score: f64,
    pub(crate) skip_ev_gain: f64,
    pub(crate) brier_score: f64,
    pub(crate) ece: f64,
    pub(crate) false_mastery_total: usize,
    pub(crate) lucky_guess_total: usize,
    // Grater-specific diagnostics:
    pub(crate) retentions_seen: Vec<f32>,
    pub(crate) detox_seen: Vec<DetoxPrescription>,
    pub(crate) detox_phase1: Option<DetoxPrescription>,
    pub(crate) detox_phase1_had_skip: bool,
    pub(crate) detox_phase2: Option<DetoxPrescription>,
    pub(crate) detox_phase3: Option<DetoxPrescription>,
    pub(crate) detox_qtype_mismatches: usize,
    pub(crate) detox_topic_aligned: usize,
    pub(crate) detox_total: usize,
    pub(crate) b1_slots: usize,
    pub(crate) b1_recovered_fm_slots: usize,
    pub(crate) b2_slots: usize,
    pub(crate) b3_slots: usize,
    pub(crate) b4_slots: usize,
    pub(crate) same_day_massed_slots: usize,
    pub(crate) repeat_item_slots: usize,
    pub(crate) detox_same_day_massed: usize,
    pub(crate) exhausted_2020_day: Option<i64>,
    pub(crate) overdue_days_15_30_45_60: [usize; 4],
    pub(crate) focus_roi_secs: u64,
    pub(crate) total_roi_secs: u64,
    pub(crate) prereq_1hop_hit_day: Option<i64>,
    pub(crate) prereq_2hop_hit_day: Option<i64>,
    pub(crate) bleed_phase1_7d: f64,
    pub(crate) bleed_phase2_7d: f64,
    pub(crate) bleed_phase1_14d: f64,
    pub(crate) bleed_phase2_14d: f64,
    pub(crate) exam_breakdown: ExamScore,
    pub(crate) plan_sig_final: Vec<(String, PlanBucket)>,
}

pub(crate) fn build_baseline_queue(
    strategy: Strategy,
    train_questions: &[QuestionInfo],
    seen_ids: &HashSet<String>,
    budget_mins: u32,
    rng: &mut XorShift64,
) -> Vec<String> {
    let budget_secs = budget_mins.max(10) * 60;
    let mut candidates: Vec<&QuestionInfo> = train_questions.iter().collect();
    match strategy {
        Strategy::Random => {
            // Prefer unseen, shuffle within each group deterministically.
            let mut unseen: Vec<&QuestionInfo> = candidates
                .iter()
                .copied()
                .filter(|q| !seen_ids.contains(&q.id))
                .collect();
            let mut seen: Vec<&QuestionInfo> = candidates
                .into_iter()
                .filter(|q| seen_ids.contains(&q.id))
                .collect();
            rng.shuffle(&mut unseen);
            rng.shuffle(&mut seen);
            unseen.extend(seen);
            candidates = unseen;
        }
        Strategy::NewestFifo => {
            candidates.sort_by(|a, b| {
                let sa = seen_ids.contains(&a.id);
                let sb = seen_ids.contains(&b.id);
                sa.cmp(&sb)
                    .then_with(|| b.year.cmp(&a.year))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        _ => unreachable!(),
    }
    let mut out = Vec::new();
    let mut used = 0u32;
    for q in candidates {
        if used + q.expected_secs > budget_secs && used > 0 {
            continue;
        }
        if used + q.expected_secs <= budget_secs || used == 0 {
            used += q.expected_secs;
            out.push(q.id.clone());
        }
        if used >= budget_secs {
            break;
        }
    }
    out
}

pub(crate) fn plan_sig(plan: &DailyPlan) -> Vec<(String, PlanBucket)> {
    plan.items
        .iter()
        .map(|i| (i.item_id.clone(), i.bucket))
        .collect()
}

pub(crate) fn compute_ece(pairs: &[(f64, bool)]) -> (f64, f64) {
    if pairs.is_empty() {
        return (0.0, 0.0);
    }
    let brier = pairs
        .iter()
        .map(|(p, ok)| {
            let y = if *ok { 1.0 } else { 0.0 };
            (p - y) * (p - y)
        })
        .sum::<f64>()
        / pairs.len() as f64;
    let mut bins = [(0usize, 0.0f64, 0.0f64); 10];
    for &(p, ok) in pairs {
        let idx = ((p * 10.0).floor() as usize).min(9);
        bins[idx].0 += 1;
        bins[idx].1 += p;
        if ok {
            bins[idx].2 += 1.0;
        }
    }
    let ece = bins
        .iter()
        .filter(|b| b.0 > 0)
        .map(|b| {
            let n = b.0 as f64;
            ((b.2 / n) - (b.1 / n)).abs() * (n / pairs.len() as f64)
        })
        .sum();
    (brier, ece)
}

pub(crate) fn take_mock_exam(
    learner: &Learner,
    split: &CorpusSplit,
    exam_day: f64,
    rng: &mut XorShift64,
) -> ExamScore {
    let eff = learner.eff_thetas(&split.topics, exam_day);
    let mut score = ExamScore::default();
    let mut no_skip_rng = XorShift64(rng.0 ^ 0x51C1_0000_BEEF);
    for q in &split.exam_questions {
        let (resp, _, _, _, _) = learner.answer_question(q, &eff, exam_day, false, false, rng);
        let (_, _, delta) = grade_response(&q.answer, &resp, q.marks, q.neg_marks);
        score.net_marks += delta;
        *score.by_domain.entry(q.domain.clone()).or_default() += delta;
        let qt = match q.q_type {
            QuestionType::Mcq => "MCQ",
            QuestionType::Msq => "MSQ",
            QuestionType::Nat => "NAT",
        };
        *score.by_qtype.entry(qt).or_default() += delta;

        // Counterfactual with no skipping to quantify Skip EV marks saved.
        let (ns_resp, _, _, _, _) =
            learner.answer_question(q, &eff, exam_day, false, true, &mut no_skip_rng);
        let (_, _, ns_delta) = grade_response(&q.answer, &ns_resp, q.marks, q.neg_marks);
        score.no_skip_net_marks += ns_delta;
    }
    score
}

/// Rao-Blackwellized expected mock exam score E[score | theta_exam].
/// Analytically integrates out answer Bernoulli noise and Gaussian skip-decision noise
/// (strictly lower variance and unbiased by the Law of Total Variance).
pub(crate) fn take_mock_exam_expected(
    learner: &Learner,
    split: &CorpusSplit,
    exam_day: f64,
) -> ExamScore {
    let eff = learner.eff_thetas(&split.topics, exam_day);
    let mut score = ExamScore::default();
    for q in &split.exam_questions {
        let topic_eff = eff.get(&q.topic_id).copied().unwrap_or(0.25);
        let type_skill = match q.q_type {
            QuestionType::Mcq => 1.0,
            QuestionType::Msq => learner.msq_skill,
            QuestionType::Nat => learner.nat_calc_skill,
        };
        let diff_factor = match q.difficulty {
            1 | 2 => 1.08,
            3 => 1.0,
            _ => 0.90,
        };
        let p_know = (topic_eff * type_skill * diff_factor).clamp(0.02, 0.95);
        let guess_rate = match q.q_type {
            QuestionType::Mcq => 0.25,
            QuestionType::Msq => 0.067,
            QuestionType::Nat => 0.0,
        };
        let p_correct = p_know + (1.0 - p_know) * guess_rate;
        let expected_if_attempted =
            f64::from(q.marks) * p_correct + q.neg_marks * (1.0 - p_correct);
        let p_skip = if q.q_type == QuestionType::Mcq
            && q.neg_marks < 0.0
            && learner.skip_threshold > 0.0
        {
            std_normal_cdf((learner.skip_threshold - (p_know + learner.calibration_bias)) / 0.13)
        } else {
            0.0
        };
        let exp_mark = (1.0 - p_skip) * expected_if_attempted;
        score.net_marks += exp_mark;
        score.no_skip_net_marks += expected_if_attempted;
        *score.by_domain.entry(q.domain.clone()).or_default() += exp_mark;
        let qt = match q.q_type {
            QuestionType::Mcq => "MCQ",
            QuestionType::Msq => "MSQ",
            QuestionType::Nat => "NAT",
        };
        *score.by_qtype.entry(qt).or_default() += exp_mark;
    }
    score
}

pub(crate) fn run_single_sim(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    focus_domains: &[&str],
    verify_replay: bool,
) -> SimMetrics {
    run_single_sim_cfg(
        split,
        archetype,
        strategy,
        budget_mins,
        seed,
        focus_domains,
        verify_replay,
        &SchedulerConfig::DEFAULT,
        ForgettingLaw::WixtedPowerLaw,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_single_sim_cfg(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    focus_domains: &[&str],
    verify_replay: bool,
    cfg: &SchedulerConfig,
    law: ForgettingLaw,
) -> SimMetrics {
    let dir = TempDirGuard::new("sim_run");
    let user_path = dir.path().join("user_state.db");
    let mut eng = StorageEngine::open(&user_path, &split.train_db_path, "exam_sim".into()).unwrap();
    if !verify_replay {
        // Scratch simulation DB: avoid 100k+ fsyncs per sweep while keeping replay test durable.
        eng.conn.execute_batch("PRAGMA synchronous = OFF;").unwrap();
    }
    let fsrs = FSRS::default();
    let mut rng_init = XorShift64(seed ^ 0x1111_0001);
    let mut rng_baseline = XorShift64(seed ^ 0xB45E_0001);
    let mut learner = Learner::new(archetype, law, &split.topics, &mut rng_init);

    if !focus_domains.is_empty() {
        let json = serde_json::to_string(focus_domains).unwrap();
        eng.record_event(
            1_766_000_000_000,
            &SyncEventPayload::PrefUpdated {
                key: "focus_subjects".into(),
                val_json: json,
            },
        )
        .unwrap();
    }

    let q_by_id: HashMap<&str, &QuestionInfo> = split
        .train_questions
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();
    let seen_2020_total = split
        .train_questions
        .iter()
        .filter(|q| q.year >= 2020)
        .count();

    let total_days = archetype.days();
    let base_ms = 1_766_000_000_000i64;
    let exam_ms = base_ms + total_days * MS_PER_DAY_MS;
    let mut metrics = SimMetrics::default();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_2020_ids: HashSet<String> = HashSet::new();
    let mut seen_topics: HashSet<String> = HashSet::new();
    let mut calibration_pairs: Vec<(f64, bool)> = Vec::new();
    let mut recent_fm_recovered: HashMap<String, usize> = HashMap::new(); // consecutive Correct+SURE after FM
    let mut fm_flagged_items: HashSet<String> = HashSet::new();
    let mut error_topics_7d: Vec<(i64, String)> = Vec::new();
    let mut first_gap_day: Option<(i64, String)> = None;

    for day in 0..total_days {
        let now_ms = base_ms + day * MS_PER_DAY_MS;
        let days_left = total_days - day;

        // Archetype phase transitions (adaptive coaching / skill phases).
        match (archetype, day) {
            (Archetype::RecklessGuesser, 20) => {
                // Learner responds to SkipDiscipline coaching by adopting skip threshold.
                learner.skip_threshold = 0.30;
            }
            (Archetype::MsqWeakCalcSloppy, 21) => {
                // Phase 2: MSQ stabilized, learner hits NAT calculation slips.
                learner.msq_skill = 0.90;
                learner.nat_calc_skill = 0.25;
            }
            (Archetype::MsqWeakCalcSloppy, 41) => {
                // Phase 3: disciplined recovery.
                learner.nat_calc_skill = 0.92;
            }
            _ => {}
        }

        // Crammer misses 2 deterministic days per week.
        if matches!(archetype, Archetype::Crammer30mLate) && (day % 7 == 2 || day % 7 == 5) {
            continue;
        }

        // Use real production scheduler for Grater & ablations (via distant exam_ms for NoRatchetNoClamp).
        let eff_exam_ms = if matches!(strategy, Strategy::GraterNoRatchetNoClamp) {
            now_ms + 365 * MS_PER_DAY_MS
        } else {
            exam_ms
        };

        let mut day_queue: Vec<(String, Option<PlanBucket>)> = Vec::new();

        match strategy {
            Strategy::Grater | Strategy::GraterNoRatchetNoClamp | Strategy::GraterNaiveGuess => {
                let plan = build_daily_plan_with_config(
                    &mut eng.conn,
                    &fsrs,
                    budget_mins,
                    now_ms,
                    Some(eff_exam_ms),
                    cfg,
                )
                .expect("daily plan");
                if day == 0 && matches!(strategy, Strategy::Grater) {
                    let repeat = build_daily_plan_with_config(
                        &mut eng.conn,
                        &fsrs,
                        budget_mins,
                        now_ms,
                        Some(eff_exam_ms),
                        cfg,
                    )
                    .unwrap();
                    assert_eq!(plan_sig(&plan), plan_sig(&repeat), "non-deterministic plan");
                }
                if matches!(strategy, Strategy::Grater) {
                    assert_eq!(
                        plan.target_retention,
                        cfg.retention_policy.target(days_left)
                    );
                    if metrics.retentions_seen.last() != Some(&plan.target_retention) {
                        metrics.retentions_seen.push(plan.target_retention);
                    }
                }
                let est_sum: u32 = plan.items.iter().map(|i| i.est_secs).sum();
                assert!(
                    est_sum <= budget_mins.max(10) * 60,
                    "budget overflow on day {day}: {est_sum}s"
                );
                let uniq: HashSet<&str> = plan.items.iter().map(|i| i.item_id.as_str()).collect();
                assert_eq!(uniq.len(), plan.items.len(), "duplicate item in plan");

                let dash = build_dashboard(&mut eng.conn, now_ms, 14).unwrap();
                if !metrics.detox_seen.contains(&dash.recommended_detox) {
                    metrics.detox_seen.push(dash.recommended_detox);
                }
                if day <= 19 && dash.recommended_detox == DetoxPrescription::SkipDiscipline {
                    metrics.detox_phase1_had_skip = true;
                }
                if day == 19 {
                    metrics.detox_phase1 = Some(dash.recommended_detox);
                    metrics.bleed_phase1_14d = dash.bleed.iter().map(|b| b.marks_bled).sum();
                    metrics.bleed_phase1_7d = eng
                        .conn
                        .query_row(
                            DETOX_METRICS_SQL,
                            params![now_ms - 7 * MS_PER_DAY_MS],
                            |r| r.get::<_, f64>(0),
                        )
                        .unwrap();
                } else if day == 34 {
                    metrics.detox_phase2 = Some(dash.recommended_detox);
                    metrics.bleed_phase2_14d = dash.bleed.iter().map(|b| b.marks_bled).sum();
                    metrics.bleed_phase2_7d = eng
                        .conn
                        .query_row(
                            DETOX_METRICS_SQL,
                            params![now_ms - 7 * MS_PER_DAY_MS],
                            |r| r.get::<_, f64>(0),
                        )
                        .unwrap();
                } else if day == total_days - 1 {
                    metrics.detox_phase3 = Some(dash.recommended_detox);
                    metrics.plan_sig_final = plan_sig(&plan);
                }

                // Track overdue backlog at days 15, 30, 45, 60 (or end).
                let overdue_now: usize = eng
                    .conn
                    .query_row(
                        "SELECT COUNT(*) FROM fsrs_states WHERE due_at_ms <= ?1",
                        params![now_ms],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap() as usize;
                for (slot, target_day) in [15i64, 30, 45, 59].into_iter().enumerate() {
                    if day == target_day || (total_days == 30 && target_day == 59 && day == 29) {
                        metrics.overdue_days_15_30_45_60[slot] = overdue_now;
                    }
                }

                // Inspect Bucket 1/3/4 telemetry.
                error_topics_7d.retain(|(d, _)| day - *d <= 7);
                let recent_err_topics: HashSet<&str> =
                    error_topics_7d.iter().map(|(_, t)| t.as_str()).collect();
                let wanted_qt = dash.recommended_detox.target_q_type();
                let mut day_topics_seen: HashSet<&str> = HashSet::new();
                for item in &plan.items {
                    let q = q_by_id
                        .get(item.item_id.as_str())
                        .expect("only clean training items may ever be planned");
                    let massed = !day_topics_seen.insert(q.topic_id.as_str());
                    if massed {
                        metrics.same_day_massed_slots += 1;
                    }
                    if seen_ids.contains(&item.item_id) {
                        metrics.repeat_item_slots += 1;
                    }
                    match item.bucket {
                        PlanBucket::DecayRescue => {
                            metrics.b1_slots += 1;
                            if item.rationale.contains("False-mastery")
                                && fm_flagged_items.contains(&item.item_id)
                                && recent_fm_recovered.get(&item.item_id).copied().unwrap_or(0) >= 2
                            {
                                metrics.b1_recovered_fm_slots += 1;
                            }
                        }
                        PlanBucket::RoiFrontier => {
                            metrics.b3_slots += 1;
                            metrics.total_roi_secs += u64::from(item.est_secs);
                            if focus_domains.contains(&q.domain.as_str()) {
                                metrics.focus_roi_secs += u64::from(item.est_secs);
                            }
                        }
                        PlanBucket::Detox => {
                            metrics.b4_slots += 1;
                            metrics.detox_total += 1;
                            if massed {
                                metrics.detox_same_day_massed += 1;
                            }
                            if q.q_type != wanted_qt {
                                metrics.detox_qtype_mismatches += 1;
                            }
                            if recent_err_topics.contains(q.topic_id.as_str()) {
                                metrics.detox_topic_aligned += 1;
                            }
                        }
                        PlanBucket::PrereqRemediation => {
                            metrics.b2_slots += 1;
                        }
                    }
                    day_queue.push((item.item_id.clone(), Some(item.bucket)));
                }
            }
            Strategy::Random | Strategy::NewestFifo => {
                let mut day_topics_seen: HashSet<&str> = HashSet::new();
                for id in build_baseline_queue(
                    strategy,
                    &split.train_questions,
                    &seen_ids,
                    budget_mins,
                    &mut rng_baseline,
                ) {
                    if let Some(q) = q_by_id.get(id.as_str())
                        && !day_topics_seen.insert(q.topic_id.as_str())
                    {
                        metrics.same_day_massed_slots += 1;
                    }
                    if seen_ids.contains(&id) {
                        metrics.repeat_item_slots += 1;
                    }
                    day_queue.push((id, None));
                }
            }
        }

        let eff_thetas = learner.eff_thetas(&split.topics, day as f64);
        for (idx, (qid, _bucket)) in day_queue.into_iter().enumerate() {
            let q = q_by_id[qid.as_str()];
            let ts = now_ms + idx as i64 * 1000;
            let mut rng_ans = crn_answer_rng(seed, day, &q.id);
            let (resp, conf, elapsed_ms, knew, perceived_p) =
                learner.answer_question(q, &eff_thetas, day as f64, true, false, &mut rng_ans);

            let (mut verdict, mut payload) = evaluate_and_schedule_with_policy(
                &eng.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: Some(format!("day_{day:02}")),
                    item_id: &q.id,
                    response: &resp,
                    confidence: conf,
                    elapsed_ms,
                    now_ms: ts,
                    exam_ms: Some(eff_exam_ms),
                },
                cfg.retention_policy,
            )
            .unwrap();

            // NaiveGuess ablation: reward lucky guesses as rating 3 instead of rating 1.
            if matches!(strategy, Strategy::GraterNaiveGuess)
                && verdict.is_correct
                && conf == ConfidenceLevel::Guess
                && let SyncEventPayload::Attempt {
                    ref mut fsrs_rating,
                    ref mut new_stability,
                    ref mut new_stability_fast,
                    ref mut new_difficulty,
                    ref mut next_due_ms,
                    ref prev_state,
                    elapsed_days_f32,
                    ..
                } = payload
            {
                let mem_prev = prev_state.as_ref().map(|s| fsrs::MemoryState {
                    stability: s.stability,
                    stability_fast: s.stability_fast,
                    difficulty: s.difficulty,
                });
                let next = fsrs
                    .next_states_with_elapsed_days(
                        mem_prev,
                        cfg.retention_policy.target(days_left),
                        elapsed_days_f32,
                    )
                    .unwrap()
                    .good;
                *fsrs_rating = 3;
                *new_stability = next.memory.stability;
                *new_stability_fast = next.memory.stability_fast;
                *new_difficulty = next.memory.difficulty;
                let iv = next.interval.max(0.5);
                *next_due_ms = ts + (f64::from(iv) * MS_PER_DAY_MS as f64).round() as i64;
                verdict.fsrs_rating = 3;
                verdict.next_interval_days = iv;
                verdict.next_due_ms = *next_due_ms;
            }

            // Hard exam-clamping assertion for Grater inside 30 days.
            if matches!(strategy, Strategy::Grater) && days_left <= 30 && verdict.fsrs_rating <= 2 {
                let cap = ((days_left as f32) * 0.4).floor().max(1.0);
                assert!(
                    verdict.next_interval_days <= cap + 1e-5,
                    "exam clamp violated on days_left={days_left}: {}",
                    verdict.next_interval_days
                );
            }

            eng.record_event(ts, &payload).unwrap();

            // Error tagging mirrors real user post-mistake behavior.
            if !verdict.is_correct && !verdict.is_skipped {
                let tag = match archetype {
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Nat => {
                        ErrorCategory::SillyCalc
                    }
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Msq => {
                        ErrorCategory::MsqPartial
                    }
                    _ if q.q_type == QuestionType::Nat && rng_ans.gen_range(2) == 0 => {
                        ErrorCategory::SillyCalc
                    }
                    _ => ErrorCategory::ConceptGap,
                };
                eng.record_event(
                    ts + 500,
                    &SyncEventPayload::ErrorTag {
                        attempt_id: verdict.attempt_id.clone(),
                        tag,
                    },
                )
                .unwrap();
                error_topics_7d.push((day, q.topic_id.clone()));
                if tag == ErrorCategory::ConceptGap
                    && first_gap_day.is_none()
                    && let Some(tinfo) = split.topics.get(&q.topic_id)
                    && tinfo
                        .prereqs
                        .iter()
                        .any(|p| split.topics.get(p).is_some_and(|pi| !pi.prereqs.is_empty()))
                {
                    first_gap_day = Some((day, q.topic_id.clone()));
                }
            }

            // Track prereq 1-hop vs 2-hop latency after first 2-hop-capable CONCEPT_GAP.
            if let Some((gday, ref gtopic)) = first_gap_day
                && let Some(tinfo) = split.topics.get(gtopic)
            {
                if metrics.prereq_1hop_hit_day.is_none() && tinfo.prereqs.contains(&q.topic_id) {
                    metrics.prereq_1hop_hit_day = Some(day - gday);
                }
                if metrics.prereq_2hop_hit_day.is_none() {
                    let is_2hop = tinfo.prereqs.iter().any(|p| {
                        split
                            .topics
                            .get(p)
                            .is_some_and(|pi| pi.prereqs.contains(&q.topic_id))
                    });
                    if is_2hop {
                        metrics.prereq_2hop_hit_day = Some(day - gday);
                    }
                }
            }

            // Sticky false_mastery recovery tracking.
            if verdict.false_mastery {
                metrics.false_mastery_total += 1;
                fm_flagged_items.insert(q.id.clone());
                recent_fm_recovered.insert(q.id.clone(), 0);
            } else if fm_flagged_items.contains(&q.id) {
                if verdict.is_correct && conf == ConfidenceLevel::Sure {
                    *recent_fm_recovered.entry(q.id.clone()).or_default() += 1;
                } else {
                    recent_fm_recovered.insert(q.id.clone(), 0);
                }
            }

            if verdict.is_correct && conf == ConfidenceLevel::Guess {
                metrics.lucky_guess_total += 1;
            }
            if !verdict.is_skipped {
                calibration_pairs.push((perceived_p, verdict.is_correct));
            }

            metrics.attempts += 1;
            seen_ids.insert(q.id.clone());
            seen_topics.insert(q.topic_id.clone());
            if q.year >= 2020 {
                seen_2020_ids.insert(q.id.clone());
                if metrics.exhausted_2020_day.is_none()
                    && seen_2020_total > 0
                    && seen_2020_ids.len() >= seen_2020_total
                {
                    metrics.exhausted_2020_day = Some(day);
                }
            }

            learner.learn(
                q,
                day as f64,
                verdict.is_correct,
                verdict.is_skipped,
                knew,
                verdict.false_mastery,
            );
        }

        // Verify replay equivalence after an injected orphan session on mid-prep crash day.
        if verify_replay && day == total_days / 2 {
            eng.record_event(
                now_ms + 900_000,
                &SyncEventPayload::SessionStarted {
                    session_id: "orphan-crash".into(),
                    mode: "DAILY_SPRINT".into(),
                },
            )
            .unwrap();
            let dash_pre = build_dashboard(&mut eng.conn, now_ms + 950_000, 14).unwrap();
            let plan_pre = build_daily_plan_with_config(
                &mut eng.conn,
                &fsrs,
                budget_mins,
                now_ms + 950_000,
                Some(eff_exam_ms),
                cfg,
            )
            .unwrap();
            // Reopen from disk + replay full event log.
            drop(eng);
            eng = StorageEngine::open(&user_path, &split.train_db_path, "exam_sim".into()).unwrap();
            eng.replay_all_events().unwrap();
            let dash_post = build_dashboard(&mut eng.conn, now_ms + 950_000, 14).unwrap();
            let plan_post = build_daily_plan_with_config(
                &mut eng.conn,
                &fsrs,
                budget_mins,
                now_ms + 950_000,
                Some(eff_exam_ms),
                cfg,
            )
            .unwrap();
            assert_eq!(dash_pre, dash_post, "dashboard diverged after crash+replay");
            assert_eq!(plan_pre, plan_post, "plan diverged after crash+replay");
        }
    }

    // Coverage & exam-morning recall evaluation (held-out unseen paper).
    metrics.unique_items = seen_ids.len();
    let total_w: f64 = split.topics.values().map(|t| t.cs_weight).sum();
    let covered_w: f64 = seen_topics
        .iter()
        .filter_map(|id| split.topics.get(id))
        .map(|t| t.cs_weight)
        .sum();
    metrics.syllabus_cov_pct = if total_w > 0.0 {
        100.0 * covered_w / total_w
    } else {
        0.0
    };
    metrics.weighted_exam_recall = learner.weighted_recall(&split.topics, total_days as f64);
    let eff_exam = learner.eff_thetas(&split.topics, total_days as f64);
    if !seen_topics.is_empty() {
        metrics.seen_topic_recall = seen_topics
            .iter()
            .map(|t| eff_exam.get(t).copied().unwrap_or(0.0))
            .sum::<f64>()
            / seen_topics.len() as f64;
    }

    let (brier, ece) = compute_ece(&calibration_pairs);
    metrics.brier_score = brier;
    metrics.ece = ece;

    let exam_score = take_mock_exam_expected(&learner, split, total_days as f64);
    metrics.mock_score = exam_score.net_marks;
    metrics.skip_ev_gain = exam_score.net_marks - exam_score.no_skip_net_marks;
    metrics.exam_breakdown = exam_score;
    metrics
}
