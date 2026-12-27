//! Response grading and objective FSRS-7 auto-rating.

use gate_domain::{AnswerSpec, ConfidenceLevel};
use serde::{Deserialize, Serialize};

const SLOW_RATIO_THRESHOLD: f64 = 1.4;
const FAST_RATIO_THRESHOLD: f64 = 0.7;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UserResponse {
    Skipped,
    Mcq { idx: u8 },
    Msq { mask: u8 },
    Nat { value: f64 },
}

/// Grade a response against an AnswerSpec. `neg_marks` is stored negative (e.g. -1/3).
pub fn grade_response(
    answer: &AnswerSpec,
    response: &UserResponse,
    marks: u8,
    neg_marks: f64,
) -> (bool, bool, f64) {
    if matches!(response, UserResponse::Skipped) {
        return (false, true, 0.0);
    }
    let correct = match (answer, response) {
        (AnswerSpec::Mcq { alternatives }, UserResponse::Mcq { idx }) => alternatives.contains(idx),
        (AnswerSpec::Msq { alternatives }, UserResponse::Msq { mask }) => {
            alternatives.contains(mask)
        }
        (AnswerSpec::Nat { ranges }, UserResponse::Nat { value }) => {
            value.is_finite() && ranges.iter().any(|(lo, hi)| value >= lo && value <= hi)
        }
        _ => false,
    };
    let safe_neg = if neg_marks.is_finite() {
        neg_marks.min(0.0)
    } else {
        0.0
    };
    let delta = if correct { f64::from(marks) } else { safe_neg };
    (correct, false, delta)
}

/// Objective FSRS rating derived from correctness, confidence and time ratio.
/// Returns `(rating 1..=4, false_mastery)`.
#[must_use]
pub fn auto_fsrs_rating(
    is_correct: bool,
    confidence: ConfidenceLevel,
    elapsed_ms: u64,
    expected_ms: u64,
) -> (u8, bool) {
    let ratio = elapsed_ms as f64 / expected_ms.max(1) as f64;
    match (is_correct, confidence) {
        (false, ConfidenceLevel::Sure) => (1, true), // high-risk false mastery
        (false, _) => (1, false),
        (true, ConfidenceLevel::Guess) => (1, false), // never reward lucky guesses
        (true, ConfidenceLevel::Fifty) => (2, false),
        (true, ConfidenceLevel::Sure) if ratio > SLOW_RATIO_THRESHOLD => (2, false),
        (true, ConfidenceLevel::Sure) if ratio < FAST_RATIO_THRESHOLD => (4, false),
        (true, ConfidenceLevel::Sure) => (3, false),
    }
}
