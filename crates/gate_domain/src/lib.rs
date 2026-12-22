//! Pure domain types shared across grater's Rust crates.
//!
//! No enum or struct ends in `Kind` (flutter_rust_bridge v2 codegen collision).

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

// ---------- Syllabus DAG ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyllabusFile {
    pub version: String,
    pub paper: String,
    pub topics: Vec<TopicDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// Returns true for marks-to-all keys, which must be dropped from the graded bank.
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
                    .split(|c: char| !matches!(c, 'A'..='D'))
                    .filter(|t| !t.is_empty())
                {
                    let letter = tok.chars().next().unwrap();
                    mask |= 1 << (letter as u8 - b'A');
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledOption {
    pub key: String, // "A".."D"
    pub ast: Vec<AstBlock>,
}

// ---------- Pre-compiled render AST ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryStateSnapshot {
    pub stability: f32,
    pub stability_fast: f32,
    pub difficulty: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
        assert!(parse_official_answer(QuestionType::Mcq, "MTA").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "Marks to All").is_err());
        assert!(parse_official_answer(QuestionType::Mcq, "E").is_err());
    }

    #[test]
    fn parse_msq_alternatives() {
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "A;C").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![5]
            }
        );
        // "A, C, D or C, D" -> masks A|C|D = 13 and C|D = 12
        assert_eq!(
            parse_official_answer(QuestionType::Msq, "A, C, D or C, D").unwrap(),
            AnswerSpec::Msq {
                alternatives: vec![12, 13]
            }
        );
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
        assert!(parse_official_answer(QuestionType::Nat, "9 to 2").is_err());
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
        let mut total = 0usize;
        for row in rows {
            let Some(ans) = row.get("official_answer").and_then(|v| v.as_str()) else {
                continue;
            };
            if is_mta(ans) {
                continue;
            }
            let qt = match row.get("question_type").and_then(|v| v.as_str()) {
                Some("MCQ") => QuestionType::Mcq,
                Some("MSQ") => QuestionType::Msq,
                Some("NAT") => QuestionType::Nat,
                _ => continue, // legacy descriptive/fill-in types are outside MVRL
            };
            parse_official_answer(qt, ans)
                .unwrap_or_else(|e| panic!("{}: {:?} {:?}: {e}", row["question_id"], qt, ans));
            total += 1;
        }
        assert_eq!(
            total, 1680,
            "expected all 1690 official answers minus 10 MTA"
        );
    }

    #[test]
    fn enum_strings_match_sql_check_constraints() {
        assert_eq!(AnswerTier::Official.as_str(), "OFFICIAL");
        assert_eq!(ConfidenceLevel::Fifty.as_str(), "FIFTY");
        assert_eq!(ErrorCategory::ConceptGap.as_str(), "CONCEPT_GAP");
        assert_eq!(QuestionType::Nat.as_str(), "NAT");
    }
}
