//! Pure domain types shared across grater's Rust crates.
//!
//! No enum or struct ends in `Kind` (flutter_rust_bridge v2 codegen collision).

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Milliseconds in one UTC day; shared by scheduler, analytics and simulations.
pub const MS_PER_DAY_MS: i64 = 86_400_000;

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

/// Shared 7-day aggregate metrics query matching [`DetoxMetrics`] field order.
/// Parameter `?1` is `since_7d_ms`.
pub const DETOX_METRICS_SQL: &str = "SELECT
    COALESCE(ABS(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 THEN score_delta ELSE 0.0 END)), 0.0),
    COALESCE(SUM(CASE WHEN q_type = 'MSQ' AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(AVG(CASE WHEN q_type = 'MSQ' AND is_skipped = 0 THEN is_correct END), 1.0),
    COALESCE(SUM(CASE WHEN is_correct = 0 AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN is_correct = 0 AND is_skipped = 0 AND error_tag = 'SILLY_CALC' THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN q_type = 'MCQ' AND is_skipped = 0 THEN 1 ELSE 0 END), 0),
    COALESCE(SUM(CASE WHEN q_type = 'MCQ' AND is_skipped = 0 THEN marks ELSE 0 END), 0.0),
    COALESCE(SUM(CASE WHEN is_skipped = 0 AND score_delta < 0 AND confidence = 'GUESS' THEN 1 ELSE 0 END), 0)
 FROM attempts
 WHERE attempted_at_ms >= ?1";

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
    pub fn target_q_type(&self) -> &'static str {
        match self {
            Self::MsqDeconstructor => "MSQ",
            Self::CalcSprint => "NAT",
            Self::SkipDiscipline | Self::SpeedLadder => "MCQ",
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
    // between SQLite `DETOX_METRICS_SQL` and `gate_analytics::build_dashboard`'s single pass.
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
/// `### Solution` bodies (tolerant of section ordering and CRLF-free LF text).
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mcq_and_reject_mta() {
        assert_eq!(
            parse_official_answer(QuestionType::Mcq, "B").unwrap(),
            AnswerSpec::Mcq {
                alternatives: vec![1]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Mcq, "C OR D").unwrap(),
            AnswerSpec::Mcq {
                alternatives: vec![2, 3]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Mcq, "c or d").unwrap(),
            AnswerSpec::Mcq {
                alternatives: vec![2, 3]
            }
        );
        assert!(parse_official_answer(QuestionType::Mcq, "MTA").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "Marks to All").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "E").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "A, B").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "A/B").is_err());
    }

    #[test]
    fn parse_msq_alternatives() {
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "A;C").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![5]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "A; A").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![1]
            }
        );
        // "A, C, D or C, D" -> masks A|C|D = 13 and C|D = 12
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "A, C, D or C, D").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![12, 13]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "B,C,D").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![14]
            }
        );
        for bad in [
            "AB", "A; E", "A; BOGUS", "APPLE", "", "MTA", "A, C OR ", "OR A", "A/B",
        ] {
            assert!(
                parse_official_answer(QuestionType::Msq, bad).is_err(),
                "expected MSQ error for {bad:?}"
            );
        }
    }

    #[test]
    fn parse_nat_multiple_ranges() {
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "13.3 to 13.3 OR 13.5 to 13.5").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(13.3, 13.3), (13.5, 13.5)]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "7").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(7.0, 7.0)]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "-5 to -2").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(-5.0, -2.0)]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "1e-3 to 2e-3").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(1e-3, 2e-3)]
            }
        );
        // Upstream 2016 keys use colon ranges; CS-2019-Q28 prints "26 to26".
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "11.0 : 11.0").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(11.0, 11.0)]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "-11.0 : -11.0").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(-11.0, -11.0)]
            }
        );
        assert_eq!(
            parse_official_answer(QuestionType::Nat, "26 to26").unwrap(),
            AnswerSpec::Nat {
                ranges: vec![(26.0, 26.0)]
            }
        );
        for bad in [
            "9 to 2",
            "-2 to -5",
            "10 to 5 OR 1 to 2",
            "1 to 2 to 3",
            "NaN",
            "inf",
            "-inf to 0",
            "abc",
            "",
            "MTA",
        ] {
            assert!(
                parse_official_answer(QuestionType::Nat, bad).is_err(),
                "expected NAT error for {bad:?}"
            );
        }
    }

    #[test]
    fn serde_roundtrip_for_persisted_json() {
        let spec =
            parse_official_answer(QuestionType::Nat, "13.3 to 13.3 OR 13.5 to 13.5").unwrap();
        let json = serde_json::to_string(&spec).unwrap();
        assert_eq!(serde_json::from_str::<AnswerSpec>(&json).unwrap(), spec);

        let event = SyncEventPayload::Attempt {
            attempt_id: "a1".into(),
            session_id: None,
            item_id: "q1".into(),
            topic_id: "coa.cache_mem".into(),
            q_type: QuestionType::Mcq,
            marks: 2,
            score_delta: 2.0,
            is_correct: true,
            is_skipped: false,
            elapsed_ms: 85_000,
            expected_ms: 165_000,
            confidence: ConfidenceLevel::Sure,
            fsrs_rating: 3,
            prev_state: Some(MemoryStateSnapshot {
                stability: 3.0,
                stability_fast: 2.4,
                difficulty: 5.0,
            }),
            elapsed_days_f32: 0.5,
            new_stability: 4.0,
            new_stability_fast: 3.2,
            new_difficulty: 5.0,
            next_due_ms: 1_766_100_000_000,
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: SyncEventPayload = serde_json::from_str(&json).unwrap();
        match back {
            SyncEventPayload::Attempt {
                elapsed_days_f32,
                prev_state,
                ..
            } => {
                assert_eq!(elapsed_days_f32, 0.5);
                assert_eq!(prev_state.unwrap().stability_fast, 2.4);
            }
            _ => panic!("wrong event variant"),
        }

        let err_tag = SyncEventPayload::ErrorTag {
            attempt_id: "a1".into(),
            tag: ErrorCategory::MsqPartial,
        };
        let err_json = serde_json::to_string(&err_tag).unwrap();
        assert!(matches!(
            serde_json::from_str::<SyncEventPayload>(&err_json).unwrap(),
            SyncEventPayload::ErrorTag {
                tag: ErrorCategory::MsqPartial,
                ..
            }
        ));

        let pref = SyncEventPayload::PrefUpdated {
            key: "exam_date".into(),
            val_json: "\"2027-02-07\"".into(),
        };
        let pref_json = serde_json::to_string(&pref).unwrap();
        assert!(matches!(
            serde_json::from_str::<SyncEventPayload>(&pref_json).unwrap(),
            SyncEventPayload::PrefUpdated { key, .. } if key == "exam_date"
        ));

        let inlines = vec![
            InlineNode::Text { v: "hello".into() },
            InlineNode::Strong {
                children: vec![InlineNode::InlineMath { tex: "x^2".into() }],
            },
            InlineNode::Emphasis {
                children: vec![InlineNode::InlineCode { v: "int*".into() }],
            },
            InlineNode::LineBreak,
        ];
        let blocks = vec![
            AstBlock::Heading {
                level: 2,
                inlines: inlines.clone(),
            },
            AstBlock::Paragraph {
                inlines: inlines.clone(),
            },
            AstBlock::DisplayMath {
                tex: "\\sum_{i=1}^n i".into(),
                fallback_asset_id: Some("deadbeef".into()),
            },
            AstBlock::CodeBlock {
                lang: "c".into(),
                code: "return 0;".into(),
            },
            AstBlock::BulletList {
                items: vec![inlines.clone()],
            },
            AstBlock::Callout {
                style: "trap".into(),
                blocks: vec![AstBlock::Paragraph {
                    inlines: inlines.clone(),
                }],
            },
            AstBlock::Table {
                headers: vec![inlines.clone()],
                rows: vec![vec![inlines]],
            },
            AstBlock::AssetImage {
                asset_id: "abc123".into(),
                alt: "crop".into(),
            },
        ];
        let blocks_json = serde_json::to_string(&blocks).unwrap();
        let blocks_back: Vec<AstBlock> = serde_json::from_str(&blocks_json).unwrap();
        assert_eq!(blocks_back.len(), 8);

        let syl_json = r#"{
            "version": "2027.1",
            "paper": "CS",
            "topics": [
                {"id": "ga.quant", "domain": "ga", "weight": 5.5, "mins": 45},
                {"id": "coa.mag_disk", "domain": "coa", "title": "Disk", "weight": 0.0, "mins": 15, "prereqs": ["ga.quant"], "deprecated_2027": true}
            ]
        }"#;
        let syl: SyllabusFile = serde_json::from_str(syl_json).unwrap();
        assert_eq!(syl.topics.len(), 2);
        assert!(syl.topics[1].deprecated_2027);
        assert!(syl.topics[0].prereqs.is_empty());
        assert_eq!(syl.topics[1].title.as_deref(), Some("Disk"));
        let syl_round = serde_json::to_string(&syl).unwrap();
        assert_eq!(
            serde_json::from_str::<SyllabusFile>(&syl_round)
                .unwrap()
                .topics
                .len(),
            2
        );
    }

    #[test]
    fn all_upstream_official_answers_parse() {
        // Runs when the read-only gate-pyq fixture is present locally; skipped in CI.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../gate-pyq/data/questions.json");
        if !path.exists() {
            return;
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
        let (mut mcq, mut msq, mut nat, mut mta) = (0usize, 0usize, 0usize, 0usize);
        for row in rows {
            let Some(ans) = row.get("official_answer").and_then(|v| v.as_str()) else {
                continue;
            };
            if is_mta(ans) {
                mta += 1;
                continue;
            }
            let qt = match row.get("question_type").and_then(|v| v.as_str()) {
                Some("MCQ") => QuestionType::Mcq,
                Some("MSQ") => QuestionType::Msq,
                Some("NAT") => QuestionType::Nat,
                _ => continue, // legacy descriptive/fill-in types are outside MVRL
            };
            let spec = parse_official_answer(qt, ans)
                .unwrap_or_else(|e| panic!("{}: {:?} {:?}: {e}", row["question_id"], qt, ans));
            let json = serde_json::to_string(&spec).unwrap();
            assert_eq!(serde_json::from_str::<AnswerSpec>(&json).unwrap(), spec);
            match (&qt, &spec) {
                (QuestionType::Mcq, AnswerSpec::Mcq { alternatives }) => {
                    assert!(!alternatives.is_empty());
                    assert!(alternatives.iter().all(|&i| i <= 3));
                    mcq += 1;
                }
                (QuestionType::Msq, AnswerSpec::Msq { alternatives }) => {
                    assert!(!alternatives.is_empty());
                    assert!(alternatives.iter().all(|&m| (1..=15).contains(&m)));
                    msq += 1;
                }
                (QuestionType::Nat, AnswerSpec::Nat { ranges }) => {
                    assert!(!ranges.is_empty());
                    assert!(
                        ranges
                            .iter()
                            .all(|&(lo, hi)| lo.is_finite() && hi.is_finite() && lo <= hi)
                    );
                    nat += 1;
                }
                _ => panic!("mismatched AnswerSpec variant for {qt:?}"),
            }
        }
        assert_eq!(mta, 10, "expected 10 MTA official answers");
        assert_eq!(mcq, 1058, "expected 1058 gradeable MCQ official answers");
        assert_eq!(msq, 160, "expected 160 gradeable MSQ official answers");
        assert_eq!(nat, 462, "expected 462 gradeable NAT official answers");
        assert_eq!(
            mcq + msq + nat,
            1680,
            "expected all 1690 official answers minus 10 MTA"
        );
    }

    #[test]
    fn enum_strings_match_serde_wire_format() {
        for (v, expected) in [
            (QuestionType::Mcq, "MCQ"),
            (QuestionType::Msq, "MSQ"),
            (QuestionType::Nat, "NAT"),
        ] {
            assert_eq!(v.as_str(), expected);
            assert_eq!(
                serde_json::to_string(&v).unwrap(),
                format!("\"{expected}\"")
            );
        }
        for (v, expected) in [
            (ConfidenceLevel::Sure, "SURE"),
            (ConfidenceLevel::Fifty, "FIFTY"),
            (ConfidenceLevel::Guess, "GUESS"),
        ] {
            assert_eq!(v.as_str(), expected);
            assert_eq!(
                serde_json::to_string(&v).unwrap(),
                format!("\"{expected}\"")
            );
        }
        for (v, expected) in [
            (ErrorCategory::ConceptGap, "CONCEPT_GAP"),
            (ErrorCategory::ForgotFormula, "FORGOT_FORMULA"),
            (ErrorCategory::SillyCalc, "SILLY_CALC"),
            (ErrorCategory::Misread, "MISREAD"),
            (ErrorCategory::MsqPartial, "MSQ_PARTIAL"),
            (ErrorCategory::TimePressure, "TIME_PRESSURE"),
        ] {
            assert_eq!(v.as_str(), expected);
            assert_eq!(
                serde_json::to_string(&v).unwrap(),
                format!("\"{expected}\"")
            );
        }
        for (v, expected) in [
            (AnswerTier::Official, "OFFICIAL"),
            (AnswerTier::Derived, "DERIVED"),
            (AnswerTier::Discrepancy, "DISCREPANCY"),
            (AnswerTier::Excluded, "EXCLUDED"),
        ] {
            assert_eq!(v.as_str(), expected);
            assert_eq!(
                serde_json::to_string(&v).unwrap(),
                format!("\"{expected}\"")
            );
        }
    }

    #[test]
    fn classify_detox_priority_and_target_q_type() {
        // High bleed rate (mark-ratio >= 0.10) triggers SkipDiscipline.
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 3.0,
                mcq_n: 9,
                mcq_marks_possible: 9.0,
                msq_n: 10,
                msq_acc: 0.0,
                wrong_n: 10,
                calc_errs: 10,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SkipDiscipline
        );
        assert_eq!(DetoxPrescription::SkipDiscipline.target_q_type(), "MCQ");

        // High-volume disciplined student (100 MCQs, 80% acc, 10 marks bled on 150 marks = 6.7%)
        // MUST NOT trigger SkipDiscipline, allowing MSQ/Calc coaching through.
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 10.0,
                mcq_n: 100,
                mcq_marks_possible: 150.0,
                reckless_wrong: 0,
                msq_n: 6,
                msq_acc: 0.33,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::MsqDeconstructor
        );

        // 1m vs 2m mark-ratio invariance: 3.0 lost on 30.0 marks = 0.10 triggers;
        // 3.0 lost on 32.0 marks = 0.09375 stays below threshold.
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 3.0,
                mcq_n: 15,
                mcq_marks_possible: 30.0,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SkipDiscipline
        );
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 3.0,
                mcq_n: 16,
                mcq_marks_possible: 32.0,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SpeedLadder
        );

        // Reckless pattern: 2 wild guesses do not fire, 3 wild guesses with >= 1.5 bleed do.
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 2.0,
                mcq_n: 10,
                mcq_marks_possible: 20.0,
                reckless_wrong: 2,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SpeedLadder
        );
        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 1.5,
                mcq_n: 3,
                mcq_marks_possible: 6.0,
                reckless_wrong: 3,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SkipDiscipline
        );

        assert_eq!(
            classify_detox(&DetoxMetrics {
                total_bleed: 2.99,
                mcq_n: 9,
                mcq_marks_possible: 9.0,
                msq_n: 4,
                msq_acc: 0.54,
                wrong_n: 10,
                calc_errs: 10,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::MsqDeconstructor
        );
        assert_eq!(DetoxPrescription::MsqDeconstructor.target_q_type(), "MSQ");
        assert_eq!(
            classify_detox(&DetoxMetrics {
                msq_n: 3,
                msq_acc: 0.0,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SpeedLadder
        );
        assert_eq!(
            classify_detox(&DetoxMetrics {
                msq_n: 4,
                msq_acc: 0.55,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SpeedLadder
        );

        assert_eq!(
            classify_detox(&DetoxMetrics {
                msq_n: 4,
                msq_acc: 0.55,
                wrong_n: 5,
                calc_errs: 2,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::CalcSprint
        );
        assert_eq!(
            classify_detox(&DetoxMetrics {
                msq_acc: 1.0,
                wrong_n: 8,
                calc_errs: 2,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::CalcSprint
        );
        assert_eq!(
            classify_detox(&DetoxMetrics {
                msq_acc: 1.0,
                wrong_n: 9,
                calc_errs: 2,
                ..DetoxMetrics::default()
            }),
            DetoxPrescription::SpeedLadder
        );
        assert_eq!(DetoxPrescription::CalcSprint.target_q_type(), "NAT");
        assert_eq!(DetoxPrescription::SpeedLadder.target_q_type(), "MCQ");
    }

    #[test]
    fn answer_spec_format_display_covers_all_variants() {
        assert_eq!(
            AnswerSpec::Mcq {
                alternatives: vec![1]
            }
            .format_display(),
            "Option B"
        );
        assert_eq!(
            AnswerSpec::Mcq {
                alternatives: vec![2, 3]
            }
            .format_display(),
            "Option C or D"
        );
        assert_eq!(
            AnswerSpec::Msq {
                alternatives: vec![1]
            }
            .format_display(),
            "Option A"
        );
        assert_eq!(
            AnswerSpec::Msq {
                alternatives: vec![5]
            }
            .format_display(),
            "Options A, C"
        );
        assert_eq!(
            AnswerSpec::Msq {
                alternatives: vec![12, 13]
            }
            .format_display(),
            "Options C, D or A, C, D"
        );
        assert_eq!(
            AnswerSpec::Nat {
                ranges: vec![(10.0, 10.0)]
            }
            .format_display(),
            "10"
        );
        assert_eq!(
            AnswerSpec::Nat {
                ranges: vec![(-0.0, -0.0)]
            }
            .format_display(),
            "0"
        );
        assert_eq!(
            AnswerSpec::Nat {
                ranges: vec![(10.0, 10.5)]
            }
            .format_display(),
            "10 to 10.5"
        );
        assert_eq!(
            AnswerSpec::Nat {
                ranges: vec![(13.3, 13.3), (13.5, 13.5)]
            }
            .format_display(),
            "13.3 or 13.5"
        );
    }
}
