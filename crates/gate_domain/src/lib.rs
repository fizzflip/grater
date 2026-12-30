//! Pure domain types shared across grater's Rust crates.
//!
//! No enum or struct ends in `Kind` (flutter_rust_bridge v2 codegen collision).

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Milliseconds in one UTC day; shared by scheduler, analytics and simulations.
pub const MS_PER_DAY_MS: i64 = 86_400_000;
/// Maximum UTF-8 character length allowed for a per-question personal revision note.
pub const MAX_QUESTION_NOTE_CHARS: usize = 500;
/// Minimum non-skipped attempts before automatically recording the Baseline checkpoint.
pub const BASELINE_CHECKPOINT_ATTEMPTS: u32 = 10;
/// Retrievability cutoff for marking an active topic as mastered in Syllabus progress.
pub const TOPIC_MASTERED_THRESHOLD: f64 = 0.75;

/// Speed-ratio cutoff separating fast from slow attempts (`elapsed_ms / expected_ms`).
pub const SPEED_RATIO_SLOW_THRESHOLD: f64 = 1.10;
/// Accuracy cutoff separating high- from low-accuracy diagnostic quadrants.
pub const QUADRANT_ACC_THRESHOLD: f64 = 0.70;
/// Minimum non-skipped attempts required before classifying a topic into a quadrant.
pub const QUADRANT_MIN_ATTEMPTS: u32 = 3;
/// Locked FSRS-7 desired retention target across all horizons.
pub const DEFAULT_TARGET_RETENTION: f32 = 0.90;
/// Bounded planning horizon (days) used when no exam date is configured.
pub const DEFAULT_UNSET_EXAM_HORIZON_DAYS: i64 = 180;

/// Computes whole days until the target exam (bounded default when unset).
#[must_use]
pub fn days_to_exam_horizon(exam_ms: Option<i64>, now_ms: i64) -> i64 {
    match exam_ms {
        Some(target_ms) => {
            (target_ms.saturating_sub(now_ms) as f64 / MS_PER_DAY_MS as f64).floor() as i64
        }
        None => DEFAULT_UNSET_EXAM_HORIZON_DAYS,
    }
}

/// Overflow-safe exact comparison for `elapsed_ms / expected_ms > 1.10`.
#[must_use]
pub fn is_over_time_ratio(elapsed_ms: u64, expected_ms: u64) -> bool {
    expected_ms > 0 && u128::from(elapsed_ms) * 10 > u128::from(expected_ms) * 11
}

/// Detox prescription thresholds shared by `gate_analytics` and `gate_scheduler`.
pub const DETOX_MIN_BLEED: f64 = 3.0;
pub const DETOX_MIN_MCQ_N: i64 = 6;
/// Fraction of attempted MCQ marks lost to negative marking (~30% wrong rate at -1/3 penalty).
pub const DETOX_BLEED_MARK_RATIO: f64 = 0.10;
pub const DETOX_RECKLESS_MIN_WRONG: i64 = 3;
pub const DETOX_RECKLESS_MIN_BLEED: f64 = 1.5;
pub const DETOX_MSQ_MIN_N: i64 = 4;
pub const DETOX_MSQ_MAX_ACC: f64 = 0.55;
pub const DETOX_CALC_MIN_WRONG: i64 = 5;

/// Typed 7-day aggregate metrics consumed by [`classify_detox`] across
/// `gate_analytics` and `gate_scheduler` (eliminates brittle positional tuples).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DetoxMetrics {
    pub total_bleed: f64,
    pub msq_n: i64,
    pub msq_acc: f64,
    pub wrong_n: i64,
    pub calc_errs: i64,
    pub mcq_n: i64,
    pub mcq_marks_possible: f64,
    pub reckless_wrong: i64,
}

