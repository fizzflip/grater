//! Non-circular learner model (Wixted power-law forgetting + topic/item state).

use gate_domain::{AnswerSpec, ConfidenceLevel, QuestionType};
use gate_scheduler::UserResponse;
use gate_test_support::XorShift64;
use std::collections::{BTreeMap, HashMap};

use crate::corpus::{QuestionInfo, TopicInfo};
use crate::rng_stats::{rand_f64, rand_normal};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Archetype {
    BalancedDisciplined,
    RecklessGuesser,
    OverconfidentFalseMaster,
    MsqWeakCalcSloppy,
    PrereqGapStudent,
    Crammer30mLate,
    FocusBoostStudent,
}

impl Archetype {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::BalancedDisciplined => "balanced_disciplined",
            Self::RecklessGuesser => "reckless_guesser",
            Self::OverconfidentFalseMaster => "overconfident_false_master",
            Self::MsqWeakCalcSloppy => "msq_weak_calc_sloppy",
            Self::PrereqGapStudent => "prereq_gap_student",
            Self::Crammer30mLate => "crammer_30m_late",
            Self::FocusBoostStudent => "focus_boost_student",
        }
    }

    pub(crate) fn days(self) -> i64 {
        match self {
            Self::Crammer30mLate | Self::FocusBoostStudent => 30,
            _ => 60,
        }
    }

    pub(crate) fn default_budget_mins(self) -> u32 {
        match self {
            Self::Crammer30mLate => 30,
            _ => 60,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Strategy {
    Grater,
    Random,
    NewestFifo,
    GraterNoRatchetNoClamp,
    GraterNaiveGuess,
}

impl Strategy {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Grater => "grater",
            Self::Random => "random",
            Self::NewestFifo => "newest_fifo",
            Self::GraterNoRatchetNoClamp => "no_ratchet_no_clamp",
            Self::GraterNaiveGuess => "naive_guess",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForgettingLaw {
    /// Primary independent model: Wixted power-law forgetting + stronger episodic trace.
    WixtedPowerLaw,
    /// Robustness check: Ebbinghaus exponential forgetting + weaker episodic trace.
    EbbinghausExponential,
}

impl ForgettingLaw {
    pub(crate) fn retained(self, dt: f64, tau_days: f64) -> f64 {
        match self {
            Self::WixtedPowerLaw => (1.0 + dt / tau_days.max(0.5)).powf(-0.40),
            Self::EbbinghausExponential => (-dt / (tau_days.max(0.5) * 1.4)).exp(),
        }
    }

    pub(crate) fn episodic_weight(self) -> f64 {
        match self {
            Self::WixtedPowerLaw => 0.45,
            Self::EbbinghausExponential => 0.15,
        }
    }
}

#[derive(Clone)]
pub(crate) struct TopicMemory {
    pub(crate) peak_theta: f64,
    pub(crate) tau_days: f64,
    pub(crate) last_day: f64,
    pub(crate) ever_studied: bool,
}

impl TopicMemory {
    pub(crate) fn current_theta(&self, day: f64, law: ForgettingLaw) -> f64 {
        const FLOOR: f64 = 0.08;
        let dt = (day - self.last_day).max(0.0);
        let retained = law.retained(dt, self.tau_days);
        (FLOOR + (self.peak_theta - FLOOR) * retained).clamp(FLOOR, 0.98)
    }
}

#[derive(Clone)]
pub(crate) struct EpisodicTrace {
    pub(crate) strength: f64,
    pub(crate) tau_days: f64,
    pub(crate) last_day: f64,
}

impl EpisodicTrace {
    pub(crate) fn recall(&self, day: f64) -> f64 {
        let dt = (day - self.last_day).max(0.0);
        (self.strength * (1.0 + dt / self.tau_days.max(0.5)).powf(-0.45)).clamp(0.0, 1.0)
    }
}

pub(crate) struct Learner {
    pub(crate) law: ForgettingLaw,
    pub(crate) topic_mem: HashMap<String, TopicMemory>,
    pub(crate) episodic: HashMap<String, EpisodicTrace>,
    pub(crate) msq_skill: f64,
    pub(crate) nat_calc_skill: f64,
    pub(crate) speed_skill: f64,
    pub(crate) skip_threshold: f64,
    pub(crate) calibration_bias: f64,
}

impl Learner {
    pub(crate) fn new(
        archetype: Archetype,
        law: ForgettingLaw,
        topics: &BTreeMap<String, TopicInfo>,
        rng: &mut XorShift64,
    ) -> Self {
        let mut topic_mem = HashMap::new();
        for (tid, info) in topics {
            let mut init_theta = 0.25 + rand_f64(rng) * 0.28; // U[0.25, 0.53]
            if matches!(archetype, Archetype::PrereqGapStudent) {
                if info.prereqs.is_empty() || matches!(info.domain.as_str(), "dl" | "pds" | "em") {
                    init_theta = 0.12 + rand_f64(rng) * 0.10; // weak foundations
                } else {
                    init_theta = 0.48 + rand_f64(rng) * 0.12;
                }
            } else if matches!(archetype, Archetype::OverconfidentFalseMaster) {
                init_theta = 0.20 + rand_f64(rng) * 0.22;
            }
            topic_mem.insert(
                tid.clone(),
                TopicMemory {
                    peak_theta: init_theta,
                    tau_days: 7.0 + rand_f64(rng) * 4.0,
                    last_day: 0.0,
                    ever_studied: false,
                },
            );
        }

        let (msq_skill, nat_calc_skill, speed_skill, skip_threshold, calibration_bias) =
            match archetype {
                Archetype::BalancedDisciplined => (0.85, 0.85, 1.0, 0.28, 0.02),
                Archetype::RecklessGuesser => (0.82, 0.82, 0.90, 0.0, 0.05),
                Archetype::OverconfidentFalseMaster => (0.80, 0.80, 0.95, 0.18, 0.34),
                Archetype::MsqWeakCalcSloppy => (0.30, 0.88, 1.05, 0.30, 0.02),
                Archetype::PrereqGapStudent => (0.82, 0.82, 1.02, 0.28, 0.03),
                Archetype::Crammer30mLate => (0.78, 0.78, 1.10, 0.25, 0.06),
                Archetype::FocusBoostStudent => (0.84, 0.84, 1.0, 0.28, 0.02),
            };
        Self {
            law,
            topic_mem,
            episodic: HashMap::new(),
            msq_skill,
            nat_calc_skill,
            speed_skill,
            skip_threshold,
            calibration_bias,
        }
    }

    /// Computes prerequisite-coupled effective understanding across up to 3 hops.
    pub(crate) fn eff_thetas(
        &self,
        topics: &BTreeMap<String, TopicInfo>,
        day: f64,
    ) -> HashMap<String, f64> {
        let raw: HashMap<String, f64> = self
            .topic_mem
            .iter()
            .map(|(k, v)| (k.clone(), v.current_theta(day, self.law)))
            .collect();
        let mut eff = raw.clone();
        for _ in 0..3 {
            let prev = eff.clone();
            for (tid, info) in topics {
                if info.prereqs.is_empty() {
                    continue;
                }
                let sum: f64 = info
                    .prereqs
                    .iter()
                    .map(|p| prev.get(p).copied().unwrap_or(0.5))
                    .sum();
                let mean_p = sum / info.prereqs.len() as f64;
                let base = raw.get(tid).copied().unwrap_or(0.2);
                eff.insert(tid.clone(), base * (0.55 + 0.45 * mean_p));
            }
        }
        eff
    }

    /// Answers a question. On held-out exam day, `allow_episodic = false`.
    pub(crate) fn answer_question(
        &self,
        q: &QuestionInfo,
        eff_thetas: &HashMap<String, f64>,
        day: f64,
        allow_episodic: bool,
        force_no_skip: bool,
        rng: &mut XorShift64,
    ) -> (
        UserResponse,
        ConfidenceLevel,
        u64,
        bool, /*knew*/
        f64,  /*perceived_p*/
    ) {
        let eff = eff_thetas.get(&q.topic_id).copied().unwrap_or(0.25);
        let type_skill = match q.q_type {
            QuestionType::Mcq => 1.0,
            QuestionType::Msq => self.msq_skill,
            QuestionType::Nat => self.nat_calc_skill,
        };
        let diff_factor = match q.difficulty {
            1 | 2 => 1.08,
            3 => 1.0,
            _ => 0.90,
        };
        let p_concept = (eff * type_skill * diff_factor).clamp(0.02, 0.95);
        let p_ep = if allow_episodic {
            self.episodic.get(&q.id).map_or(0.0, |e| e.recall(day))
        } else {
            0.0
        };
        let p_know =
            (1.0 - (1.0 - p_concept) * (1.0 - self.law.episodic_weight() * p_ep)).clamp(0.02, 0.97);

        let perceived_p =
            (p_know + self.calibration_bias + rand_normal(rng) * 0.13).clamp(0.0, 1.0);
        let conf = if perceived_p >= 0.65 {
            ConfidenceLevel::Sure
        } else if perceived_p >= 0.35 {
            ConfidenceLevel::Fifty
        } else {
            ConfidenceLevel::Guess
        };

        // Only MCQ carries negative marking; skip when EV is negative under learner's discipline.
        if !force_no_skip
            && q.q_type == QuestionType::Mcq
            && q.neg_marks < 0.0
            && perceived_p < self.skip_threshold
        {
            let elapsed_ms = ((q.expected_secs as f64) * 0.35 * 1000.0).max(5_000.0) as u64;
            return (UserResponse::Skipped, conf, elapsed_ms, false, perceived_p);
        }

        let knew = rand_f64(rng) < p_know;
        let guess_rate = match q.q_type {
            QuestionType::Mcq => 0.25,
            QuestionType::Msq => 0.067,
            QuestionType::Nat => 0.0,
        };
        let make_correct = knew || rand_f64(rng) < guess_rate;
        let resp = match (&q.answer, make_correct) {
            (AnswerSpec::Mcq { alternatives }, true) => UserResponse::Mcq {
                idx: alternatives[0],
            },
            (AnswerSpec::Mcq { alternatives }, false) => UserResponse::Mcq {
                idx: (0u8..4).find(|i| !alternatives.contains(i)).unwrap_or(4),
            },
            (AnswerSpec::Msq { alternatives }, true) => UserResponse::Msq {
                mask: alternatives[0],
            },
            (AnswerSpec::Msq { alternatives }, false) => UserResponse::Msq {
                mask: (1u8..16).find(|m| !alternatives.contains(m)).unwrap_or(0),
            },
            (AnswerSpec::Nat { ranges }, true) => UserResponse::Nat { value: ranges[0].0 },
            (AnswerSpec::Nat { ranges }, false) => {
                let hi = ranges
                    .iter()
                    .map(|(_, h)| *h)
                    .fold(f64::NEG_INFINITY, f64::max);
                UserResponse::Nat { value: hi + 42.0 }
            }
        };
        let speed_mult = (self.speed_skill * (0.75 + rand_f64(rng) * 0.65)).clamp(0.45, 2.0);
        let elapsed_ms = ((q.expected_secs as f64) * speed_mult * 1000.0) as u64;
        (resp, conf, elapsed_ms, knew, perceived_p)
    }

    pub(crate) fn learn(
        &mut self,
        q: &QuestionInfo,
        day: f64,
        is_correct: bool,
        is_skipped: bool,
        knew: bool,
        false_mastery: bool,
    ) {
        let tm = self.topic_mem.get_mut(&q.topic_id).expect("topic exists");
        let dt = (day - tm.last_day).max(0.0);
        let r_now = self.law.retained(dt, tm.tau_days);
        let cur = tm.current_theta(day, self.law);
        tm.ever_studied = true;

        // Scale mastery gain by problem depth/time-on-task (90s 1m vs 165s 2m)
        // so no strategy can Goodhart-hack learning by exclusively picking 90s items.
        let effort = (q.expected_secs as f64 / 130.0).clamp(0.5, 1.8);
        if is_skipped {
            // Brief worked-solution glance: tiny gain, no spacing-effect tau boost.
            tm.peak_theta = (cur + (1.0 - cur) * 0.015 * effort).clamp(0.08, 0.98);
            tm.last_day = day;
            return;
        }

        if is_correct && knew {
            // Desirable difficulty bonus peaks when recalling moderately decayed material.
            let dd = if dt < 0.5 {
                0.45
            } else if (0.35..=0.88).contains(&r_now) {
                1.35
            } else if r_now < 0.35 {
                1.15
            } else {
                0.85
            };
            tm.peak_theta = (cur + (1.0 - cur) * 0.11 * dd * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.55 * dd * effort)).min(365.0);
        } else if is_correct && !knew {
            // Lucky guess yields minimal true learning.
            tm.peak_theta = (cur + (1.0 - cur) * 0.015 * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.04 * effort)).min(365.0);
        } else {
            // Mistake + worked solution review (hypercorrection bump on SURE errors).
            let bump = if false_mastery { 0.095 } else { 0.068 };
            tm.peak_theta = (cur + (1.0 - cur) * bump * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.14 * effort)).min(365.0);
        }
        tm.last_day = day;

        let ep = self.episodic.entry(q.id.clone()).or_insert(EpisodicTrace {
            strength: 0.0,
            tau_days: 3.0,
            last_day: day,
        });
        let ep_dt = (day - ep.last_day).max(0.0);
        if is_correct && knew {
            ep.strength = (ep.strength + 0.40).min(1.0);
            if ep_dt >= 0.5 {
                ep.tau_days = (ep.tau_days * 1.8).min(180.0);
            }
        } else {
            ep.strength = (ep.strength + 0.25).min(0.85);
        }
        ep.last_day = day;

        match q.q_type {
            QuestionType::Msq => {
                self.msq_skill = (self.msq_skill + (1.0 - self.msq_skill) * 0.05).min(0.95);
            }
            QuestionType::Nat => {
                self.nat_calc_skill =
                    (self.nat_calc_skill + (1.0 - self.nat_calc_skill) * 0.05).min(0.95);
            }
            QuestionType::Mcq => {}
        }
    }

    /// Weighted latent mastery across the 100-mark syllabus (exam-morning recall proxy).
    pub(crate) fn weighted_recall(&self, topics: &BTreeMap<String, TopicInfo>, day: f64) -> f64 {
        let eff = self.eff_thetas(topics, day);
        let mut w_sum = 0.0;
        let mut score = 0.0;
        for (tid, t) in topics {
            if t.cs_weight <= 0.0 {
                continue;
            }
            w_sum += t.cs_weight;
            score += t.cs_weight * eff.get(tid).copied().unwrap_or(0.0);
        }
        if w_sum > 0.0 { score / w_sum } else { 0.0 }
    }
}
