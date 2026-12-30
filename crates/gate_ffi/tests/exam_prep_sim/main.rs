//! End-to-end GATE CS 2027 exam-prep outcome simulation (zero production-code changes).
//!
//! Unlike `t4`/`t5`/`t6` (which use static Bernoulli coin flips), this suite tests
//! whether following `grater` actually achieves the *outcomes* promised by the app:
//!
//! 1. Independent, non-circular learner model (Wixted power-law forgetting,
//!    prerequisite-coupled topic mastery, MSQ/NAT/skip/calibration skills).
//! 2. Held-out GATE CS 2027 mock exam (65 unseen Qs / 100 marks matching real
//!    domain weights) excluded from a temp `train_content.db` so strategies cannot
//!    cheat by memorizing exam items.
//! 3. Six learner archetypes + `focus_subjects` variant compared across five
//!    controlled strategies (`grater`, `random`, `newest_fifo`,
//!    `grater_no_ratchet_no_clamp`, `grater_naive_guess`).
//! 4. Hard outcome assertions + diagnostic telemetry for real-code risks:
//!    sticky `false_mastery_flag` Bucket 1 drag, review avalanche across budgets,
//!    1-hop vs 2-hop prerequisite latency, 2020-2026 clean pool exhaustion day,
//!    Detox topic alignment, and Brier/ECE calibration.
//! 5. Real-clock `gate_ffi` lifecycle smoke covering all user-facing flows.
//!
//! Default `cargo test --workspace` runs the fast 3-seed suite (`< 5s`).
//! Run the exhaustive 20-seed x 4-budget sweep with `make sim-exam`.

mod corpus;
mod journey;
mod learner;
mod rng_stats;
mod sim_engine;
mod surrogate;

use fsrs::FSRS;
use gate_analytics::query_roi;
use gate_domain::{
    AnswerSpec, ConfidenceLevel, DetoxPrescription, MS_PER_DAY_MS, SyncEventPayload,
};
use gate_scheduler::{
    AttemptRequest, RetentionPolicy, SchedulerConfig, UserResponse, evaluate_and_schedule,
};
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, XorShift64};
use std::time::Instant;

use crate::corpus::prepare_corpus_split;
use crate::learner::{Archetype, ForgettingLaw, Learner, Strategy};
use crate::rng_stats::{mean, paired_diff_stats, run_jobs_parallel, spearman_rank_corr, stddev};
use crate::sim_engine::{
    SimMetrics, run_single_sim, run_single_sim_cfg, take_mock_exam, take_mock_exam_expected,
};
use crate::surrogate::run_surrogate_sim;

// ---------- Default fast CI-safe suite ----------

#[test]
fn exam_prep_invariants_and_telemetry() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let seed = 0x1111_u64;
    let archetypes = [
        Archetype::BalancedDisciplined,
        Archetype::OverconfidentFalseMaster,
        Archetype::PrereqGapStudent,
        Archetype::Crammer30mLate,
    ];
    let strategies = [Strategy::Grater, Strategy::Random, Strategy::NewestFifo];
    let jobs: Vec<(Archetype, Strategy)> = archetypes
        .into_iter()
        .flat_map(|a| strategies.into_iter().map(move |s| (a, s)))
        .collect();
    let results = run_jobs_parallel(jobs.len(), |i| {
        let (archetype, strategy) = jobs[i];
        run_single_sim(
            &split,
            archetype,
            strategy,
            archetype.default_budget_mins(),
            seed.wrapping_add((archetype as u64) * 1009),
            &[],
            matches!(strategy, Strategy::Grater)
                && matches!(archetype, Archetype::BalancedDisciplined),
        )
    });

    println!(
        "\n=== Exam-Prep Outcome Telemetry ({}, {} exam Qs / 100m, {} train Qs) ===",
        split.source_label,
        split.exam_questions.len(),
        split.train_questions.len(),
    );
    println!(
        "{:<26} {:<20} {:>8} {:>9} {:>8} {:>7} {:>7} {:>7}",
        "archetype", "strategy", "mock/100", "recall", "cov%", "skipEV", "brier", "ece"
    );

    for ((archetype, strategy), m) in jobs.into_iter().zip(results) {
        println!(
            "{:<26} {:<20} {:>8.1} {:>8.1}% {:>7.1}% {:>+6.2} {:>7.3} {:>7.3}",
            archetype.name(),
            strategy.name(),
            m.mock_score,
            m.weighted_exam_recall * 100.0,
            m.syllabus_cov_pct,
            m.skip_ev_gain,
            m.brier_score,
            m.ece,
        );
        if matches!(strategy, Strategy::Grater) {
            let fm_drag = if m.b1_slots > 0 {
                100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64
            } else {
                0.0
            };
            let detox_overlap = if m.detox_total > 0 {
                100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64
            } else {
                0.0
            };
            println!(
                "  [telemetry] ret={:?} detox={:?} fm_drag={:.1}% ({}/{}) overlap={:.1}% buckets=[{},{},{},{}] massed={}/{} (detox={}/{}) repeats={} overdue={:?} 2020_exhaust={:?} 1hop={:?}d 2hop={:?}d",
                m.retentions_seen,
                m.detox_seen,
                fm_drag,
                m.b1_recovered_fm_slots,
                m.b1_slots,
                detox_overlap,
                m.b1_slots,
                m.b2_slots,
                m.b3_slots,
                m.b4_slots,
                m.same_day_massed_slots,
                m.attempts,
                m.detox_same_day_massed,
                m.detox_total,
                m.repeat_item_slots,
                m.overdue_days_15_30_45_60,
                m.exhausted_2020_day,
                m.prereq_1hop_hit_day,
                m.prereq_2hop_hit_day,
            );
            assert_eq!(m.detox_qtype_mismatches, 0, "detox q_type mismatch");
            assert!(
                !m.retentions_seen.is_empty(),
                "{}: missing retention telemetry",
                archetype.name()
            );
            assert!(
                fm_drag == 0.0,
                "{}: expected zero recovered FM override drag, got {fm_drag:.1}% ({}/{})",
                archetype.name(),
                m.b1_recovered_fm_slots,
                m.b1_slots
            );
            if matches!(archetype, Archetype::OverconfidentFalseMaster) {
                assert!(m.false_mastery_total > 0 && m.b1_slots > 0);
            }
        }
    }
}