impl DetoxMetrics {
    /// Dimensionless fraction of attempted MCQ marks lost to negative penalties.
    #[must_use]
    pub fn bleed_mark_ratio(&self) -> f64 {
        if self.mcq_marks_possible > 0.0 {
            self.total_bleed / self.mcq_marks_possible
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DetoxPrescription {
    SkipDiscipline,
    MsqDeconstructor,
    CalcSprint,
    SpeedLadder,
}

impl DetoxPrescription {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SkipDiscipline => "SKIP_DISCIPLINE",
            Self::MsqDeconstructor => "MSQ_DECONSTRUCTOR",
            Self::CalcSprint => "CALC_SPRINT",
            Self::SpeedLadder => "SPEED_LADDER",
        }
    }

    /// Question type served by the daily planner's Detox bucket for this prescription.
    #[must_use]
    pub fn target_q_type(&self) -> QuestionType {
        match self {
            Self::MsqDeconstructor => QuestionType::Msq,
            Self::CalcSprint => QuestionType::Nat,
            Self::SkipDiscipline | Self::SpeedLadder => QuestionType::Mcq,
        }
    }
}

/// Pure 4-branch detox classifier shared by `gate_analytics` and `gate_scheduler`.
///
/// `SkipDiscipline` is scale-invariant: it triggers either on an elevated MCQ
/// negative-marking bleed rate (`total_bleed >= 3.0`, `mcq_n >= 6`,
/// `total_bleed / mcq_marks_possible >= 0.10`) or a reckless-guessing pattern
/// (`reckless_wrong >= 3 && total_bleed >= 1.5`).
/// Priority: `SkipDiscipline`, then `MsqDeconstructor` (`n >= 4 && acc < 0.55`),
/// then `CalcSprint` (`wrong >= 5 && calc_errs >= 25%`), else `SpeedLadder`.
#[must_use]
pub fn classify_detox(m: &DetoxMetrics) -> DetoxPrescription {
    // Guard against IEEE-754 summation-order drift (e.g., 9 * (1/3) = 2.9999999999999996)
    // between SQLite `gate_storage::DETOX_METRICS_SQL` and `gate_analytics::build_dashboard`'s single pass.
    const EPS: f64 = 1e-9;
    let high_bleed_rate = m.total_bleed + EPS >= DETOX_MIN_BLEED
        && m.mcq_n >= DETOX_MIN_MCQ_N
        && m.bleed_mark_ratio() + EPS >= DETOX_BLEED_MARK_RATIO;
    let reckless_pattern = m.reckless_wrong >= DETOX_RECKLESS_MIN_WRONG
        && m.total_bleed + EPS >= DETOX_RECKLESS_MIN_BLEED;
    if high_bleed_rate || reckless_pattern {
        DetoxPrescription::SkipDiscipline
    } else if m.msq_n >= DETOX_MSQ_MIN_N && m.msq_acc < DETOX_MSQ_MAX_ACC {
        DetoxPrescription::MsqDeconstructor
    } else if m.wrong_n >= DETOX_CALC_MIN_WRONG && m.calc_errs.saturating_mul(4) >= m.wrong_n {
        DetoxPrescription::CalcSprint
    } else {
        DetoxPrescription::SpeedLadder
    }
}

/// Current Unix timestamp in milliseconds, clamped to `0..=i64::MAX`.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

/// Splits a generated question Markdown file into trimmed `### Prompt` and
/// `### Solution` bodies (requires LF text with `### Prompt` before `### Solution`).
pub fn split_question_md(raw: &str) -> Result<(&str, &str)> {
    let body = raw
        .strip_prefix("---\n")
        .and_then(|s| s.find("\n---\n").map(|i| &s[i + 5..]))
        .context("question Markdown missing YAML frontmatter")?;
    let p_start = body.find("### Prompt\n").context("missing ### Prompt")? + "### Prompt\n".len();
    let rel = body[p_start..]
        .find("### Solution\n")
        .context("missing ### Solution")?;
    let p_end = p_start + rel;
    let s_start = p_end + "### Solution\n".len();
    Ok((body[p_start..p_end].trim(), body[s_start..].trim()))
}

// ---------- Syllabus DAG ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyllabusFile {
    pub version: String,
    pub paper: String,
    pub topics: Vec<TopicDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicDef {
    pub id: String,
    pub domain: String,
    #[serde(default)]
    pub title: Option<String>,
    pub weight: f64,
    pub mins: u32,
    #[serde(default)]
    pub prereqs: Vec<String>,
    #[serde(default)]
    pub deprecated_2027: bool,
}

// ---------- Enums ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QuestionType {
    Mcq,
    Msq,
    Nat,
}

