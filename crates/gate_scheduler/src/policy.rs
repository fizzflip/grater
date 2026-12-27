//! Exam-countdown desired-retention policy and scheduler hyperparameters.

use gate_domain::DEFAULT_TARGET_RETENTION;

/// Exam-countdown desired-retention policy for FSRS-7 scheduling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RetentionPolicy {
    /// Discrete step function indexed by `(>60, 22..=60, 7..=21, <=6)` days to exam.
    Ratchet([f32; 4]),
    /// Smooth exponential horizon curve: `min + (max - min) * exp(-days / tau_days)`.
    Exponential { min: f32, max: f32, tau_days: f32 },
}

impl RetentionPolicy {
    #[must_use]
    pub fn target(self, days_to_exam: i64) -> f32 {
        match self {
            Self::Ratchet([far, mid, near, final_wk]) => match days_to_exam {
                d if d > 60 => far,
                22..=60 => mid,
                7..=21 => near,
                _ => final_wk,
            },
            Self::Exponential { min, max, tau_days } => {
                let d = days_to_exam.max(0) as f32;
                (min + (max - min) * (-d / tau_days.max(1.0)).exp()).clamp(min, max)
            }
        }
    }
}

/// Interpretable policy parameters shared by the SQLite planner and fast in-memory surrogate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SchedulerConfig {
    /// Transfer fraction for repeating a previously seen non-FM item vs an unseen item.
    pub repeat_transfer_factor: f64,
    /// Boost added to weak 1-hop prerequisites (`mastery < 0.75`) of recent `CONCEPT_GAP` topics.
    pub prereq_1hop_boost: f64,
    /// Boost added to weak 2-hop roots (`mastery < 0.50`) of recent `CONCEPT_GAP` topics.
    pub prereq_2hop_boost: f64,
    /// Priority multiplier for unrecovered false-mastery items (`WRONG + SURE`, < 2x `Correct + SURE`).
    pub fm_boost: f64,
    /// Fraction of daily budget reserved for Detox items obeying the global topic matroid.
    pub detox_budget_ratio: f64,
    /// Exam-countdown retention policy used for `evaluate_and_schedule` and `DailyPlan`.
    pub retention_policy: RetentionPolicy,
}

impl SchedulerConfig {
    /// Locked via 3-rung Multi-Fidelity Successive Halving (`exam_prep_successive_halving_search`):
    /// Spearman `surr <-> SQLite rho = 1.00`, paired 20-seed `dBest = +4.34±0.19`,
    /// `dRand = +4.98±0.21`, `dFifo = +6.41±0.27`, dual-learner `EbbinghausExponential`
    /// `dRand = +4.36±0.68`, `dFifo = +4.57±1.05`.
    pub const DEFAULT: Self = Self {
        repeat_transfer_factor: 0.95,
        prereq_1hop_boost: 0.90,
        prereq_2hop_boost: 1.30,
        fm_boost: 2.0,
        detox_budget_ratio: 0.08,
        retention_policy: RetentionPolicy::Ratchet([
            DEFAULT_TARGET_RETENTION,
            DEFAULT_TARGET_RETENTION,
            DEFAULT_TARGET_RETENTION,
            DEFAULT_TARGET_RETENTION,
        ]),
    };
}

/// Exam-countdown retention target derived from [`SchedulerConfig::DEFAULT`].
#[must_use]
pub fn target_retention(days_to_exam: i64) -> f32 {
    SchedulerConfig::DEFAULT
        .retention_policy
        .target(days_to_exam)
}