#[test]
fn detox_bleed_drop_and_focus_boost_outcomes() {
    let split = prepare_corpus_split(0x2027_0207_9999_AAAA);

    // Run all 4 independent scenarios in parallel across CPU cores.
    let res = run_jobs_parallel(4, |i| match i {
        0 => run_single_sim(
            &split,
            Archetype::RecklessGuesser,
            Strategy::Grater,
            60,
            0x51C1_2027,
            &[],
            false,
        ),
        1 => run_single_sim(
            &split,
            Archetype::MsqWeakCalcSloppy,
            Strategy::Grater,
            60,
            0x4A5C_0A1C,
            &[],
            false,
        ),
        2 => run_single_sim(
            &split,
            Archetype::FocusBoostStudent,
            Strategy::Grater,
            60,
            0xF0C5_0001,
            &[],
            false,
        ),
        _ => run_single_sim(
            &split,
            Archetype::FocusBoostStudent,
            Strategy::Grater,
            60,
            0xF0C5_0001,
            &["os", "coa"],
            false,
        ),
    });
    let rg = &res[0];
    let mc = &res[1];
    let no_focus = &res[2];
    let with_focus = &res[3];

    println!(
        "[detox_feedback] reckless_guesser phase1={:?} (had_skip={}, 7d={:.2}, 14d={:.2}) phase2={:?} (7d={:.2}, 14d={:.2}) seen={:?} aligned={}/{} lucky_guesses={} skip_ev={:+.2}",
        rg.detox_phase1,
        rg.detox_phase1_had_skip,
        rg.bleed_phase1_7d,
        rg.bleed_phase1_14d,
        rg.detox_phase2,
        rg.bleed_phase2_7d,
        rg.bleed_phase2_14d,
        rg.detox_seen,
        rg.detox_topic_aligned,
        rg.detox_total,
        rg.lucky_guess_total,
        rg.skip_ev_gain,
    );
    assert!(
        rg.detox_phase1_had_skip,
        "expected SkipDiscipline during reckless phase 1 (days 0..=19), saw {:?}",
        rg.detox_seen
    );
    assert!(
        rg.bleed_phase2_7d < rg.bleed_phase1_7d,
        "expected 7d bleed drop after adopting skip discipline: {} -> {}",
        rg.bleed_phase1_7d,
        rg.bleed_phase2_7d
    );
    assert_eq!(rg.detox_qtype_mismatches, 0);

    println!(
        "[detox_feedback] msq_calc phase1={:?} (7d={:.2}) phase2={:?} (7d={:.2}) phase3={:?} (14d={:.2}) seen={:?} aligned={}/{}",
        mc.detox_phase1,
        mc.bleed_phase1_7d,
        mc.detox_phase2,
        mc.bleed_phase2_7d,
        mc.detox_phase3,
        mc.bleed_phase2_14d,
        mc.detox_seen,
        mc.detox_topic_aligned,
        mc.detox_total,
    );
    assert_eq!(mc.detox_qtype_mismatches, 0);

    let share_no = no_focus.focus_roi_secs as f64 / no_focus.total_roi_secs.max(1) as f64;
    let share_yes = with_focus.focus_roi_secs as f64 / with_focus.total_roi_secs.max(1) as f64;
    println!(
        "[focus_boost] os+coa ROI share: baseline={:.1}% vs focused={:.1}% (raw query_roi verified separately)",
        share_no * 100.0,
        share_yes * 100.0,
    );
    assert!(
        share_yes > share_no,
        "expected focus_subjects boost to raise os+coa ROI share: {share_yes:.3} <= {share_no:.3}"
    );

    // Verify anti-lucky-guess mastery exclusion & raw query_roi directly on a fresh DB.
    let check_dir = TempDirGuard::new("roi_raw_check");
    let mut eng = StorageEngine::open(
        &check_dir.path().join("u.db"),
        &split.train_db_path,
        "dev".into(),
    )
    .unwrap();
    let now = 1_766_000_000_000i64;
    let q0 = split.train_questions[0].clone();
    let correct_resp = match &q0.answer {
        AnswerSpec::Mcq { alternatives } => UserResponse::Mcq {
            idx: alternatives[0],
        },
        AnswerSpec::Msq { alternatives } => UserResponse::Msq {
            mask: alternatives[0],
        },
        AnswerSpec::Nat { ranges } => UserResponse::Nat { value: ranges[0].0 },
    };
    let (v, p) = evaluate_and_schedule(
        &eng.conn,
        &FSRS::default(),
        &AttemptRequest {
            session_id: None,
            item_id: &q0.id,
            response: &correct_resp,
            confidence: ConfidenceLevel::Guess,
            elapsed_ms: 20_000,
            now_ms: now,
            exam_ms: Some(now + 45 * MS_PER_DAY_MS),
        },
    )
    .unwrap();
    assert_eq!(v.fsrs_rating, 1, "lucky guess must stay rating 1");
    eng.record_event(now, &p).unwrap();
    let roi = query_roi(&mut eng.conn, now, 60).unwrap();
    let row = roi.iter().find(|r| r.topic_id == q0.topic_id).unwrap();
    assert_eq!(
        row.mastery, 0.0,
        "lucky guess must not inflate topic mastery"
    );

    // Verify focus_subjects does NOT distort raw query_roi order.
    let raw_before: Vec<String> = roi.iter().map(|r| r.topic_id.clone()).collect();
    eng.record_event(
        now + 1000,
        &SyncEventPayload::PrefUpdated {
            key: "focus_subjects".into(),
            val_json: r#"["cd","dl"]"#.into(),
        },
    )
    .unwrap();
    let raw_after: Vec<String> = query_roi(&mut eng.conn, now, 60)
        .unwrap()
        .into_iter()
        .map(|r| r.topic_id)
        .collect();
    assert_eq!(raw_before, raw_after);
}