impl QuestionType {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Mcq => "MCQ",
            Self::Msq => "MSQ",
            Self::Nat => "NAT",
        }
    }
}

impl std::str::FromStr for QuestionType {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "MCQ" => Ok(Self::Mcq),
            "MSQ" => Ok(Self::Msq),
            "NAT" => Ok(Self::Nat),
            other => bail!("invalid question type: {other}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConfidenceLevel {
    Sure,
    Fifty,
    Guess,
}

impl ConfidenceLevel {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sure => "SURE",
            Self::Fifty => "FIFTY",
            Self::Guess => "GUESS",
        }
    }
}

impl std::str::FromStr for ConfidenceLevel {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "SURE" => Ok(Self::Sure),
            "FIFTY" => Ok(Self::Fifty),
            "GUESS" => Ok(Self::Guess),
            other => bail!("invalid confidence level: {other}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionMode {
    DailySprint,
    TopicDrill,
    FullCbt,
    Detox,
}

impl SessionMode {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DailySprint => "DAILY_SPRINT",
            Self::TopicDrill => "TOPIC_DRILL",
            Self::FullCbt => "FULL_CBT",
            Self::Detox => "DETOX",
        }
    }
}

impl std::str::FromStr for SessionMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "DAILY_SPRINT" => Ok(Self::DailySprint),
            "TOPIC_DRILL" => Ok(Self::TopicDrill),
            "FULL_CBT" => Ok(Self::FullCbt),
            "DETOX" => Ok(Self::Detox),
            other => bail!("invalid session mode: {other}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCategory {
    ConceptGap,
    ForgotFormula,
    SillyCalc,
    Misread,
    MsqPartial,
    TimePressure,
}

impl ErrorCategory {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ConceptGap => "CONCEPT_GAP",
            Self::ForgotFormula => "FORGOT_FORMULA",
            Self::SillyCalc => "SILLY_CALC",
            Self::Misread => "MISREAD",
            Self::MsqPartial => "MSQ_PARTIAL",
            Self::TimePressure => "TIME_PRESSURE",
        }
    }
}

impl std::str::FromStr for ErrorCategory {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "CONCEPT_GAP" => Ok(Self::ConceptGap),
            "FORGOT_FORMULA" => Ok(Self::ForgotFormula),
            "SILLY_CALC" => Ok(Self::SillyCalc),
            "MISREAD" => Ok(Self::Misread),
            "MSQ_PARTIAL" => Ok(Self::MsqPartial),
            "TIME_PRESSURE" => Ok(Self::TimePressure),
            other => bail!("invalid error tag: {other}"),
        }
    }
}

/// Provenance of the answer used for grading a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AnswerTier {
    /// official_answer present AND verification_status == official_key_matched
    Official,
    /// derived by upstream contributors, no official key located
    Derived,
    /// catalogued key/solution discrepancy; shown but never graded by default
    Discrepancy,
    /// out of GATE 2027 syllabus
    Excluded,
}

impl AnswerTier {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Official => "OFFICIAL",
            Self::Derived => "DERIVED",
            Self::Discrepancy => "DISCREPANCY",
            Self::Excluded => "EXCLUDED",
        }
    }
}

// ---------- Answer specification ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AnswerSpec {
    /// Accepted 0-based option indices (A=0, B=1, C=2, D=3).
    /// Official keys occasionally list dual accepted answers such as "C OR D".
    Mcq { alternatives: Vec<u8> },
    /// Each u8 is an accepted option bitmask (A=1, B=2, C=4, D=8).
    /// Official MSQ keys occasionally list "A, C, D or C, D".
    Msq { alternatives: Vec<u8> },
    /// Inclusive accepted numerical ranges. Official NAT keys can list
    /// alternatives such as "13.3 to 13.3 OR 13.5 to 13.5".
    Nat { ranges: Vec<(f64, f64)> },
}

