//! Dart-facing DTO structs and domain conversions (re-exported from `api.rs` for FRB).

use gate_analytics::{
    BleedRow, CalibrationRow, DetoxPrescription, DiagnosticDashboard, QuadrantRow, RoiRow,
};
use gate_scheduler::{AttemptVerdict, DailyPlan, PlanBucket, PlannedItem};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionDetailDto {
    pub id: String,
    pub topic_id: String,
    pub q_type: String,
    /// `None` on legacy upstream questions without marks; gradeable rows are always `Some(1 | 2)`.
    pub marks: Option<i64>,
    pub neg_marks: f64,
    pub expected_secs: i64,
    pub source_label: String,
    pub year: Option<i64>,
    pub answer_source: String,
    pub gradeable: bool,
    pub deprecated_2027: bool,
    pub repeat_of: Option<String>,
    pub prompt_ast: String,
    pub options_json: Option<String>,
    pub solution_ast: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicTitleDto {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub entity_type: String,
    pub entity_id: String,
    pub topic_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanBucketDto {
    DecayRescue,
    PrereqRemediation,
    RoiFrontier,
    Detox,
}

impl From<PlanBucket> for PlanBucketDto {
    fn from(b: PlanBucket) -> Self {
        match b {
            PlanBucket::DecayRescue => Self::DecayRescue,
            PlanBucket::PrereqRemediation => Self::PrereqRemediation,
            PlanBucket::RoiFrontier => Self::RoiFrontier,
            PlanBucket::Detox => Self::Detox,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedItemDto {
    pub item_id: String,
    pub item_scope: String,
    pub topic_id: String,
    pub bucket: PlanBucketDto,
    pub est_secs: u32,
    pub rationale: String,
}

impl From<PlannedItem> for PlannedItemDto {
    fn from(i: PlannedItem) -> Self {
        Self {
            item_id: i.item_id,
            item_scope: i.item_scope,
            topic_id: i.topic_id,
            bucket: i.bucket.into(),
            est_secs: i.est_secs,
            rationale: i.rationale,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyPlanDto {
    pub days_to_exam: i64,
    pub target_retention: f32,
    pub budget_mins: u32,
    pub total_est_mins: u32,
    pub items: Vec<PlannedItemDto>,
}

impl From<DailyPlan> for DailyPlanDto {
    fn from(p: DailyPlan) -> Self {
        Self {
            days_to_exam: p.days_to_exam,
            target_retention: p.target_retention,
            budget_mins: p.budget_mins,
            total_est_mins: p.total_est_mins,
            items: p.items.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttemptVerdictDto {
    pub attempt_id: String,
    pub is_correct: bool,
    pub is_skipped: bool,
    pub score_delta: f64,
    pub fsrs_rating: u8,
    pub false_mastery: bool,
    pub next_interval_days: f32,
    pub next_due_ms: i64,
    pub correct_answer_display: String,
}

impl From<AttemptVerdict> for AttemptVerdictDto {
    fn from(v: AttemptVerdict) -> Self {
        Self {
            attempt_id: v.attempt_id,
            is_correct: v.is_correct,
            is_skipped: v.is_skipped,
            score_delta: v.score_delta,
            fsrs_rating: v.fsrs_rating,
            false_mastery: v.false_mastery,
            next_interval_days: v.next_interval_days,
            next_due_ms: v.next_due_ms,
            correct_answer_display: v.correct_answer_display,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetoxPrescriptionDto {
    SkipDiscipline,
    MsqDeconstructor,
    CalcSprint,
    SpeedLadder,
}

impl From<DetoxPrescription> for DetoxPrescriptionDto {
    fn from(d: DetoxPrescription) -> Self {
        match d {
            DetoxPrescription::SkipDiscipline => Self::SkipDiscipline,
            DetoxPrescription::MsqDeconstructor => Self::MsqDeconstructor,
            DetoxPrescription::CalcSprint => Self::CalcSprint,
            DetoxPrescription::SpeedLadder => Self::SpeedLadder,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BleedRowDto {
    pub topic_id: String,
    pub neg_mistakes: u32,
    pub marks_bled: f64,
    pub reckless_guesses: u32,
}

impl From<BleedRow> for BleedRowDto {
    fn from(r: BleedRow) -> Self {
        Self {
            topic_id: r.topic_id,
            neg_mistakes: r.neg_mistakes,
            marks_bled: r.marks_bled,
            reckless_guesses: r.reckless_guesses,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadrantRowDto {
    pub topic_id: String,
    pub attempts_n: u32,
    pub accuracy_pct: f64,
    pub speed_ratio: f64,
    pub quadrant: String,
}

impl From<QuadrantRow> for QuadrantRowDto {
    fn from(r: QuadrantRow) -> Self {
        Self {
            topic_id: r.topic_id,
            attempts_n: r.attempts_n,
            accuracy_pct: r.accuracy_pct,
            speed_ratio: r.speed_ratio,
            quadrant: r.quadrant,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationRowDto {
    pub confidence: String,
    pub total: u32,
    pub actual_acc_pct: f64,
    pub false_mastery_hits: u32,
}

impl From<CalibrationRow> for CalibrationRowDto {
    fn from(r: CalibrationRow) -> Self {
        Self {
            confidence: r.confidence,
            total: r.total,
            actual_acc_pct: r.actual_acc_pct,
            false_mastery_hits: r.false_mastery_hits,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoiRowDto {
    pub topic_id: String,
    pub domain: String,
    pub cs_weight: f64,
    pub mastery: f64,
    pub roi_marks_per_hr: f64,
}

impl From<RoiRow> for RoiRowDto {
    fn from(r: RoiRow) -> Self {
        Self {
            topic_id: r.topic_id,
            domain: r.domain,
            cs_weight: r.cs_weight,
            mastery: r.mastery,
            roi_marks_per_hr: r.roi_marks_per_hr,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MistakeRowDto {
    pub attempt_id: String,
    pub item_id: String,
    pub topic_id: String,
    pub topic_title: String,
    pub source_label: String,
    pub q_type: String,
    pub score_delta: f64,
    pub confidence: String,
    pub error_tag: Option<String>,
    pub elapsed_ms: i64,
    pub attempted_at_ms: i64,
    pub false_mastery: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SprintHistoryRowDto {
    pub session_id: String,
    pub mode: String,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub total_score: f64,
    pub neg_bleed: f64,
    pub total_questions: i64,
    pub correct: i64,
    pub skipped: i64,
    pub wrong: i64,
    pub elapsed_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPrefDto {
    pub key: String,
    pub val_json: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticDashboardDto {
    pub bleed: Vec<BleedRowDto>,
    pub quadrants: Vec<QuadrantRowDto>,
    pub calibration: Vec<CalibrationRowDto>,
    pub top_roi: Vec<RoiRowDto>,
    pub recommended_detox: DetoxPrescriptionDto,
    pub detox_reason: String,
    pub mistakes_count: u32,
    pub sprints_count: u32,
}

impl From<DiagnosticDashboard> for DiagnosticDashboardDto {
    fn from(d: DiagnosticDashboard) -> Self {
        Self {
            bleed: d.bleed.into_iter().map(Into::into).collect(),
            quadrants: d.quadrants.into_iter().map(Into::into).collect(),
            calibration: d.calibration.into_iter().map(Into::into).collect(),
            top_roi: d.top_roi.into_iter().map(Into::into).collect(),
            recommended_detox: d.recommended_detox.into(),
            detox_reason: d.detox_reason,
            mistakes_count: d.mistakes_count,
            sprints_count: d.sprints_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubjectMasteryDto {
    pub domain: String,
    pub mastered: u32,
    pub seen: u32,
    pub total: u32,
    pub avg_recall_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticCheckpointDto {
    pub checkpoint_id: String,
    pub label: String,
    pub is_baseline: bool,
    pub created_at_ms: i64,
    pub attempts_n: u32,
    pub total_bleed: f64,
    pub accuracy_pct: f64,
    pub false_mastery_hits: u32,
    pub mean_recall_pct: f64,
    pub topics_mastered: u32,
    pub topics_total: u32,
    pub recommended_detox: DetoxPrescriptionDto,
    pub subjects: Vec<SubjectMasteryDto>,
}

/// Persisted JSON payload stored inside `diagnostic_checkpoints.snapshot_json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointSnapshot {
    pub total_bleed: f64,
    pub accuracy_pct: f64,
    pub false_mastery_hits: u32,
    pub mean_recall_pct: f64,
    pub topics_mastered: u32,
    pub topics_total: u32,
    pub recommended_detox: DetoxPrescriptionDto,
    pub subjects: Vec<SubjectMasteryDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicProgressDto {
    pub id: String,
    pub domain: String,
    pub title: String,
    pub cs_weight: f64,
    pub deprecated_2027: bool,
    pub recall_pct: f64,
    pub mastered: bool,
    pub seen_n: u32,
    pub total_n: u32,
    pub gradeable_n: u32,
    pub due_n: u32,
    pub prereq_ids: Vec<String>,
    pub unlock_ids: Vec<String>,
    pub weak_prereq_ids: Vec<String>,
    pub card_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicQuestionRowDto {
    pub id: String,
    pub q_type: String,
    pub marks: Option<i64>,
    pub year: Option<i64>,
    pub source_label: String,
    pub search_title: String,
    pub gradeable: bool,
    pub deprecated_2027: bool,
    pub repeat_of: Option<String>,
    pub attempted: bool,
    pub last_correct: Option<bool>,
    pub is_due: bool,
    pub is_bookmarked: bool,
    pub has_note: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnnotationDto {
    pub item_id: String,
    pub is_bookmarked: bool,
    pub note_text: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedQuestionRowDto {
    pub item_id: String,
    pub topic_id: String,
    pub topic_title: String,
    pub source_label: String,
    pub q_type: String,
    pub is_bookmarked: bool,
    pub note_text: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConceptCardDto {
    pub id: String,
    pub topic_id: String,
    pub card_category: String,
    pub title: String,
    pub ast_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSummaryDto {
    pub imported_events: u32,
    pub skipped_duplicates: u32,
    pub total_events: u32,
    pub replaced_existing: bool,
}