// ---------- Enforced exam-prep gap regression tests ----------

#[test]
fn gap_skip_discipline_shadowing_and_detox_exit() {
    let split = prepare_corpus_split(0x2027_0207_9999_AAAA);
    let rg = run_single_sim(
        &split,
        Archetype::RecklessGuesser,
        Strategy::Grater,
        60,
        0x51C1_2027,
        &[],
        false,
    );
    assert_ne!(
        rg.detox_phase2,
        Some(DetoxPrescription::SkipDiscipline),
        "bleed dropped {:.2} -> {:.2} (7d) yet SkipDiscipline stayed permanently stuck",
        rg.bleed_phase1_7d,
        rg.bleed_phase2_7d
    );
    let mc = run_single_sim(
        &split,
        Archetype::MsqWeakCalcSloppy,
        Strategy::Grater,
        60,
        0x4A5C_0A1C,
        &[],
        false,
    );
    assert!(
        mc.detox_seen.contains(&DetoxPrescription::MsqDeconstructor)
            && mc.detox_seen.contains(&DetoxPrescription::CalcSprint),
        "expected both MsqDeconstructor and CalcSprint, saw {:?}",
        mc.detox_seen
    );
}

#[test]
fn gap_crammer_30m_coverage_vs_fifo() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let g = run_single_sim(
        &split,
        Archetype::Crammer30mLate,
        Strategy::Grater,
        30,
        0xCAFE_3030,
        &[],
        false,
    );
    let f = run_single_sim(
        &split,
        Archetype::Crammer30mLate,
        Strategy::NewestFifo,
        30,
        0xCAFE_3030,
        &[],
        false,
    );
    assert!(
        g.syllabus_cov_pct > f.syllabus_cov_pct,
        "crammer_30m_late coverage: grater {:.1}% <= newest_fifo {:.1}% (overdue={:?})",
        g.syllabus_cov_pct,
        f.syllabus_cov_pct,
        g.overdue_days_15_30_45_60
    );
}

