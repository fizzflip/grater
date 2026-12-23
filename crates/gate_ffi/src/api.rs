//! Coarse async commands bridging Flutter to Rust core.
//!
//! All reads/writes hit local SQLite with 0 ms latency; no network or LLM calls.
//! Return types are local DTOs so FRB generates Dart value classes (not opaque handles).

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use fsrs::FSRS;
use gate_analytics::{
    BleedRow, CalibrationRow, DetoxPrescription, DiagnosticDashboard, QuadrantRow, RoiRow,
    build_dashboard,
};
use gate_domain::{ConfidenceLevel, ErrorCategory, SyncEventPayload};
use gate_scheduler::{
    AttemptVerdict, DailyPlan, PlanBucket, PlannedItem, UserResponse, build_daily_plan,
    evaluate_and_schedule,
};
use gate_storage::{CONTENT_SCHEMA_VERSION, StorageEngine};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tokio::sync::Mutex;

struct EngineRuntime {
    storage: StorageEngine,
    fsrs: FSRS,
    exam_ms: i64,
}

static RUNTIME: OnceLock<Mutex<Option<EngineRuntime>>> = OnceLock::new();

fn runtime() -> &'static Mutex<Option<EngineRuntime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

// ---------- Dart-facing DTOs ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionDetailDto {
    pub id: String,
    pub topic_id: String,
    pub q_type: String,
    pub marks: i64,
    pub neg_marks: f64,
    pub expected_secs: i64,
    pub source_label: String,
    pub year: i64,
    pub answer_source: String,
    pub gradeable: bool,
    pub deprecated_2027: bool,
    pub prompt_ast: String,
    pub options_json: Option<String>,
    pub hints_ast: Option<String>,
    pub solution_ast: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttemptVerdictDto {
    pub attempt_id: String,
    pub is_correct: bool,
    pub is_skipped: bool,
    pub score_delta: f64,
    pub fsrs_rating: u8,
    pub false_mastery: bool,
    pub next_interval_days: f32,
    pub next_due_ms: i64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticDashboardDto {
    pub bleed: Vec<BleedRowDto>,
    pub quadrants: Vec<QuadrantRowDto>,
    pub calibration: Vec<CalibrationRowDto>,
    pub top_roi: Vec<RoiRowDto>,
    pub recommended_detox: DetoxPrescriptionDto,
    pub detox_reason: String,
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
        }
    }
}

// ---------- Commands ----------

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Opens user_state.db, attaches read-only content.db and sets the exam date.
/// `exam_date_iso` is `YYYY-MM-DD`; 09:30 IST = 04:00 UTC.
pub async fn init_engine(
    user_db_path: String,
    content_db_path: String,
    device_id: String,
    exam_date_iso: String,
) -> Result<String> {
    let exam_ms = NaiveDate::parse_from_str(&exam_date_iso, "%Y-%m-%d")
        .context("exam_date_iso must be YYYY-MM-DD")?
        .and_hms_opt(4, 0, 0)
        .context("invalid exam hour")?
        .and_utc()
        .timestamp_millis();

    let storage = StorageEngine::open(
        std::path::Path::new(&user_db_path),
        std::path::Path::new(&content_db_path),
        device_id,
    )?;
    storage.verify_content_schema_version(CONTENT_SCHEMA_VERSION)?;

    *runtime().lock().await = Some(EngineRuntime {
        storage,
        fsrs: FSRS::default(),
        exam_ms,
    });
    Ok("ready".into())
}

pub async fn get_daily_plan(budget_mins: u32) -> Result<DailyPlanDto> {
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    Ok(build_daily_plan(
        &rt.storage.conn,
        &rt.fsrs,
        budget_mins,
        chrono::Utc::now().timestamp_millis(),
        rt.exam_ms,
    )?
    .into())
}

pub async fn get_question_detail(question_id: String) -> Result<QuestionDetailDto> {
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    rt.storage
        .conn
        .query_row(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs,
                    source_label, year, answer_source, gradeable, deprecated_2027,
                    prompt_ast, options_json, hints_ast, solution_ast
             FROM content.questions WHERE id = ?1",
            params![question_id],
            |r| {
                Ok(QuestionDetailDto {
                    id: r.get(0)?,
                    topic_id: r.get(1)?,
                    q_type: r.get(2)?,
                    marks: r.get(3)?,
                    neg_marks: r.get(4)?,
                    expected_secs: r.get(5)?,
                    source_label: r.get(6)?,
                    year: r.get(7)?,
                    answer_source: r.get(8)?,
                    gradeable: r.get::<_, i64>(9)? != 0,
                    deprecated_2027: r.get::<_, i64>(10)? != 0,
                    prompt_ast: r.get(11)?,
                    options_json: r.get(12)?,
                    hints_ast: r.get(13)?,
                    solution_ast: r.get(14)?,
                })
            },
        )
        .with_context(|| format!("question not found: {question_id}"))
}

