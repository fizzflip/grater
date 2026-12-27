//! Per-attempt grading + FSRS-7 state scheduling.

use anyhow::{Context, Result, bail};
use fsrs::{FSRS, MemoryState};
use gate_domain::{AnswerSpec, ConfidenceLevel, MS_PER_DAY_MS, QuestionType, SyncEventPayload};
use gate_storage::sql_i64_to_u64;
use rusqlite::{Connection, OptionalExtension, params};
use std::str::FromStr;

use crate::grading::{UserResponse, auto_fsrs_rating, grade_response};
use crate::policy::{RetentionPolicy, SchedulerConfig};

pub struct AttemptVerdict {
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

/// Input bundle for [`evaluate_and_schedule`].
#[derive(Debug, Clone)]
pub struct AttemptRequest<'a> {
    pub session_id: Option<String>,
    pub item_id: &'a str,
    pub response: &'a UserResponse,
    pub confidence: ConfidenceLevel,
    pub elapsed_ms: u64,
    pub now_ms: i64,
    pub exam_ms: i64,
}

pub fn evaluate_and_schedule(
    conn: &Connection,
    fsrs: &FSRS,
    req: &AttemptRequest<'_>,
) -> Result<(AttemptVerdict, SyncEventPayload)> {
    evaluate_and_schedule_with_policy(conn, fsrs, req, SchedulerConfig::DEFAULT.retention_policy)
}

/// Like [`evaluate_and_schedule`] with an explicit [`RetentionPolicy`] (used by ablation sweeps).
pub fn evaluate_and_schedule_with_policy(
    conn: &Connection,
    fsrs: &FSRS,
    req: &AttemptRequest<'_>,
    policy: RetentionPolicy,
) -> Result<(AttemptVerdict, SyncEventPayload)> {
    let AttemptRequest {
        session_id,
        item_id,
        response,
        confidence,
        elapsed_ms,
        now_ms,
        exam_ms,
    } = req;
    let session_id = session_id.clone();
    let item_id = *item_id;
    let confidence = *confidence;
    let elapsed_ms = *elapsed_ms;
    let now_ms = *now_ms;
    let exam_ms = *exam_ms;
    let (
        topic_id,
        q_type_str,
        marks_opt,
        neg_marks,
        expected_secs,
        answer_json_opt,
        gradeable,
        deprecated_2027,
    ): (
        String,
        String,
        Option<i64>,
        f64,
        u64,
        Option<String>,
        i64,
        i64,
    ) = conn.query_row(
        "SELECT topic_id, q_type, marks, neg_marks, expected_secs, answer_json, gradeable, deprecated_2027
         FROM content.questions WHERE id = ?1",
        params![item_id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                sql_i64_to_u64(4, r.get::<_, i64>(4)?)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        },
    )?;
    if gradeable == 0 || deprecated_2027 != 0 {
        bail!("question {item_id} is not gradeable or is deprecated_2027");
    }
    let marks = match marks_opt {
        Some(m @ (1 | 2)) => u8::try_from(m).context("marks out of u8 range")?,
        other => bail!("question {item_id} has invalid gradeable marks: {other:?}"),
    };
    let answer_json =
        answer_json_opt.with_context(|| format!("question {item_id} missing answer_json"))?;
    let q_type =
        QuestionType::from_str(&q_type_str).map_err(|e| anyhow::anyhow!("{item_id}: {e}"))?;
    let response_matches = matches!(
        (q_type, response),
        (_, UserResponse::Skipped)
            | (QuestionType::Mcq, UserResponse::Mcq { .. })
            | (QuestionType::Msq, UserResponse::Msq { .. })
            | (QuestionType::Nat, UserResponse::Nat { .. })
    );
    if !response_matches {
        bail!("response variant mismatch for {item_id} (expected {q_type:?} or Skipped)");
    }
    let answer: AnswerSpec = serde_json::from_str(&answer_json)
        .with_context(|| format!("parsing answer_json for {item_id}"))?;
    let expected_ms = expected_secs.saturating_mul(1000);
    let (is_correct, is_skipped, score_delta) = grade_response(&answer, response, marks, neg_marks);
    let (fsrs_rating, false_mastery) = if is_skipped {
        (1, false)
    } else {
        auto_fsrs_rating(is_correct, confidence, elapsed_ms, expected_ms)
    };

    let prev: Option<(f64, f64, f64, i64)> = conn
        .query_row(
            "SELECT stability, stability_fast, difficulty, last_review_ms
             FROM fsrs_states WHERE item_id = ?1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (prev_state, elapsed_days_f32) = match prev {
        Some((s, sf, d, last_ms)) => (
            Some(MemoryState {
                stability: s as f32,
                stability_fast: sf as f32,
                difficulty: d as f32,
            }),
            (now_ms.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32),
        ),
        None => (None, 0.0),
    };

    let days_to_exam =
        (exam_ms.saturating_sub(now_ms) as f64 / MS_PER_DAY_MS as f64).floor() as i64;
    let desired_r = policy.target(days_to_exam);
    let next = fsrs.next_states_with_elapsed_days(prev_state, desired_r, elapsed_days_f32)?;
    let chosen = match fsrs_rating {
        1 => next.again,
        2 => next.hard,
        3 => next.good,
        _ => next.easy,
    };

    if !chosen.interval.is_finite()
        || !chosen.memory.stability.is_finite()
        || chosen.memory.stability <= 0.0
        || !chosen.memory.stability_fast.is_finite()
        || chosen.memory.stability_fast <= 0.0
        || !chosen.memory.difficulty.is_finite()
    {
        bail!("FSRS produced invalid state for {item_id}: {chosen:?}");
    }

    // Exam-day clamping: inside 30 days, force Again/Hard to resurface before exam morning.
    // Intentional skips outside the final 10 days get a 2-day consolidation floor so
    // disciplined negative-marking avoidance does not clog tomorrow's urgent rescues.
    let mut interval_days = chosen.interval.max(0.5);
    if is_skipped && days_to_exam > 10 {
        interval_days = interval_days.max(2.0);
    }
    if days_to_exam <= 30 && fsrs_rating <= 2 {
        let cap = ((days_to_exam as f32) * 0.4).floor().max(1.0);
        interval_days = interval_days.min(cap);
    }
    let next_due_ms = now_ms + (f64::from(interval_days) * MS_PER_DAY_MS as f64).round() as i64;
    let attempt_id = ulid::Ulid::generate().to_string();

    let payload = SyncEventPayload::Attempt {
        attempt_id: attempt_id.clone(),
        session_id,
        item_id: item_id.to_string(),
        topic_id,
        q_type,
        marks,
        score_delta,
        is_correct,
        is_skipped,
        elapsed_ms,
        expected_ms,
        confidence,
        fsrs_rating,
        prev_state: prev_state.map(|s| gate_domain::MemoryStateSnapshot {
            stability: s.stability,
            stability_fast: s.stability_fast,
            difficulty: s.difficulty,
        }),
        elapsed_days_f32,
        new_stability: chosen.memory.stability,
        new_stability_fast: chosen.memory.stability_fast,
        new_difficulty: chosen.memory.difficulty,
        next_due_ms,
    };
    let verdict = AttemptVerdict {
        attempt_id,
        is_correct,
        is_skipped,
        score_delta,
        fsrs_rating,
        false_mastery,
        next_interval_days: interval_days,
        next_due_ms,
        correct_answer_display: answer.format_display(),
    };
    Ok((verdict, payload))
}