// ---------- Exhaustive 20-seed x 4-budget sweep (`make sim-exam`) ----------

#[test]
fn rao_blackwell_matches_monte_carlo_mock() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let mut rng_init = XorShift64(0xABCD_1234);
    let learner = Learner::new(
        Archetype::OverconfidentFalseMaster,
        ForgettingLaw::WixtedPowerLaw,
        &split.topics,
        &mut rng_init,
    );
    let exact = take_mock_exam_expected(&learner, &split, 30.0);
    let mut samples = Vec::with_capacity(5000);
    for i in 0..5000u64 {
        let mut r = XorShift64(0x5555_0000 + i.wrapping_mul(7919));
        samples.push(take_mock_exam(&learner, &split, 30.0, &mut r).net_marks);
    }
    let mc_mean = mean(&samples);
    let mc_se = stddev(&samples) / (samples.len() as f64).sqrt();
    println!(
        "[rao_blackwell] exact={:.3} mc_mean={:.3} mc_std={:.2} mc_se={:.3} diff={:+.3}",
        exact.net_marks,
        mc_mean,
        stddev(&samples),
        mc_se,
        exact.net_marks - mc_mean
    );
    assert!(
        (exact.net_marks - mc_mean).abs() < 0.35,
        "Rao-Blackwell {:.3} diverged from MC {:.3}",
        exact.net_marks,
        mc_mean
    );
}