impl AnswerSpec {
    /// Human-readable canonical answer string for post-submit review.
    #[must_use]
    pub fn format_display(&self) -> String {
        fn letter(idx: u8) -> String {
            match idx {
                0 => "A".into(),
                1 => "B".into(),
                2 => "C".into(),
                3 => "D".into(),
                other => other.to_string(),
            }
        }
        fn format_num(v: f64) -> String {
            let v = if v == 0.0 { 0.0 } else { v };
            if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
                format!("{:.0}", v.round())
            } else {
                format!("{v}")
            }
        }
        match self {
            Self::Mcq { alternatives } => {
                let parts: Vec<String> = alternatives.iter().map(|&i| letter(i)).collect();
                format!("Option {}", parts.join(" or "))
            }
            Self::Msq { alternatives } => {
                let mut groups = Vec::with_capacity(alternatives.len());
                let mut single_bit = false;
                for &mask in alternatives {
                    let letters: Vec<&str> = ["A", "B", "C", "D"]
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| ((mask >> i) & 1) == 1)
                        .map(|(_, s)| s)
                        .collect();
                    if alternatives.len() == 1 && letters.len() == 1 {
                        single_bit = true;
                    }
                    groups.push(letters.join(", "));
                }
                let prefix = if single_bit { "Option" } else { "Options" };
                format!("{prefix} {}", groups.join(" or "))
            }
            Self::Nat { ranges } => {
                let parts: Vec<String> = ranges
                    .iter()
                    .map(|&(lo, hi)| {
                        if (lo - hi).abs() < 1e-9 {
                            format_num(lo)
                        } else {
                            format!("{} to {}", format_num(lo), format_num(hi))
                        }
                    })
                    .collect();
                parts.join(" or ")
            }
        }
    }
}

/// Returns true for marks-to-all keys, which must be dropped from the graded bank.
#[must_use]
pub fn is_mta(raw: &str) -> bool {
    let s = raw.trim().to_uppercase();
    s.is_empty() || s == "MTA" || s == "MARKS TO ALL"
}

/// Parse an official IIT answer key string into an AnswerSpec.
/// Returns an error for MTA, which must be dropped from the graded bank.
pub fn parse_official_answer(q_type: QuestionType, raw: &str) -> Result<AnswerSpec> {
    if is_mta(raw) {
        bail!("MTA / empty answer is not gradeable: {raw}");
    }
    let s = raw.trim().to_uppercase();

    match q_type {
        QuestionType::Mcq => {
            let mut alts = Vec::new();
            for part in s.split(" OR ") {
                let idx = match part.trim() {
                    "A" => 0,
                    "B" => 1,
                    "C" => 2,
                    "D" => 3,
                    _ => bail!("invalid MCQ answer: {raw}"),
                };
                alts.push(idx);
            }
            alts.sort_unstable();
            alts.dedup();
            Ok(AnswerSpec::Mcq { alternatives: alts })
        }
        QuestionType::Msq => {
            let mut alts = Vec::new();
            for part in s.split(" OR ") {
                let mut mask = 0u8;
                for tok in part
                    .split(|c: char| matches!(c, ',' | ';') || c.is_whitespace())
                    .filter(|t| !t.is_empty())
                {
                    let bit = match tok {
                        "A" => 1 << 0,
                        "B" => 1 << 1,
                        "C" => 1 << 2,
                        "D" => 1 << 3,
                        _ => bail!("invalid MSQ option '{tok}' in: {raw}"),
                    };
                    mask |= bit;
                }
                if mask == 0 {
                    bail!("invalid MSQ alternative in: {raw}");
                }
                alts.push(mask);
            }
            if alts.is_empty() {
                bail!("invalid MSQ answer: {raw}");
            }
            alts.sort_unstable();
            alts.dedup();
            Ok(AnswerSpec::Msq { alternatives: alts })
        }
        QuestionType::Nat => {
            let mut ranges = Vec::new();
            for part in s.split(" OR ") {
                let part = part.trim();
                let range = if let Some((lo, hi)) = part.split_once(':') {
                    // 2016 keys use "11.0 : 11.0"
                    (lo.trim().parse::<f64>()?, hi.trim().parse::<f64>()?)
                } else if let Some(pos) = part.to_ascii_lowercase().find("to") {
                    // Tolerates "13.3 to 13.3" and "26 to26"
                    (
                        part[..pos].trim().parse::<f64>()?,
                        part[pos + 2..].trim().parse::<f64>()?,
                    )
                } else {
                    let v: f64 = part.parse()?;
                    (v, v)
                };
                if !range.0.is_finite() || !range.1.is_finite() || range.0 > range.1 {
                    bail!("invalid NAT range in: {raw}");
                }
                ranges.push(range);
            }
            if ranges.is_empty() {
                bail!("invalid NAT answer: {raw}");
            }
            Ok(AnswerSpec::Nat { ranges })
        }
    }
}