pub async fn get_asset_bytes(asset_id: String) -> Result<(String, Vec<u8>)> {
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    let (mime, encoding, data): (String, String, Vec<u8>) = rt
        .storage
        .conn
        .query_row(
            "SELECT mime_type, encoding, data FROM content.assets WHERE asset_id = ?1",
            params![asset_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .with_context(|| format!("asset not found: {asset_id}"))?;
    let bytes = match encoding.as_str() {
        "raw" => data,
        "zstd" => zstd::decode_all(data.as_slice()).context("decompressing zstd asset")?,
        other => bail!("unsupported asset encoding: {other}"),
    };
    Ok((mime, bytes))
}

/// Grades a response, updates FSRS-7 state and appends an immutable attempt event.
/// `response_json` is a serialized `gate_scheduler::UserResponse`; `confidence_str`
/// is one of `SURE`, `FIFTY`, `GUESS`.
#[allow(clippy::too_many_arguments)]
pub async fn submit_attempt(
    session_id: Option<String>,
    item_id: String,
    response_json: String,
    confidence_str: String,
    elapsed_ms: u64,
) -> Result<AttemptVerdictDto> {
    let response: UserResponse =
        serde_json::from_str(&response_json).context("invalid response_json")?;
    let confidence = match confidence_str.as_str() {
        "SURE" => ConfidenceLevel::Sure,
        "FIFTY" => ConfidenceLevel::Fifty,
        "GUESS" => ConfidenceLevel::Guess,
        other => bail!("invalid confidence: {other}"),
    };
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut guard = runtime().lock().await;
    let rt = guard.as_mut().context("engine not initialized")?;
    let (verdict, payload) = evaluate_and_schedule(
        &rt.storage.conn,
        &rt.fsrs,
        session_id,
        &item_id,
        &response,
        confidence,
        elapsed_ms,
        now_ms,
        rt.exam_ms,
    )?;
    rt.storage.record_event(now_ms, &payload)?;
    Ok(verdict.into())
}

pub async fn tag_attempt_error(attempt_id: String, error_tag: String) -> Result<()> {
    let tag: ErrorCategory =
        serde_json::from_str(&format!("\"{error_tag}\"")).context("invalid error_tag")?;
    let mut guard = runtime().lock().await;
    let rt = guard.as_mut().context("engine not initialized")?;
    rt.storage.record_event(
        chrono::Utc::now().timestamp_millis(),
        &SyncEventPayload::ErrorTag { attempt_id, tag },
    )?;
    Ok(())
}

pub async fn get_diagnostics(window_days: u32) -> Result<DiagnosticDashboardDto> {
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    Ok(build_dashboard(
        &rt.storage.conn,
        chrono::Utc::now().timestamp_millis(),
        window_days,
    )?
    .into())
}

pub async fn get_topic_question_ids(topic_id: String, limit: u32) -> Result<Vec<String>> {
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    let mut stmt = rt.storage.conn.prepare(
        "SELECT id FROM content.questions
         WHERE topic_id = ?1 AND gradeable = 1 AND deprecated_2027 = 0
         ORDER BY year DESC, id ASC LIMIT ?2",
    )?;
    let ids = stmt
        .query_map(params![topic_id, limit as i64], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
}

/// Sanitizes user text into a safe FTS5 prefix MATCH expression.
fn sanitize_fts5_query(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| tok.replace('"', ""))
        .filter(|tok| !tok.is_empty())
        .map(|tok| format!("\"{tok}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub async fn search_offline(query: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    let expr = sanitize_fts5_query(&query);
    if expr.is_empty() {
        return Ok(Vec::new());
    }
    let guard = runtime().lock().await;
    let rt = guard.as_ref().context("engine not initialized")?;
    // SQLite FTS5 auxiliary functions (snippet/bm25) reject schema-qualified
    // attached tables, so fetch body and build a short snippet in Rust.
    let mut stmt = rt.storage.conn.prepare(
        "SELECT entity_type, entity_id, topic_id, title, body
         FROM content.search_fts
         WHERE search_fts MATCH ?1
         ORDER BY entity_id ASC
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![expr, limit as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let needle = query.split_whitespace().next().unwrap_or("").to_lowercase();
    let hits = rows
        .into_iter()
        .map(|(entity_type, entity_id, topic_id, title, body)| {
            let snippet = if let Some(pos) = body.to_lowercase().find(&needle) {
                let start = pos.saturating_sub(40);
                let end = (pos + 80).min(body.len());
                format!(
                    "{}{}{}",
                    if start > 0 { "..." } else { "" },
                    body[start..end].trim(),
                    if end < body.len() { "..." } else { "" }
                )
            } else {
                body.chars().take(100).collect()
            };
            SearchHitDto {
                entity_type,
                entity_id,
                topic_id,
                title,
                snippet,
            }
        })
        .collect();
    Ok(hits)
}