#[test]
#[ignore = "3-rung Multi-Fidelity Successive Halving optimizer with dual-learner ground-truth gate"]
fn exam_prep_successive_halving_search() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let archetypes = [
        Archetype::BalancedDisciplined,
        Archetype::RecklessGuesser,
        Archetype::OverconfidentFalseMaster,
        Archetype::MsqWeakCalcSloppy,
        Archetype::PrereqGapStudent,
        Archetype::Crammer30mLate,
    ];
    let policies: &[(&str, RetentionPolicy)] = &[
        (
            "const_0.90",
            RetentionPolicy::Ratchet([0.90, 0.90, 0.90, 0.90]),
        ),
        (
            "gentle_92",
            RetentionPolicy::Ratchet([0.88, 0.90, 0.90, 0.92]),
        ),
        (
            "ratchet_94",
            RetentionPolicy::Ratchet([0.88, 0.90, 0.92, 0.94]),
        ),
        (
            "exp_88_93",
            RetentionPolicy::Exponential {
                min: 0.88,
                max: 0.93,
                tau_days: 21.0,
            },
        ),
    ];

    let mut grid: Vec<(String, SchedulerConfig)> = Vec::new();
    for &repeat_tf in &[0.35, 0.65, 0.95] {
        for &(pname, rpol) in policies {
            for &detox_r in &[0.08, 0.12] {
                for &(p1, p2) in &[(0.50, 0.85), (0.90, 1.30)] {
                    grid.push((
                        format!(
                            "tf={repeat_tf:.2} ret={pname} dtx={detox_r:.2} pr={p1:.1}/{p2:.1}"
                        ),
                        SchedulerConfig {
                            repeat_transfer_factor: repeat_tf,
                            prereq_1hop_boost: p1,
                            prereq_2hop_boost: p2,
                            fm_boost: 2.0,
                            detox_budget_ratio: detox_r,
                            retention_policy: rpol,
                        },
                    ));
                }
            }
        }
    }

    let score_surrogate = |cfgs: &[(String, SchedulerConfig)],
                           seeds: &[u64],
                           budgets: &[u32]|
     -> Vec<(usize, f64, f64, f64)> {
        let base_jobs: Vec<(u32, Archetype, u64)> = budgets
            .iter()
            .flat_map(|&b| {
                archetypes
                    .iter()
                    .flat_map(move |&a| seeds.iter().map(move |&s| (b, a, s)))
            })
            .collect();
        let base_best: Vec<f64> = run_jobs_parallel(base_jobs.len(), |i| {
            let (b, a, s) = base_jobs[i];
            let ss = s.wrapping_add((a as u64) * 1009 + u64::from(b));
            let r = run_surrogate_sim(
                &split,
                a,
                Strategy::Random,
                b,
                ss,
                &SchedulerConfig::DEFAULT,
                ForgettingLaw::WixtedPowerLaw,
            )
            .0;
            let f = run_surrogate_sim(
                &split,
                a,
                Strategy::NewestFifo,
                b,
                ss,
                &SchedulerConfig::DEFAULT,
                ForgettingLaw::WixtedPowerLaw,
            )
            .0;
            r.max(f)
        });
        let mut ranked: Vec<(usize, f64, f64, f64)> = cfgs
            .iter()
            .enumerate()
            .map(|(ci, (_, cfg))| {
                let res = run_jobs_parallel(base_jobs.len(), |i| {
                    let (b, a, s) = base_jobs[i];
                    let ss = s.wrapping_add((a as u64) * 1009 + u64::from(b));
                    let (sc, cov, mass) = run_surrogate_sim(
                        &split,
                        a,
                        Strategy::Grater,
                        b,
                        ss,
                        cfg,
                        ForgettingLaw::WixtedPowerLaw,
                    );
                    (sc - base_best[i], cov, mass)
                });
                let mean_delta = mean(&res.iter().map(|x| x.0).collect::<Vec<_>>());
                let min_cov = res.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
                let mean_mass = mean(&res.iter().map(|x| x.2).collect::<Vec<_>>());
                (ci, mean_delta, min_cov, mean_mass)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked
    };

    // Rung 1: 48 configs x 3 seeds x [30, 60, 90] (in-memory surrogate)
    let r1_t = Instant::now();
    let r1_seeds: Vec<u64> = (0..3u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let r1 = score_surrogate(&grid, &r1_seeds, &[30, 60, 90]);
    let r1_secs = r1_t.elapsed().as_secs_f64();
    println!(
        "\n=== Rung 1 ({} configs x 3 seeds x 3 budgets, surrogate) completed in {:.2}s ===",
        grid.len(),
        r1_secs
    );
    for row in r1.iter().take(6) {
        println!(
            "  #{:<2} {:<56} dBest={:+6.2} minCov={:5.1}% mass={:4.1}%",
            row.0, grid[row.0].0, row.1, row.2, row.3
        );
    }

    // Rung 2: top 12 x 10 seeds x [30, 60, 90, 120] (in-memory surrogate)
    let r2_t = Instant::now();
    let r2_cfgs: Vec<(String, SchedulerConfig)> = r1
        .iter()
        .take(12)
        .map(|&(ci, _, _, _)| grid[ci].clone())
        .collect();
    let r2_seeds: Vec<u64> = (0..10u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let r2 = score_surrogate(&r2_cfgs, &r2_seeds, &[30, 60, 90, 120]);
    let r2_secs = r2_t.elapsed().as_secs_f64();
    println!(
        "\n=== Rung 2 (12 configs x 10 seeds x 4 budgets, surrogate) completed in {:.2}s ===",
        r2_secs
    );
    for row in r2.iter().take(6) {
        println!(
            "  {:<56} dBest={:+6.2} minCov={:5.1}% mass={:4.1}%",
            r2_cfgs[row.0].0, row.1, row.2, row.3
        );
    }

    // Rung 3 (Ground-truth SQLite): top 3 finalists + worst from R2 (for Spearman check)
    // evaluated across 20 seeds x [30, 60, 90, 120] on WixtedPowerLaw, plus winner on Exponential.
    let r3_t = Instant::now();
    let mut r3_cfgs: Vec<(String, SchedulerConfig, f64)> = r2
        .iter()
        .take(3)
        .map(|&(ci, sd, _, _)| (r2_cfgs[ci].0.clone(), r2_cfgs[ci].1, sd))
        .collect();
    if let Some(&(ci, sd, _, _)) = r2.last() {
        r3_cfgs.push((r2_cfgs[ci].0.clone(), r2_cfgs[ci].1, sd));
    }
    let seeds20: Vec<u64> = (0..20u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let budgets = [30u32, 60, 90, 120];
    let mut jobs: Vec<(u32, Archetype, u64)> = Vec::new();
    for &b in &budgets {
        for &a in &archetypes {
            for &s in &seeds20 {
                jobs.push((b, a, s));
            }
        }
    }

    let rand_scores: Vec<f64> = run_jobs_parallel(jobs.len(), |i| {
        let (b, a, s) = jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Random,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            &SchedulerConfig::DEFAULT,
            ForgettingLaw::WixtedPowerLaw,
        )
        .mock_score
    });
    let fifo_scores: Vec<f64> = run_jobs_parallel(jobs.len(), |i| {
        let (b, a, s) = jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::NewestFifo,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            &SchedulerConfig::DEFAULT,
            ForgettingLaw::WixtedPowerLaw,
        )
        .mock_score
    });

    let mut surr_xs = Vec::new();
    let mut sqlite_ys = Vec::new();
    let mut best_winner: Option<(usize, f64, Vec<SimMetrics>)> = None;
    for (ci, (label, cfg, surr_delta)) in r3_cfgs.iter().enumerate() {
        let ms: Vec<SimMetrics> = run_jobs_parallel(jobs.len(), |i| {
            let (b, a, s) = jobs[i];
            run_single_sim_cfg(
                &split,
                a,
                Strategy::Grater,
                b,
                s.wrapping_add((a as u64) * 1009 + u64::from(b)),
                &[],
                false,
                cfg,
                ForgettingLaw::WixtedPowerLaw,
            )
        });
        let gs: Vec<f64> = ms.iter().map(|m| m.mock_score).collect();
        let best_base: Vec<f64> = rand_scores
            .iter()
            .zip(&fifo_scores)
            .map(|(r, f)| r.max(*f))
            .collect();
        let (d_rand, _, ci_rand) = paired_diff_stats(&gs, &rand_scores);
        let (d_fifo, _, ci_fifo) = paired_diff_stats(&gs, &fifo_scores);
        let (d_best, _, ci_best) = paired_diff_stats(&gs, &best_base);
        let mean_mass = mean(
            &ms.iter()
                .map(|m| 100.0 * m.same_day_massed_slots as f64 / m.attempts.max(1) as f64)
                .collect::<Vec<_>>(),
        );
        let mean_dmass = mean(
            &ms.iter()
                .filter(|m| m.detox_total > 0)
                .map(|m| 100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64)
                .collect::<Vec<_>>(),
        );
        println!(
            "\n[Rung 3 SQLite] {label}\n  surr_dBest={surr_delta:+.2} sqlite_dBest={d_best:+.2}±{ci_best:.2} dRand={d_rand:+.2}±{ci_rand:.2} dFifo={d_fifo:+.2}±{ci_fifo:.2} mass={mean_mass:.1}% d_mass={mean_dmass:.1}%"
        );
        surr_xs.push(*surr_delta);
        sqlite_ys.push(d_best);
        if ci < 3 && best_winner.as_ref().is_none_or(|b| d_best > b.1) {
            best_winner = Some((ci, d_best, ms));
        }
    }
    let rho = spearman_rank_corr(&surr_xs, &sqlite_ys);
    let r3_secs = r3_t.elapsed().as_secs_f64();
    let (win_idx, _, win_ms) = best_winner.unwrap();
    let (win_label, win_cfg, _) = &r3_cfgs[win_idx];
    println!(
        "\n=== WINNER: {win_label} (Spearman surr<->SQLite rho={rho:.2}, R1={r1_secs:.1}s, R2={r2_secs:.1}s, R3={r3_secs:.1}s) ==="
    );
    println!(
        "{:<6} {:<26} {:>9} {:>8} {:>7} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "budg",
        "archetype",
        "E[mock]",
        "recall",
        "cov%",
        "dRand",
        "dFifo",
        "massed%",
        "d_mass%",
        "overdue"
    );
    for (bi, &b) in budgets.iter().enumerate() {
        for (ai, &a) in archetypes.iter().enumerate() {
            let start = (bi * archetypes.len() + ai) * seeds20.len();
            let end = start + seeds20.len();
            let g_slice = &win_ms[start..end];
            let gs: Vec<f64> = g_slice.iter().map(|m| m.mock_score).collect();
            let rs = &rand_scores[start..end];
            let fs = &fifo_scores[start..end];
            let (dr, _, _) = paired_diff_stats(&gs, rs);
            let (df, _, _) = paired_diff_stats(&gs, fs);
            let rec = mean(
                &g_slice
                    .iter()
                    .map(|m| m.weighted_exam_recall)
                    .collect::<Vec<_>>(),
            ) * 100.0;
            let cov = mean(
                &g_slice
                    .iter()
                    .map(|m| m.syllabus_cov_pct)
                    .collect::<Vec<_>>(),
            );
            let mass = mean(
                &g_slice
                    .iter()
                    .map(|m| 100.0 * m.same_day_massed_slots as f64 / m.attempts.max(1) as f64)
                    .collect::<Vec<_>>(),
            );
            let dm = mean(
                &g_slice
                    .iter()
                    .filter(|m| m.detox_total > 0)
                    .map(|m| 100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64)
                    .collect::<Vec<_>>(),
            );
            let ov = mean(
                &g_slice
                    .iter()
                    .map(|m| m.overdue_days_15_30_45_60[3] as f64)
                    .collect::<Vec<_>>(),
            );
            println!(
                "{:<4}m  {:<26} {:>9.2} {:>7.1}% {:>6.1}% {:>+7.2} {:>+7.2} {:>7.1}% {:>7.1}% {:>7.1}",
                b,
                a.name(),
                mean(&gs),
                rec,
                cov,
                dr,
                df,
                mass,
                dm,
                ov
            );
        }
    }

    // Dual-learner robustness check: winner vs Random / NewestFifo under EbbinghausExponential.
    let exp_seeds: Vec<u64> = (0..10u64).map(|i| 0xB000_0000 + i * 7919).collect();
    let mut exp_jobs: Vec<(u32, Archetype, u64)> = Vec::new();
    for b in [30u32, 60, 90] {
        for &a in &archetypes {
            for &s in &exp_seeds {
                exp_jobs.push((b, a, s));
            }
        }
    }
    let exp_g: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Grater,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let exp_r: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Random,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let exp_f: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::NewestFifo,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let (edr, _, ecir) = paired_diff_stats(&exp_g, &exp_r);
    let (edf, _, ecif) = paired_diff_stats(&exp_g, &exp_f);
    println!(
        "\n[Dual-Learner EbbinghausExponential, 10 seeds x 3 budgets x 6 arch] dRand={edr:+.2}±{ecir:.2} dFifo={edf:+.2}±{ecif:.2}"
    );
    println!(
        "Successive Halving search completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "targeted 5-seed x [30m, 60m, 90m] verification sweep"]
fn exam_prep_targeted_5seed_verification() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let budgets = [30u32, 60, 90];
    let seeds: Vec<u64> = (0..5u64).map(|i| 0xA000_0000 + i * 7919).collect();

    println!(
        "\n=== Targeted 5-Seed x [30m, 60m, 90m] Verification ({}, {} train Qs, {} exam Qs) ===",
        split.source_label,
        split.train_questions.len(),
        split.exam_questions.len(),
    );
    println!(
        "{:<6} {:<26} {:<13} {:>10} {:>8} {:>7} {:>7} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "budg",
        "archetype",
        "strategy",
        "mock/100",
        "recall",
        "cov%",
        "fm_drag",
        "overlap",
        "massed%",
        "d_mass%",
        "repeat%",
        "overdue"
    );

    for &budget in &budgets {
        for archetype in [
            Archetype::BalancedDisciplined,
            Archetype::RecklessGuesser,
            Archetype::OverconfidentFalseMaster,
            Archetype::MsqWeakCalcSloppy,
            Archetype::PrereqGapStudent,
            Archetype::Crammer30mLate,
        ] {
            for strategy in [Strategy::Grater, Strategy::Random, Strategy::NewestFifo] {
                let results = run_jobs_parallel(seeds.len(), |si| {
                    let seed = seeds[si];
                    run_single_sim(
                        &split,
                        archetype,
                        strategy,
                        budget,
                        seed.wrapping_add((archetype as u64) * 1009 + u64::from(budget)),
                        &[],
                        false,
                    )
                });
                let mut scores = Vec::new();
                let mut recalls = Vec::new();
                let mut covs = Vec::new();
                let mut fm_drags = Vec::new();
                let mut overlaps = Vec::new();
                let mut massed_pcts = Vec::new();
                let mut d_massed_pcts = Vec::new();
                let mut repeat_pcts = Vec::new();
                let mut overdue_end = Vec::new();
                for m in results {
                    scores.push(m.mock_score);
                    recalls.push(m.weighted_exam_recall);
                    covs.push(m.syllabus_cov_pct);
                    if m.b1_slots > 0 {
                        fm_drags.push(100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64);
                    }
                    if m.detox_total > 0 {
                        overlaps.push(100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64);
                        d_massed_pcts
                            .push(100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64);
                    }
                    if m.attempts > 0 {
                        massed_pcts
                            .push(100.0 * m.same_day_massed_slots as f64 / m.attempts as f64);
                        repeat_pcts.push(100.0 * m.repeat_item_slots as f64 / m.attempts as f64);
                    }
                    overdue_end.push(m.overdue_days_15_30_45_60[3] as f64);
                }
                println!(
                    "{:<4}m  {:<26} {:<13} {:>5.1}±{:<4.1} {:>7.1}% {:>6.1}% {:>6.1}% {:>7.1}% {:>7.1}% {:>7.1}% {:>7.1}% {:>7.1}",
                    budget,
                    archetype.name(),
                    strategy.name(),
                    mean(&scores),
                    stddev(&scores),
                    mean(&recalls) * 100.0,
                    mean(&covs),
                    mean(&fm_drags),
                    mean(&overlaps),
                    mean(&massed_pcts),
                    mean(&d_massed_pcts),
                    mean(&repeat_pcts),
                    mean(&overdue_end),
                );
            }
        }
    }
    println!(
        "Targeted 5-seed sweep completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "exhaustive 20-seed x 4-budget sweep; invoke via `make sim-exam`"]
fn exam_prep_exhaustive_monte_carlo_sweep() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let budgets = [30u32, 60, 90, 120];
    let seeds: Vec<u64> = (0..20u64).map(|i| 0xA000_0000 + i * 7919).collect();

    println!(
        "\n=== Exhaustive 20-Seed x 4-Budget Sweep ({}, {} train Qs, {} exam Qs / 100m) ===",
        split.source_label,
        split.train_questions.len(),
        split.exam_questions.len(),
    );
    println!(
        "{:<6} {:<26} {:<20} {:>10} {:>9} {:>8} {:>8} {:>7} {:>10}",
        "budg",
        "archetype",
        "strategy",
        "mock/100",
        "recall",
        "cov%",
        "fm_drag",
        "brier",
        "overdue"
    );

    for &budget in &budgets {
        for archetype in [
            Archetype::BalancedDisciplined,
            Archetype::RecklessGuesser,
            Archetype::OverconfidentFalseMaster,
            Archetype::MsqWeakCalcSloppy,
            Archetype::PrereqGapStudent,
            Archetype::Crammer30mLate,
        ] {
            for strategy in [
                Strategy::Grater,
                Strategy::Random,
                Strategy::NewestFifo,
                Strategy::GraterNoRatchetNoClamp,
                Strategy::GraterNaiveGuess,
            ] {
                let results = run_jobs_parallel(seeds.len(), |si| {
                    let seed = seeds[si];
                    run_single_sim(
                        &split,
                        archetype,
                        strategy,
                        budget,
                        seed.wrapping_add((archetype as u64) * 1009 + u64::from(budget)),
                        &[],
                        false,
                    )
                });
                let mut scores = Vec::new();
                let mut recalls = Vec::new();
                let mut covs = Vec::new();
                let mut fm_drags = Vec::new();
                let mut briers = Vec::new();
                let mut exhaust_days = Vec::new();
                let mut aligned_fracs = Vec::new();
                let mut overdue_end = Vec::new();
                for m in results {
                    scores.push(m.mock_score);
                    recalls.push(m.weighted_exam_recall);
                    covs.push(m.syllabus_cov_pct);
                    briers.push(m.brier_score);
                    if m.b1_slots > 0 {
                        fm_drags.push(100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64);
                    }
                    if let Some(d) = m.exhausted_2020_day {
                        exhaust_days.push(d as f64);
                    }
                    if m.detox_total > 0 {
                        aligned_fracs
                            .push(100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64);
                    }
                    overdue_end.push(m.overdue_days_15_30_45_60[3] as f64);
                }
                println!(
                    "{:<4}m  {:<26} {:<20} {:>5.1}±{:<4.1} {:>8.1}% {:>7.1}% {:>7.1}% {:>7.3} {:>6.1}",
                    budget,
                    archetype.name(),
                    strategy.name(),
                    mean(&scores),
                    stddev(&scores),
                    mean(&recalls) * 100.0,
                    mean(&covs),
                    mean(&fm_drags),
                    mean(&briers),
                    mean(&overdue_end),
                );
                if matches!(strategy, Strategy::Grater) && budget == 60 {
                    println!(
                        "       [60m detail] 2020-26_exhaust_day={:.1} (n={}/{}) detox_topic_overlap={:.1}%",
                        mean(&exhaust_days),
                        exhaust_days.len(),
                        seeds.len(),
                        mean(&aligned_fracs),
                    );
                }
            }
        }
    }
    println!(
        "Exhaustive sweep completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}