// ---------- Pre-compiled render AST ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum AstBlock {
    Heading {
        level: u8,
        inlines: Vec<InlineNode>,
    },
    Paragraph {
        inlines: Vec<InlineNode>,
    },
    DisplayMath {
        tex: String,
        fallback_asset_id: Option<String>,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    BulletList {
        items: Vec<Vec<InlineNode>>,
    },
    Callout {
        style: String,
        blocks: Vec<AstBlock>,
    },
    Table {
        headers: Vec<Vec<InlineNode>>,
        rows: Vec<Vec<Vec<InlineNode>>>,
    },
    AssetImage {
        asset_id: String,
        alt: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum InlineNode {
    Text { v: String },
    Strong { children: Vec<InlineNode> },
    Emphasis { children: Vec<InlineNode> },
    InlineCode { v: String },
    InlineMath { tex: String },
    LineBreak,
}

// ---------- Sync event payload ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryStateSnapshot {
    pub stability: f32,
    pub stability_fast: f32,
    pub difficulty: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SyncEventPayload {
    #[serde(rename_all = "snake_case")]
    Attempt {
        attempt_id: String,
        session_id: Option<String>,
        item_id: String,
        topic_id: String,
        q_type: QuestionType,
        marks: u8,
        score_delta: f64,
        is_correct: bool,
        is_skipped: bool,
        elapsed_ms: u64,
        expected_ms: u64,
        confidence: ConfidenceLevel,
        fsrs_rating: u8,
        /// Prior FSRS-7 state, retained so history can be re-simulated with new parameters.
        prev_state: Option<MemoryStateSnapshot>,
        elapsed_days_f32: f32,
        new_stability: f32,
        new_stability_fast: f32,
        new_difficulty: f32,
        next_due_ms: i64,
    },
    ErrorTag {
        attempt_id: String,
        tag: ErrorCategory,
    },
    PrefUpdated {
        key: String,
        val_json: String,
    },
    #[serde(rename_all = "snake_case")]
    SessionStarted {
        session_id: String,
        mode: String,
    },
    #[serde(rename_all = "snake_case")]
    SessionFinished {
        session_id: String,
        total_score: f64,
        neg_bleed: f64,
    },
    #[serde(rename_all = "snake_case")]
    BookmarkSet {
        item_id: String,
        bookmarked: bool,
    },
    #[serde(rename_all = "snake_case")]
    QuestionNoteSet {
        item_id: String,
        note_text: String,
    },
    #[serde(rename_all = "snake_case")]
    CheckpointSaved {
        checkpoint_id: String,
        label: String,
        is_baseline: bool,
        attempts_n: u32,
        snapshot_json: String,
    },
}

impl SyncEventPayload {
    #[must_use]
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::Attempt { .. } => "ATTEMPT",
            Self::ErrorTag { .. } => "ERROR_TAG",
            Self::PrefUpdated { .. } => "PREF",
            Self::SessionStarted { .. } => "SESSION_STARTED",
            Self::SessionFinished { .. } => "SESSION_FINISHED",
            Self::BookmarkSet { .. } => "BOOKMARK_SET",
            Self::QuestionNoteSet { .. } => "QUESTION_NOTE_SET",
            Self::CheckpointSaved { .. } => "CHECKPOINT_SAVED",
        }
    }
}

#[cfg(test)]
mod tests;
