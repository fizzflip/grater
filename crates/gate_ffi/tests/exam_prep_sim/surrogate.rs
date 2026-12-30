//! Fast in-memory surrogate simulation mirroring `gate_scheduler` policy.

use fsrs::{FSRS, MemoryState};
use gate_domain::{
    ConfidenceLevel, DetoxMetrics, DetoxPrescription, ErrorCategory, MS_PER_DAY_MS, QuestionType,
    classify_detox, is_over_time_ratio,
};
use gate_scheduler::{
    DetoxPlanInput, ItemPlanInput, PREREQ_2HOP_MASTERY_THRESHOLD, SchedulerConfig, TopicFsrsState,
    TopicPlanInput, advance_topic_memory, auto_fsrs_rating, delta_r_at_exam, grade_response,
    score_and_select_plan, topic_delta_r_at_exam,
};
use gate_test_support::XorShift64;
use std::collections::{HashMap, HashSet};

use crate::corpus::{CorpusSplit, QuestionInfo};
use crate::learner::{Archetype, ForgettingLaw, Learner, Strategy};
use crate::rng_stats::crn_answer_rng;
use crate::sim_engine::{build_baseline_queue, take_mock_exam_expected};

pub(crate) fn run_surrogate_sim(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    cfg: &SchedulerConfig,
    law: ForgettingLaw,
) -> (
    f64, /*mock_score*/
    f64, /*cov_pct*/
    f64, /*massed_pct*/
) {
    struct SurrAttempt {
        ts: i64,
        topic_id: String,
        q_type: QuestionType,
        marks: u8,
        score_delta: f64,
        is_correct: bool,
        is_skipped: bool,
        confidence: ConfidenceLevel,
        error_tag: Option<ErrorCategory>,
        elapsed_ms: u64,
        expected_ms: u64,
    }

    let fsrs = FSRS::default();
    let mut rng_init = XorShift64(seed ^ 0x1111_0001);
    let mut rng_baseline = XorShift64(seed ^ 0xB45E_0001);
    let mut learner = Learner::new(archetype, law, &split.topics, &mut rng_init);
    let q_by_id: HashMap<&str, &QuestionInfo> = split
        .train_questions
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();

    let total_days = archetype.days();
    let base_ms = 1_766_000_000_000i64;
    let mut item_states: HashMap<&str, (MemoryState, i64, bool, u8)> = HashMap::new(); // (mem, last_ms, fm_sticky, fm_ok_streak)
    let mut topic_states: HashMap<&str, TopicFsrsState> = HashMap::new();
    let mut attempts: Vec<SurrAttempt> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_topics: HashSet<&str> = HashSet::new();
    let mut total_slots = 0usize;
    let mut massed_slots = 0usize;

    for day in 0..total_days {
        let now_ms = base_ms + day * MS_PER_DAY_MS;
        let days_left = total_days - day;
        match (archetype, day) {
            (Archetype::RecklessGuesser, 20) => learner.skip_threshold = 0.30,
            (Archetype::MsqWeakCalcSloppy, 21) => {
                learner.msq_skill = 0.90;
                learner.nat_calc_skill = 0.25;
            }
            (Archetype::MsqWeakCalcSloppy, 41) => learner.nat_calc_skill = 0.92,
            _ => {}
        }
        if matches!(archetype, Archetype::Crammer30mLate) && (day % 7 == 2 || day % 7 == 5) {
            continue;
        }
        let since_7d = now_ms - 7 * MS_PER_DAY_MS;
        attempts.retain(|a| a.ts >= since_7d);

        let queue: Vec<String> = match strategy {
            Strategy::Grater => {
                let desired_r = cfg.retention_policy.target(days_left);
                let mut topic_inputs: HashMap<String, TopicPlanInput> =
                    HashMap::with_capacity(split.topics.len());
                for (tid, info) in &split.topics {
                    if info.cs_weight <= 0.0 {
                        continue;
                    }
                    let (r_now, delta_r_exam) = topic_delta_r_at_exam(
                        &fsrs,
                        topic_states.get(tid.as_str()).copied(),
                        now_ms,
                        days_left,
                    )
                    .unwrap();
                    topic_inputs.insert(
                        tid.clone(),
                        TopicPlanInput {
                            domain: info.domain.clone(),
                            cs_weight: info.cs_weight,
                            est_study_mins: info.est_study_mins,
                            focus_boosted: false,
                            prereq_boost: 0.0,
                            prereq_for: None,
                            prereq_label: "Foundation drill",
                            r_now,
                            delta_r_exam,
                        },
                    );
                }
                let mut gaps: HashSet<&str> = HashSet::new();
                for a in &attempts {
                    if a.error_tag == Some(ErrorCategory::ConceptGap) {
                        gaps.insert(a.topic_id.as_str());
                    }
                }
                for g in gaps {
                    if let Some(info) = split.topics.get(g) {
                        for p1 in &info.prereqs {
                            let p1_r = topic_inputs.get(p1).map_or(0.0, |t| t.r_now);
                            if p1_r >= 0.75 {
                                continue;
                            }
                            if let Some(p1_info) = split.topics.get(p1) {
                                for p2 in &p1_info.prereqs {
                                    if p2 != g
                                        && topic_inputs.get(p2).is_some_and(|t| {
                                            t.r_now < PREREQ_2HOP_MASTERY_THRESHOLD
                                        })
                                        && let Some(ti) = topic_inputs.get_mut(p2)
                                        && cfg.prereq_2hop_boost > ti.prereq_boost
                                    {
                                        ti.prereq_boost = cfg.prereq_2hop_boost;
                                        ti.prereq_for = Some(g.to_string());
                                        ti.prereq_label = "Deep foundation drill";
                                    }
                                }
                            }
                            if let Some(ti) = topic_inputs.get_mut(p1)
                                && cfg.prereq_1hop_boost > ti.prereq_boost
                            {
                                ti.prereq_boost = cfg.prereq_1hop_boost;
                                ti.prereq_for = Some(g.to_string());
                                ti.prereq_label = "Foundation drill";
                            }
                        }
                    }
                }

                let mut dm = DetoxMetrics::default();
                let mut msq_ok = 0i64;
                for a in &attempts {
                    if a.is_skipped {
                        continue;
                    }
                    if a.score_delta < 0.0 {
                        dm.total_bleed += -a.score_delta;
                        if a.confidence == ConfidenceLevel::Guess {
                            dm.reckless_wrong += 1;
                        }
                    }
                    match a.q_type {
                        QuestionType::Mcq => {
                            dm.mcq_n += 1;
                            dm.mcq_marks_possible += f64::from(a.marks);
                        }
                        QuestionType::Msq => {
                            dm.msq_n += 1;
                            if a.is_correct {
                                msq_ok += 1;
                            }
                        }
                        QuestionType::Nat => {}
                    }
                    if !a.is_correct {
                        dm.wrong_n += 1;
                        if a.error_tag == Some(ErrorCategory::SillyCalc) {
                            dm.calc_errs += 1;
                        }
                    }
                }
                dm.msq_acc = if dm.msq_n > 0 {
                    msq_ok as f64 / dm.msq_n as f64
                } else {
                    1.0
                };
                let prescription = classify_detox(&dm);
                let target_q_type = prescription.target_q_type();
                let mut cmap: HashMap<&str, f64> = HashMap::new();
                for a in &attempts {
                    if a.is_skipped {
                        continue;
                    }
                    let v = match prescription {
                        DetoxPrescription::SkipDiscipline if a.score_delta < 0.0 => -a.score_delta,
                        DetoxPrescription::MsqDeconstructor
                            if a.q_type == QuestionType::Msq && !a.is_correct =>
                        {
                            1.0
                        }
                        DetoxPrescription::CalcSprint
                            if a.error_tag == Some(ErrorCategory::SillyCalc) =>
                        {
                            1.0
                        }
                        DetoxPrescription::SpeedLadder
                            if a.expected_ms > 0
                                && is_over_time_ratio(a.elapsed_ms, a.expected_ms) =>
                        {
                            1.0
                        }
                        _ => 0.0,
                    };
                    if v > 0.0 {
                        *cmap.entry(a.topic_id.as_str()).or_default() += v;
                    }
                }
                let mut culprits: Vec<(&str, f64)> = cmap.into_iter().collect();
                culprits.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));

                let mut candidates = Vec::with_capacity(split.train_questions.len());
                for q in &split.train_questions {
                    if !topic_inputs.contains_key(&q.topic_id) {
                        continue;
                    }
                    let (is_seen, elapsed, r_now, delta, active_fm) =
                        match item_states.get(q.id.as_str()) {
                            Some(&(ms, last_ms, fm_sticky, streak)) => {
                                let el = ((now_ms.saturating_sub(last_ms) as f32)
                                    / (MS_PER_DAY_MS as f32))
                                    .max(0.0);
                                let fm = fm_sticky && streak < 2;
                                let (rn, dl) = if fm || el >= 0.75 {
                                    delta_r_at_exam(&fsrs, ms, el, days_left, desired_r).unwrap()
                                } else {
                                    (fsrs.current_retrievability(ms, el).clamp(0.0, 1.0), 0.0)
                                };
                                (true, el, rn, dl, fm)
                            }
                            None => (false, 0.0, 0.0, 0.0, false),
                        };
                    candidates.push(ItemPlanInput {
                        item_id: q.id.clone(),
                        topic_id: q.topic_id.clone(),
                        domain: q.domain.clone(),
                        q_type: q.q_type,
                        year: q.year,
                        est_secs: q.expected_secs,
                        is_seen,
                        item_elapsed_days: elapsed,
                        r_item_now: r_now,
                        delta_r_item_exam: delta,
                        active_fm,
                    });
                }
                let detox = DetoxPlanInput {
                    prescription,
                    target_q_type,
                    reason: String::new(),
                    culprit_topics: culprits.into_iter().map(|(t, _)| t.to_string()).collect(),
                };
                score_and_select_plan(
                    cfg,
                    budget_mins,
                    days_left,
                    desired_r,
                    &topic_inputs,
                    &candidates,
                    &detox,
                )
                .items
                .into_iter()
                .map(|i| i.item_id)
                .collect()
            }
            Strategy::Random | Strategy::NewestFifo => build_baseline_queue(
                strategy,
                &split.train_questions,
                &seen_ids,
                budget_mins,
                &mut rng_baseline,
            ),
            _ => unreachable!(),
        };

        let eff_thetas = learner.eff_thetas(&split.topics, day as f64);
        let mut day_topics: HashSet<&str> = HashSet::new();
        for (idx, qid) in queue.into_iter().enumerate() {
            let q = q_by_id[qid.as_str()];
            total_slots += 1;
            if !day_topics.insert(q.topic_id.as_str()) {
                massed_slots += 1;
            }
            let ts = now_ms + idx as i64 * 1000;
            let mut rng_ans = crn_answer_rng(seed, day, &q.id);
            let (resp, conf, elapsed_ms, knew, _) =
                learner.answer_question(q, &eff_thetas, day as f64, true, false, &mut rng_ans);
            let (is_correct, is_skipped, score_delta) =
                grade_response(&q.answer, &resp, q.marks, q.neg_marks);
            let expected_ms = u64::from(q.expected_secs) * 1000;
            let (fsrs_rating, false_mastery) = if is_skipped {
                (1, false)
            } else {
                auto_fsrs_rating(is_correct, conf, elapsed_ms, expected_ms)
            };
            let prev = item_states.get(q.id.as_str()).copied();
            let (prev_mem, el_days, fm_sticky, streak) = match prev {
                Some((ms, last_ms, fm, st)) => (
                    Some(ms),
                    ((ts.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32)).max(0.0),
                    fm,
                    st,
                ),
                None => (None, 0.0, false, 0),
            };
            let desired_r = cfg.retention_policy.target(days_left);
            if let Ok(next) = fsrs.next_states_with_elapsed_days(prev_mem, desired_r, el_days) {
                let chosen = match fsrs_rating {
                    1 => next.again,
                    2 => next.hard,
                    3 => next.good,
                    _ => next.easy,
                };
                let next_fm = fm_sticky || false_mastery;
                let next_streak = if is_skipped {
                    streak
                } else if is_correct && conf == ConfidenceLevel::Sure {
                    streak.saturating_add(1)
                } else {
                    0
                };
                item_states.insert(q.id.as_str(), (chosen.memory, ts, next_fm, next_streak));
            }
            if !is_skipped {
                let next_t = advance_topic_memory(
                    &fsrs,
                    topic_states.get(q.topic_id.as_str()).copied(),
                    ts,
                    fsrs_rating,
                    is_correct,
                )
                .unwrap();
                topic_states.insert(q.topic_id.as_str(), next_t);
            }
            let error_tag = if !is_correct && !is_skipped {
                Some(match archetype {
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
                })
            } else {
                None
            };
            attempts.push(SurrAttempt {
                ts,
                topic_id: q.topic_id.clone(),
                q_type: q.q_type,
                marks: q.marks,
                score_delta,
                is_correct,
                is_skipped,
                confidence: conf,
                error_tag,
                elapsed_ms,
                expected_ms,
            });
            seen_ids.insert(q.id.clone());
            seen_topics.insert(q.topic_id.as_str());
            learner.learn(q, day as f64, is_correct, is_skipped, knew, false_mastery);
        }
    }

    let total_w: f64 = split.topics.values().map(|t| t.cs_weight).sum();
    let covered_w: f64 = seen_topics
        .iter()
        .filter_map(|id| split.topics.get(*id))
        .map(|t| t.cs_weight)
        .sum();
    let cov = if total_w > 0.0 {
        100.0 * covered_w / total_w
    } else {
        0.0
    };
    let massed_pct = if total_slots > 0 {
        100.0 * massed_slots as f64 / total_slots as f64
    } else {
        0.0
    };
    let score = take_mock_exam_expected(&learner, split, total_days as f64).net_marks;
    (score, cov, massed_pct)
}
