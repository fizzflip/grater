//! FSRS-7 auto-rating, exam-countdown scheduling, and deterministic daily planner.
//!
//! All grading and planning is pure Rust against local SQLite; no network or LLM.

use anyhow::{Context, Result, bail};
use fsrs::{FSRS, MemoryState};
use gate_domain::{
    AnswerSpec, ConfidenceLevel, DETOX_METRICS_SQL, DetoxMetrics, DetoxPrescription, MS_PER_DAY_MS,
    QuestionType, SyncEventPayload, classify_detox,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// ---------- Public API types ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UserResponse {
    Skipped,
    Mcq { idx: u8 },
    Msq { mask: u8 },
    Nat { value: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlanBucket {
    DecayRescue,
    PrereqRemediation,
    RoiFrontier,
    Detox,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedItem {
    pub item_id: String,
    pub item_scope: String,
    pub topic_id: String,
    pub bucket: PlanBucket,
    pub est_secs: u32,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyPlan {
    pub days_to_exam: i64,
    pub target_retention: f32,
    pub budget_mins: u32,
    pub total_est_mins: u32,
    pub items: Vec<PlannedItem>,
}

// ---------- Grading ----------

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
        (true, ConfidenceLevel::Sure) if ratio > 1.4 => (2, false),
        (true, ConfidenceLevel::Sure) if ratio < 0.7 => (4, false),
        (true, ConfidenceLevel::Sure) => (3, false),
    }
}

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
        retention_policy: RetentionPolicy::Ratchet([0.90, 0.90, 0.90, 0.90]),
    };
}

/// Exam-countdown retention target derived from [`SchedulerConfig::DEFAULT`].
#[must_use]
pub fn target_retention(days_to_exam: i64) -> f32 {
    SchedulerConfig::DEFAULT
        .retention_policy
        .target(days_to_exam)
}

// ---------- Scheduling ----------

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

fn sql_i64_to_u32(col: usize, v: i64) -> rusqlite::Result<u32> {
    u32::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
}

fn sql_i64_to_u64(col: usize, v: i64) -> rusqlite::Result<u64> {
    u64::try_from(v).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Integer, Box::new(e))
    })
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
    let q_type = match q_type_str.as_str() {
        "MCQ" => QuestionType::Mcq,
        "MSQ" => QuestionType::Msq,
        "NAT" => QuestionType::Nat,
        other => bail!("unexpected gradeable q_type {other} for {item_id}"),
    };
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

// ---------- Topic-level FSRS-7 memory projection ----------

/// Materialized topic-level FSRS-7 state reflecting transfer performance on a topic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopicFsrsState {
    pub stability: f32,
    pub stability_fast: f32,
    pub difficulty: f32,
    pub last_review_ms: i64,
    pub reps: u32,
    pub lapses: u32,
    pub real_correct_n: u32,
}

impl TopicFsrsState {
    #[must_use]
    pub fn memory(self) -> MemoryState {
        MemoryState {
            stability: self.stability,
            stability_fast: self.stability_fast,
            difficulty: self.difficulty,
        }
    }

    /// Predicted topic recall probability at `now_ms`.
    /// Returns `0.0` until at least one non-guess correct attempt occurs (`real_correct_n > 0`).
    #[must_use]
    pub fn retrievability_at(self, fsrs: &FSRS, now_ms: i64) -> f64 {
        if self.real_correct_n == 0 {
            return 0.0;
        }
        let elapsed = (now_ms.saturating_sub(self.last_review_ms) as f32) / (MS_PER_DAY_MS as f32);
        f64::from(
            fsrs.current_retrievability(self.memory(), elapsed.max(0.0))
                .clamp(0.0, 1.0),
        )
    }
}

/// Pure single-step FSRS-7 update for a topic memory state (shared by SQLite and surrogate).
/// Same-day massed repeats (`elapsed_days < 0.5`) dampen Good/Easy to Hard to capture
/// reduced transfer from blocked practice (Bjork / Rohrer & Taylor).
pub fn advance_topic_memory(
    fsrs: &FSRS,
    prev: Option<TopicFsrsState>,
    attempted_at_ms: i64,
    fsrs_rating: u8,
    is_correct: bool,
) -> Result<TopicFsrsState> {
    let (prev_mem, elapsed_days, reps, lapses, real_correct_n) = match prev {
        Some(st) => (
            Some(st.memory()),
            ((attempted_at_ms.saturating_sub(st.last_review_ms) as f32) / (MS_PER_DAY_MS as f32))
                .max(0.0),
            st.reps,
            st.lapses,
            st.real_correct_n,
        ),
        None => (None, 0.0, 0, 0, 0),
    };
    let eff_rating = if prev_mem.is_some() && elapsed_days < 0.5 && fsrs_rating >= 3 {
        2
    } else {
        fsrs_rating
    };
    let next = fsrs.next_states_with_elapsed_days(prev_mem, 0.90, elapsed_days)?;
    let chosen = match eff_rating {
        1 => next.again,
        2 => next.hard,
        3 => next.good,
        _ => next.easy,
    };
    Ok(TopicFsrsState {
        stability: chosen.memory.stability,
        stability_fast: chosen.memory.stability_fast,
        difficulty: chosen.memory.difficulty,
        last_review_ms: attempted_at_ms,
        reps: reps.saturating_add(1),
        lapses: lapses.saturating_add(u32::from(eff_rating == 1)),
        // Lucky guesses always have fsrs_rating == 1, so they never raise real_correct_n.
        real_correct_n: real_correct_n.saturating_add(u32::from(is_correct && fsrs_rating >= 2)),
    })
}

/// Computes `(r_now, delta_r_exam)` for a single memory state over `days_to_exam`.
#[must_use]
pub fn delta_r_at_exam(
    fsrs: &FSRS,
    state: MemoryState,
    elapsed_today_days: f32,
    days_to_exam: i64,
    desired_r: f32,
) -> (f32, f32) {
    let elapsed = elapsed_today_days.max(0.0);
    let horizon = days_to_exam.max(0) as f32;
    let r_now = fsrs.current_retrievability(state, elapsed).clamp(0.0, 1.0);
    let r_skip = fsrs
        .current_retrievability(state, elapsed + horizon)
        .clamp(0.0, 1.0);
    let r_rev = fsrs
        .next_states_with_elapsed_days(Some(state), desired_r, elapsed)
        .map_or(r_now, |next| {
            fsrs.current_retrievability(next.good.memory, horizon)
                .clamp(0.0, 1.0)
        });
    (r_now, (r_rev - r_skip).max(0.0))
}

/// Computes `(r_now, delta_r_exam)` for a topic state (including unvisited / guess-only topics).
#[must_use]
pub fn topic_delta_r_at_exam(
    fsrs: &FSRS,
    state: Option<TopicFsrsState>,
    now_ms: i64,
    days_to_exam: i64,
) -> (f64, f64) {
    let horizon = days_to_exam.max(0) as f32;
    match state {
        Some(st) if st.real_correct_n > 0 => {
            let elapsed = ((now_ms.saturating_sub(st.last_review_ms) as f32)
                / (MS_PER_DAY_MS as f32))
                .max(0.0);
            let (r_now, delta) = delta_r_at_exam(fsrs, st.memory(), elapsed, days_to_exam, 0.90);
            (f64::from(r_now), f64::from(delta))
        }
        _ => {
            let r_rev = fsrs
                .next_states_with_elapsed_days(None, 0.90, 0.0)
                .map_or(0.5, |next| {
                    fsrs.current_retrievability(next.good.memory, horizon)
                        .clamp(0.0, 1.0)
                });
            (0.0, f64::from(r_rev))
        }
    }
}

/// Incrementally folds new non-skipped `attempts` into `topic_fsrs_states`.
/// Steady-state calls with zero new attempts perform no SQLite writes.
pub fn ensure_topic_fsrs_states(
    conn: &Connection,
    fsrs: &FSRS,
) -> Result<HashMap<String, TopicFsrsState>> {
    let mut states: HashMap<String, (TopicFsrsState, String)> = HashMap::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT topic_id, stability, stability_fast, difficulty,
                    last_review_ms, last_attempt_id, reps, lapses, real_correct_n
             FROM topic_fsrs_states",
        )?;
        for row in stmt.query_map([], |r| {
            let tid: String = r.get(0)?;
            let st = TopicFsrsState {
                stability: r.get::<_, f64>(1)? as f32,
                stability_fast: r.get::<_, f64>(2)? as f32,
                difficulty: r.get::<_, f64>(3)? as f32,
                last_review_ms: r.get(4)?,
                reps: sql_i64_to_u32(6, r.get::<_, i64>(6)?)?,
                lapses: sql_i64_to_u32(7, r.get::<_, i64>(7)?)?,
                real_correct_n: sql_i64_to_u32(8, r.get::<_, i64>(8)?)?,
            };
            let last_aid: String = r.get(5)?;
            Ok((tid, (st, last_aid)))
        })? {
            let (tid, val) = row?;
            states.insert(tid, val);
        }
    }

    let deltas: Vec<(String, String, i64, u8, bool)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT a.topic_id, a.attempt_id, a.attempted_at_ms, a.fsrs_rating, a.is_correct
             FROM attempts a
             LEFT JOIN topic_fsrs_states t ON t.topic_id = a.topic_id
             WHERE a.is_skipped = 0
               AND (t.topic_id IS NULL
                    OR a.attempted_at_ms > t.last_review_ms
                    OR (a.attempted_at_ms = t.last_review_ms
                        AND a.attempt_id > t.last_attempt_id))
             ORDER BY a.attempted_at_ms ASC, a.attempt_id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?.clamp(1, 4) as u8,
                r.get::<_, i64>(4)? != 0,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };

    if !deltas.is_empty() {
        let mut dirty: HashSet<String> = HashSet::new();
        for (tid, aid, ts, rating, is_correct) in deltas {
            let prev = states.get(&tid).map(|(st, _)| *st);
            let next = advance_topic_memory(fsrs, prev, ts, rating, is_correct)?;
            states.insert(tid.clone(), (next, aid));
            dirty.insert(tid);
        }
        let tx = conn.unchecked_transaction()?;
        {
            let mut up = tx.prepare_cached(
                "INSERT INTO topic_fsrs_states (
                    topic_id, stability, stability_fast, difficulty,
                    last_review_ms, last_attempt_id, reps, lapses, real_correct_n
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(topic_id) DO UPDATE SET
                    stability = excluded.stability,
                    stability_fast = excluded.stability_fast,
                    difficulty = excluded.difficulty,
                    last_review_ms = excluded.last_review_ms,
                    last_attempt_id = excluded.last_attempt_id,
                    reps = excluded.reps,
                    lapses = excluded.lapses,
                    real_correct_n = excluded.real_correct_n",
            )?;
            let mut ordered: Vec<&String> = dirty.iter().collect();
            ordered.sort();
            for tid in ordered {
                let (st, aid) = &states[tid];
                up.execute(params![
                    tid,
                    f64::from(st.stability),
                    f64::from(st.stability_fast),
                    f64::from(st.difficulty),
                    st.last_review_ms,
                    aid,
                    i64::from(st.reps),
                    i64::from(st.lapses),
                    i64::from(st.real_correct_n),
                ])?;
            }
        }
        tx.commit()?;
    }

    Ok(states.into_iter().map(|(k, (st, _))| (k, st)).collect())
}

/// Live FSRS-7 topic retrievabilities at `now_ms` (single source of truth for UI ROI & planner).
pub fn topic_retrievabilities(
    conn: &Connection,
    fsrs: &FSRS,
    now_ms: i64,
) -> Result<HashMap<String, f64>> {
    let states = ensure_topic_fsrs_states(conn, fsrs)?;
    Ok(states
        .into_iter()
        .map(|(tid, st)| (tid, st.retrievability_at(fsrs, now_ms)))
        .collect())
}

// ---------- Pure shared planner core (MEMS + cross-bucket matroid + domain interleaving) ----------

#[derive(Debug, Clone)]
pub struct TopicPlanInput {
    pub domain: String,
    pub cs_weight: f64,
    pub est_study_mins: f64,
    pub focus_boosted: bool,
    pub prereq_boost: f64,
    pub prereq_for: Option<String>,
    pub prereq_label: &'static str,
    pub r_now: f64,
    pub delta_r_exam: f64,
}

#[derive(Debug, Clone)]
pub struct ItemPlanInput {
    pub item_id: String,
    pub topic_id: String,
    pub domain: String,
    pub q_type: QuestionType,
    pub year: i64,
    pub est_secs: u32,
    pub is_seen: bool,
    pub item_elapsed_days: f32,
    pub r_item_now: f32,
    pub delta_r_item_exam: f32,
    pub active_fm: bool,
}

#[derive(Debug, Clone)]
pub struct DetoxPlanInput {
    pub prescription: DetoxPrescription,
    pub target_q_type: QuestionType,
    pub reason: String,
    pub culprit_topics: Vec<String>,
}

/// Pure, SQLite-free daily plan optimizer shared by production `build_daily_plan_with_config`
/// and the fast in-memory simulation surrogate.
///
/// Ranks every candidate by finite-horizon Marginal Expected Marks per Minute (MEMS),
/// reserves a light culprit-targeted Detox quota, enforces a global cross-bucket
/// topic-interleaving partition matroid (`cap=1 -> cap=2 -> uncapped`), and interleaves
/// consecutive items across subject domains.
#[must_use]
pub fn score_and_select_plan(
    cfg: &SchedulerConfig,
    budget_mins: u32,
    days_to_exam: i64,
    desired_r: f32,
    topics: &HashMap<String, TopicPlanInput>,
    candidates: &[ItemPlanInput],
    detox: &DetoxPlanInput,
) -> DailyPlan {
    let budget_secs = budget_mins.max(10) * 60;
    let detox_cap = (f64::from(budget_secs) * cfg.detox_budget_ratio.clamp(0.0, 0.5)) as u32;
    let mut topic_used: HashMap<&str, usize> = HashMap::new();
    let mut seen_ids: HashSet<&str> = HashSet::new();
    let mut total_used = 0u32;
    let mut detox_used = 0u32;
    let mut detox_items: Vec<PlannedItem> = Vec::new();

    // Index active Detox candidates once.
    let mut culprit_rank: HashMap<&str, usize> = HashMap::new();
    for (idx, tid) in detox.culprit_topics.iter().enumerate() {
        culprit_rank.entry(tid.as_str()).or_insert(idx);
    }
    let is_cold_speed =
        detox.prescription == DetoxPrescription::SpeedLadder && detox.culprit_topics.is_empty();
    let mut detox_pool: Vec<(u8, usize, bool, f64, i64, &ItemPlanInput)> = candidates
        .iter()
        .filter(|c| c.q_type == detox.target_q_type)
        .filter_map(|c| {
            let t = topics.get(&c.topic_id)?;
            let tier = if culprit_rank.contains_key(c.topic_id.as_str()) {
                0u8
            } else if t.prereq_boost == 0.0 && !c.active_fm {
                1u8
            } else {
                2u8
            };
            let crank = culprit_rank
                .get(c.topic_id.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            // Acute prescriptions prefer unseen culprit items; cold-start SpeedLadder
            // drills familiar seen items (or lowest-weight fallback) so top-ROI topics
            // remain at the front of RoiFrontier.
            let seen_key = if is_cold_speed { !c.is_seen } else { c.is_seen };
            let weight_key = if is_cold_speed {
                t.cs_weight
            } else {
                -t.cs_weight
            };
            Some((tier, crank, seen_key, weight_key, -c.year, c))
        })
        .collect();
    detox_pool.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.total_cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| a.5.item_id.cmp(&b.5.item_id))
    });

    // Step A: Reserve light Detox quota obeying cap=1 per topic/day (fallback uncapped only
    // when fewer distinct target_q_type topics exist than detox_cap allows).
    for &allow_repeat_topic in &[false, true] {
        if detox_used >= detox_cap {
            break;
        }
        for &(_, _, _, _, _, c) in &detox_pool {
            if detox_used + c.est_secs > detox_cap && detox_used > 0 {
                continue;
            }
            if total_used + c.est_secs > budget_secs && total_used > 0 {
                continue;
            }
            let tcount = topic_used.get(c.topic_id.as_str()).copied().unwrap_or(0);
            if !allow_repeat_topic && tcount >= 1 {
                continue;
            }
            if seen_ids.insert(c.item_id.as_str()) {
                *topic_used.entry(c.topic_id.as_str()).or_default() += 1;
                detox_used += c.est_secs;
                total_used += c.est_secs;
                detox_items.push(PlannedItem {
                    item_id: c.item_id.clone(),
                    item_scope: "QUESTION".into(),
                    topic_id: c.topic_id.clone(),
                    bucket: PlanBucket::Detox,
                    est_secs: c.est_secs,
                    rationale: detox.reason.clone(),
                });
            }
        }
    }

    // Step B: Score all remaining candidates by Marginal Expected Marks per Minute (MEMS).
    let mut scored: Vec<(f64, bool, i64, &ItemPlanInput, PlanBucket, String)> =
        Vec::with_capacity(candidates.len());
    for c in candidates {
        if seen_ids.contains(c.item_id.as_str()) {
            continue;
        }
        let Some(t) = topics.get(&c.topic_id) else {
            continue;
        };
        let breadth_hrs = (t.est_study_mins.max(15.0)) / 60.0;
        let focus_mult = if t.focus_boosted { 1.15 } else { 1.0 };
        let unit_w = (t.cs_weight / breadth_hrs) * focus_mult * (1.0 + t.prereq_boost);
        let raw_roi = (t.cs_weight * (1.0 - t.r_now)) / breadth_hrs;
        let gain = if c.active_fm {
            t.delta_r_exam.max(f64::from(c.delta_r_item_exam)).max(0.25) * unit_w * cfg.fm_boost
        } else if !c.is_seen {
            t.delta_r_exam * unit_w
        } else {
            (cfg.repeat_transfer_factor * t.delta_r_exam + 0.35 * f64::from(c.delta_r_item_exam))
                * unit_w
        };
        // `est_secs` in GATE packs is strictly a depth proxy (90s for 1m, 165s for 2m),
        // so topic-level gain is already normalized per study hour via `breadth_hrs`.
        // Keeping `density = gain` prevents starving 2-mark problems in favor of short 1-mark repeats.
        let density = gain;

        let (bucket, rationale) = if c.active_fm {
            (
                PlanBucket::DecayRescue,
                "False-mastery misconception rescue".to_string(),
            )
        } else if let Some(ref downstream) = t.prereq_for {
            (
                PlanBucket::PrereqRemediation,
                format!("{} before retrying {downstream}", t.prereq_label),
            )
        } else if c.is_seen && c.r_item_now < desired_r {
            (
                PlanBucket::DecayRescue,
                format!(
                    "Predicted recall {:.0}% < target {:.0}%",
                    c.r_item_now * 100.0,
                    desired_r * 100.0
                ),
            )
        } else if t.focus_boosted {
            (
                PlanBucket::RoiFrontier,
                format!(
                    "Focus boost · ROI ({raw_roi:.2} marks/hr, recall {:.0}%)",
                    t.r_now * 100.0
                ),
            )
        } else {
            (
                PlanBucket::RoiFrontier,
                format!(
                    "High ROI ({raw_roi:.2} marks/hr, recall {:.0}%)",
                    t.r_now * 100.0
                ),
            )
        };
        scored.push((density, !c.is_seen, c.year, c, bucket, rationale));
    }
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.item_id.cmp(&b.3.item_id))
    });

    // Global cross-bucket partition matroid:
    // Round 1: max 1 Q/topic/day (skip fresh non-FM repeats < 0.75d).
    // Round 2: max 2 Q/topic/day (skip fresh non-FM repeats < 0.75d).
    // Round 3: uncapped fallback (only if budget still has spare time).
    let mut main_items: Vec<(String, PlannedItem)> = Vec::new();
    for &(topic_cap, skip_same_day_repeat) in &[(1usize, true), (2usize, true), (usize::MAX, false)]
    {
        if total_used >= budget_secs {
            break;
        }
        for &(_, _, _, c, bucket, ref rationale) in &scored {
            if total_used + c.est_secs > budget_secs && total_used > 0 {
                continue;
            }
            if seen_ids.contains(c.item_id.as_str()) {
                continue;
            }
            if skip_same_day_repeat && c.is_seen && !c.active_fm && c.item_elapsed_days < 0.75 {
                continue;
            }
            let tcount = topic_used.get(c.topic_id.as_str()).copied().unwrap_or(0);
            if tcount >= topic_cap {
                continue;
            }
            seen_ids.insert(c.item_id.as_str());
            *topic_used.entry(c.topic_id.as_str()).or_default() += 1;
            total_used += c.est_secs;
            main_items.push((
                c.domain.clone(),
                PlannedItem {
                    item_id: c.item_id.clone(),
                    item_scope: "QUESTION".into(),
                    topic_id: c.topic_id.clone(),
                    bucket,
                    est_secs: c.est_secs,
                    rationale: rationale.clone(),
                },
            ));
        }
    }

    // Step C: Domain-interleaved presentation order (discriminative contrast).
    let mut items: Vec<PlannedItem> = Vec::with_capacity(main_items.len() + detox_items.len());
    let mut placed = vec![false; main_items.len()];
    let mut last_domain: Option<String> = None;
    for _ in 0..main_items.len() {
        let next_idx = main_items
            .iter()
            .enumerate()
            .find(|(i, (dom, _))| !placed[*i] && last_domain.as_deref() != Some(dom.as_str()))
            .or_else(|| main_items.iter().enumerate().find(|(i, _)| !placed[*i]))
            .map(|(i, _)| i);
        if let Some(i) = next_idx {
            placed[i] = true;
            last_domain = Some(main_items[i].0.clone());
            items.push(main_items[i].1.clone());
        }
    }
    items.extend(detox_items);

    let total_est_secs: u32 = items.iter().map(|i| i.est_secs).sum();
    DailyPlan {
        days_to_exam,
        target_retention: desired_r,
        budget_mins,
        total_est_mins: total_est_secs.div_ceil(60),
        items,
    }
}

/// Deterministic, finite-horizon MEMS + cross-bucket matroid daily queue. No `ORDER BY RANDOM()`.
pub fn build_daily_plan(
    conn: &Connection,
    fsrs: &FSRS,
    budget_mins: u32,
    now_ms: i64,
    exam_ms: i64,
) -> Result<DailyPlan> {
    build_daily_plan_with_config(
        conn,
        fsrs,
        budget_mins,
        now_ms,
        exam_ms,
        &SchedulerConfig::DEFAULT,
    )
}

/// Like [`build_daily_plan`] with an explicit [`SchedulerConfig`] (used by Successive Halving).
pub fn build_daily_plan_with_config(
    conn: &Connection,
    fsrs: &FSRS,
    budget_mins: u32,
    now_ms: i64,
    exam_ms: i64,
    cfg: &SchedulerConfig,
) -> Result<DailyPlan> {
    let days_to_exam =
        (exam_ms.saturating_sub(now_ms) as f64 / MS_PER_DAY_MS as f64).floor() as i64;
    let desired_r = cfg.retention_policy.target(days_to_exam);
    let since_7d = now_ms - 7 * MS_PER_DAY_MS;

    // 1. Sync topic-level FSRS-7 memory projection incrementally (O(new attempts)).
    let topic_states = ensure_topic_fsrs_states(conn, fsrs)?;

    // 2. Load focus domains, 7d CONCEPT_GAP topics, and active topic metadata + prereq DAG.
    let focus_domains: HashSet<String> = conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key = 'focus_subjects'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|list| list.into_iter().collect())
        .unwrap_or_default();

    let mut topic_inputs: HashMap<String, TopicPlanInput> = HashMap::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT id, domain, cs_weight, est_study_mins
             FROM content.topics
             WHERE deprecated_2027 = 0 AND cs_weight > 0",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })? {
            let (id, domain, cs_weight, est_study_mins) = row?;
            let (r_now, delta_r_exam) =
                topic_delta_r_at_exam(fsrs, topic_states.get(&id).copied(), now_ms, days_to_exam);
            let focus_boosted = focus_domains.contains(&domain);
            topic_inputs.insert(
                id,
                TopicPlanInput {
                    domain,
                    cs_weight,
                    est_study_mins,
                    focus_boosted,
                    prereq_boost: 0.0,
                    prereq_for: None,
                    prereq_label: "Foundation drill",
                    r_now,
                    delta_r_exam,
                },
            );
        }
    }

    // 2-hop weak prerequisite propagation from recent CONCEPT_GAP attempts.
    let gap_topics: Vec<String> = {
        let mut gap_stmt = conn.prepare_cached(
            "SELECT DISTINCT topic_id FROM attempts
             WHERE error_tag = 'CONCEPT_GAP' AND attempted_at_ms >= ?1
             ORDER BY topic_id ASC",
        )?;
        gap_stmt
            .query_map(params![since_7d], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    if !gap_topics.is_empty() {
        let mut prereq_stmt = conn.prepare_cached(
            "SELECT p.prereq_id FROM content.topic_prereqs p
             JOIN content.topics t ON t.id = p.prereq_id
             JOIN content.topics g ON g.id = p.topic_id
             WHERE p.topic_id = ?1 AND t.deprecated_2027 = 0 AND g.deprecated_2027 = 0
             ORDER BY p.prereq_id ASC",
        )?;
        for failed_topic in gap_topics {
            let direct: Vec<String> = prereq_stmt
                .query_map(params![failed_topic], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for p1 in direct {
                let p1_mastery = topic_inputs.get(&p1).map_or(0.0, |t| t.r_now);
                if p1_mastery >= 0.75 {
                    continue;
                }
                let second_hop: Vec<String> = prereq_stmt
                    .query_map(params![p1], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for p2 in second_hop {
                    if p2 != failed_topic
                        && topic_inputs.get(&p2).is_some_and(|t| t.r_now < 0.50)
                        && let Some(ti) = topic_inputs.get_mut(&p2)
                        && cfg.prereq_2hop_boost > ti.prereq_boost
                    {
                        ti.prereq_boost = cfg.prereq_2hop_boost;
                        ti.prereq_for = Some(failed_topic.clone());
                        ti.prereq_label = "Deep foundation drill";
                    }
                }
                if let Some(ti) = topic_inputs.get_mut(&p1)
                    && cfg.prereq_1hop_boost > ti.prereq_boost
                {
                    ti.prereq_boost = cfg.prereq_1hop_boost;
                    ti.prereq_for = Some(failed_topic.clone());
                    ti.prereq_label = "Foundation drill";
                }
            }
        }
    }

    // 3. Unrecovered false-mastery set (keeps sticky false_mastery_flag audit trail intact).
    let unrecovered_fm: HashSet<String> = {
        let mut stmt = conn.prepare_cached(
            "WITH recent AS (
                SELECT a.item_id, a.is_correct, a.confidence,
                       ROW_NUMBER() OVER (
                         PARTITION BY a.item_id
                         ORDER BY a.attempted_at_ms DESC, a.attempt_id DESC
                       ) AS rn
                FROM attempts a
                JOIN fsrs_states f ON f.item_id = a.item_id
                WHERE f.false_mastery_flag = 1 AND a.is_skipped = 0
             )
             SELECT f.item_id
             FROM fsrs_states f
             LEFT JOIN (
                SELECT item_id,
                       COUNT(*) AS n,
                       SUM(CASE WHEN is_correct = 1 AND confidence = 'SURE' THEN 1 ELSE 0 END) AS ok_sure
                FROM recent
                WHERE rn <= 2
                GROUP BY item_id
             ) r ON r.item_id = f.item_id
             WHERE f.false_mastery_flag = 1
               AND NOT (COALESCE(r.n, 0) = 2 AND COALESCE(r.ok_sure, 0) = 2)",
        )?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?
    };

    // 4. Active Detox prescription & culprit topics.
    let detox_metrics = conn.query_row(DETOX_METRICS_SQL, params![since_7d], |r| {
        Ok(DetoxMetrics {
            total_bleed: r.get(0)?,
            msq_n: r.get(1)?,
            msq_acc: r.get(2)?,
            wrong_n: r.get(3)?,
            calc_errs: r.get(4)?,
            mcq_n: r.get(5)?,
            mcq_marks_possible: r.get(6)?,
            reckless_wrong: r.get(7)?,
        })
    })?;
    let prescription = classify_detox(&detox_metrics);
    let (target_q_type, detox_reason) = match prescription {
        DetoxPrescription::SkipDiscipline => (
            QuestionType::Mcq,
            "Skip-discipline / accuracy detox".to_string(),
        ),
        DetoxPrescription::MsqDeconstructor => (
            QuestionType::Msq,
            "MSQ decomposition detox (low recent MSQ accuracy)".to_string(),
        ),
        DetoxPrescription::CalcSprint => (
            QuestionType::Nat,
            "NAT precision detox (recent calculation slips)".to_string(),
        ),
        DetoxPrescription::SpeedLadder => (
            QuestionType::Mcq,
            "Speed-ladder / accuracy detox".to_string(),
        ),
    };
    let culprit_sql = match prescription {
        DetoxPrescription::SkipDiscipline => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND score_delta < 0
             GROUP BY topic_id
             ORDER BY ABS(SUM(score_delta)) DESC, topic_id ASC"
        }
        DetoxPrescription::MsqDeconstructor => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND q_type = 'MSQ' AND is_correct = 0
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
        DetoxPrescription::CalcSprint => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND error_tag = 'SILLY_CALC'
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
        DetoxPrescription::SpeedLadder => {
            "SELECT topic_id FROM attempts
             WHERE attempted_at_ms >= ?1 AND is_skipped = 0 AND expected_ms > 0
               AND elapsed_ms * 10 > expected_ms * 11
             GROUP BY topic_id
             ORDER BY COUNT(*) DESC, topic_id ASC"
        }
    };
    let culprit_topics: Vec<String> = conn
        .prepare_cached(culprit_sql)?
        .query_map(params![since_7d], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    // 5. Load candidate gradeable active questions (single scan).
    let mut candidates: Vec<ItemPlanInput> = Vec::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT q.id, q.topic_id, t.domain, q.q_type, q.year, q.expected_secs,
                    f.stability, f.stability_fast, f.difficulty, f.last_review_ms
             FROM content.questions q
             JOIN content.topics t ON t.id = q.topic_id
             LEFT JOIN fsrs_states f ON f.item_id = q.id
             WHERE q.gradeable = 1 AND q.deprecated_2027 = 0 AND t.deprecated_2027 = 0 AND t.cs_weight > 0",
        )?;
        for row in stmt.query_map([], |r| {
            let item_id: String = r.get(0)?;
            let topic_id: String = r.get(1)?;
            let domain: String = r.get(2)?;
            let qt_str: String = r.get(3)?;
            let year: i64 = r.get(4)?;
            let est_secs = sql_i64_to_u32(5, r.get::<_, i64>(5)?)?;
            let state_opt: Option<(f64, f64, f64, i64)> = match r.get::<_, Option<f64>>(6)? {
                Some(s) => Some((s, r.get(7)?, r.get(8)?, r.get(9)?)),
                None => None,
            };
            Ok((item_id, topic_id, domain, qt_str, year, est_secs, state_opt))
        })? {
            let (item_id, topic_id, domain, qt_str, year, est_secs, state_opt) = row?;
            let q_type = match qt_str.as_str() {
                "MSQ" => QuestionType::Msq,
                "NAT" => QuestionType::Nat,
                _ => QuestionType::Mcq,
            };
            let active_fm = unrecovered_fm.contains(&item_id);
            let (is_seen, item_elapsed_days, r_item_now, delta_r_item_exam) = match state_opt {
                Some((s, sf, d, last_ms)) => {
                    let elapsed =
                        ((now_ms.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32)).max(0.0);
                    let ms = MemoryState {
                        stability: s as f32,
                        stability_fast: sf as f32,
                        difficulty: d as f32,
                    };
                    let (r_now, delta) = if active_fm || elapsed >= 0.75 {
                        delta_r_at_exam(fsrs, ms, elapsed, days_to_exam, desired_r)
                    } else {
                        (
                            fsrs.current_retrievability(ms, elapsed).clamp(0.0, 1.0),
                            0.0,
                        )
                    };
                    (true, elapsed, r_now, delta)
                }
                None => (false, 0.0, 0.0, 0.0),
            };
            candidates.push(ItemPlanInput {
                item_id,
                topic_id,
                domain,
                q_type,
                year,
                est_secs,
                is_seen,
                item_elapsed_days,
                r_item_now,
                delta_r_item_exam,
                active_fm,
            });
        }
    }

    let detox_input = DetoxPlanInput {
        prescription,
        target_q_type,
        reason: detox_reason,
        culprit_topics,
    };
    Ok(score_and_select_plan(
        cfg,
        budget_mins,
        days_to_exam,
        desired_r,
        &topic_inputs,
        &candidates,
        &detox_input,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gate_domain::ErrorCategory;
    use gate_storage::StorageEngine;
    use gate_test_support::TempDirGuard;
    use std::path::Path;

    fn fixture_engine(name: &str, content_db: &Path) -> (StorageEngine, TempDirGuard) {
        let dir = TempDirGuard::new(name);
        let user = dir.path().join("user.db");
        let engine = StorageEngine::open(&user, content_db, "dev_test".into()).unwrap();
        (engine, dir)
    }

    #[test]
    fn grade_response_handles_alternatives_ranges_and_penalties() {
        let mcq = AnswerSpec::Mcq {
            alternatives: vec![2, 3],
        };
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 3 }, 2, -0.6667),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 1 }, 2, -0.6667),
            (false, false, -0.6667)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Skipped, 2, -0.6667),
            (false, true, 0.0)
        );

        let msq = AnswerSpec::Msq {
            alternatives: vec![12, 13],
        };
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 12 }, 1, 0.0),
            (true, false, 1.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 4 }, 1, 0.0),
            (false, false, 0.0)
        );

        let nat = AnswerSpec::Nat {
            ranges: vec![(13.3, 13.3), (13.5, 13.5)],
        };
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: 13.5 }, 2, 0.0),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: f64::NAN }, 2, 0.0),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(
                &nat,
                &UserResponse::Nat {
                    value: f64::INFINITY
                },
                2,
                0.0
            ),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&nat, &UserResponse::Nat { value: 13.3 }, 2, 0.0),
            (true, false, 2.0)
        );
        assert_eq!(
            grade_response(&mcq, &UserResponse::Mcq { idx: 4 }, 2, f64::NAN),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 0 }, 1, 0.0),
            (false, false, 0.0)
        );
        assert_eq!(
            grade_response(&msq, &UserResponse::Msq { mask: 16 }, 1, 0.0),
            (false, false, 0.0)
        );
    }

    #[test]
    fn auto_rating_matrix_and_retention_ratchet() {
        let e = 100_000;
        assert_eq!(
            auto_fsrs_rating(false, ConfidenceLevel::Sure, 90_000, e),
            (1, true)
        );
        assert_eq!(
            auto_fsrs_rating(false, ConfidenceLevel::Guess, 90_000, e),
            (1, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Guess, 10_000, e),
            (1, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Fifty, 90_000, e),
            (2, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 140_000, e),
            (3, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 140_100, e),
            (2, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 70_000, e),
            (3, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 69_900, e),
            (4, false)
        );
        assert_eq!(
            auto_fsrs_rating(true, ConfidenceLevel::Sure, 0, 0),
            (4, false)
        );
        // Topic-level FSRS-7 finite-horizon MEMS eliminated sensitivity to countdown
        // retention ratchets; constant 0.90 tied [0.88..0.92] and [0.88..0.94] identically
        // across 20 seeds while avoiding final-week churn.
        for d in [-5, 0, 1, 6, 7, 21, 22, 60, 61, 90] {
            assert_eq!(target_retention(d), 0.90, "days_to_exam={d}");
        }
    }

    #[test]
    fn evaluate_and_schedule_clamps_exam_and_uses_fractional_elapsed() {
        let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
        let content = root.join("out/content.db");
        if !content.is_file() {
            return;
        }
        let (mut engine, _dir) = fixture_engine("evaluate", &content);
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 10 * MS_PER_DAY_MS; // 10 days out -> const 0.90 target, clamp cap 4d
        assert_eq!(target_retention(10), 0.90);
        let item = "CS-2026-S1-Q1";
        let (v1, p1) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: item,
                response: &UserResponse::Skipped,
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 0,
                now_ms: now,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(v1.fsrs_rating, 1);
        assert!(
            v1.next_interval_days <= 4.0 + 1e-6,
            "exam clamp violated: {}",
            v1.next_interval_days
        );
        let SyncEventPayload::Attempt {
            prev_state,
            elapsed_days_f32,
            ..
        } = &p1
        else {
            panic!("expected Attempt payload");
        };
        assert!(prev_state.is_none());
        assert_eq!(*elapsed_days_f32, 0.0);
        engine.record_event(now, &p1).unwrap();

        // Same-day second attempt: elapsed_days_f32 must be fractional, not 0.
        let later = now + 43_200_000; // 12 hours
        let (v2, p2) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: item,
                response: &UserResponse::Skipped,
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 0,
                now_ms: later,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(v2.fsrs_rating, 1);
        let SyncEventPayload::Attempt {
            prev_state,
            elapsed_days_f32,
            ..
        } = &p2
        else {
            panic!("expected Attempt payload");
        };
        assert!((*elapsed_days_f32 - 0.5).abs() < 1e-6);
        assert!(prev_state.is_some());
        assert!(v2.next_due_ms > later);
    }

    #[test]
    fn daily_plan_is_deterministic_and_respects_budget() {
        let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
        let content = root.join("out/content.db");
        if !content.is_file() {
            return;
        }
        let (mut engine, _dir) = fixture_engine("plan", &content);
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 47 * MS_PER_DAY_MS;
        // Seed real wrong Sure attempts (matching each item's q_type) so DecayRescue and Bucket 2 have genuine signal.
        let mut first_attempt_id = None;
        for (i, item) in ["CS-2026-S1-Q1", "CS-2026-S1-Q2", "CS-2026-S1-Q3"]
            .iter()
            .enumerate()
        {
            let q_type: String = engine
                .conn
                .query_row(
                    "SELECT q_type FROM content.questions WHERE id = ?1",
                    params![item],
                    |r| r.get(0),
                )
                .unwrap();
            let wrong = match q_type.as_str() {
                "MCQ" => UserResponse::Mcq { idx: 9 },
                "MSQ" => UserResponse::Msq { mask: 0 },
                _ => UserResponse::Nat { value: f64::NAN },
            };
            let (verdict, payload) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: item,
                    response: &wrong,
                    confidence: ConfidenceLevel::Sure,
                    elapsed_ms: 60_000,
                    now_ms: now + i as i64 * 1000,
                    exam_ms: exam,
                },
            )
            .unwrap();
            assert!(verdict.false_mastery);
            if first_attempt_id.is_none() {
                first_attempt_id = Some(verdict.attempt_id);
            }
            engine
                .record_event(now + i as i64 * 1000, &payload)
                .unwrap();
        }
        engine
            .record_event(
                now + 10_000,
                &SyncEventPayload::ErrorTag {
                    attempt_id: first_attempt_id.unwrap(),
                    tag: ErrorCategory::ConceptGap,
                },
            )
            .unwrap();

        let p1 = build_daily_plan(&engine.conn, &fsrs, 60, now, exam).unwrap();
        let p2 = build_daily_plan(&engine.conn, &fsrs, 60, now, exam).unwrap();
        assert_eq!(p1.items.len(), p2.items.len());
        assert_eq!(p1.total_est_mins, p2.total_est_mins);
        assert_eq!(p1.target_retention, 0.90);
        assert!(
            p1.total_est_mins <= 60,
            "plan exceeded budget: {}",
            p1.total_est_mins
        );
        let ids: HashSet<&str> = p1.items.iter().map(|i| i.item_id.as_str()).collect();
        assert_eq!(ids.len(), p1.items.len(), "duplicate planned items");
        assert!(p1.items.iter().any(|i| i.bucket == PlanBucket::DecayRescue));
        assert!(p1.items.iter().any(|i| i.bucket == PlanBucket::RoiFrontier));
    }

    #[test]
    fn daily_plan_serves_msq_detox_for_msq_deconstructor() {
        let dir = TempDirGuard::new("msq_detox_parity");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "detox_test", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('os.sync', 'os', 'Sync', 3.0, 60, 0)",
                [],
            )
            .unwrap();
        for (id, q_type, ans) in [
            ("MSQ-1", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-2", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-3", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-4", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MSQ-5", "MSQ", r#"{"mode":"msq","alternatives":[1]}"#),
            ("MCQ-1", "MCQ", r#"{"mode":"mcq","alternatives":[0]}"#),
        ] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1, 'os.sync', ?2, 2, 0.0, 120, 3, 2026,
                             ?3, 'OFFICIAL', 1, 0, '[]', '[]', ?1)",
                    params![id, q_type, ans],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 45 * MS_PER_DAY_MS;
        // 4 zero-penalty wrong MSQ attempts -> total_bleed = 0, msq_n = 4, msq_acc = 0.0.
        for (i, id) in ["MSQ-1", "MSQ-2", "MSQ-3", "MSQ-4"].iter().enumerate() {
            let (_, payload) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: id,
                    response: &UserResponse::Msq { mask: 2 },
                    confidence: ConfidenceLevel::Fifty,
                    elapsed_ms: 90_000,
                    now_ms: now + i as i64 * 1000,
                    exam_ms: exam,
                },
            )
            .unwrap();
            engine
                .record_event(now + i as i64 * 1000, &payload)
                .unwrap();
        }

        let plan = build_daily_plan(&engine.conn, &fsrs, 60, now + 10_000, exam).unwrap();
        let detox_items: Vec<_> = plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::Detox)
            .collect();
        assert!(!detox_items.is_empty(), "expected at least one Detox item");
        for item in detox_items {
            assert!(
                item.item_id.starts_with("MSQ-"),
                "expected MSQ detox item, got {}",
                item.item_id
            );
            assert!(item.rationale.contains("MSQ"), "{}", item.rationale);
        }
    }

    #[test]
    fn daily_plan_propagates_negative_expected_secs_error() {
        let dir = TempDirGuard::new("neg_expected_secs");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "corrupt", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('ga.quant', 'ga', 'Quant', 5.0, 60, 0)",
                [],
            )
            .unwrap();
        cconn
            .execute(
                "INSERT INTO questions
                    (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                     answer_json, answer_source, gradeable, deprecated_2027,
                     prompt_ast, solution_ast, source_label)
                 VALUES ('BAD-1', 'ga.quant', 'MCQ', 1, -0.33, -10, 3, 2026,
                         '{\"mode\":\"mcq\",\"alternatives\":[0]}', 'OFFICIAL', 1, 0,
                         '[]', '[]', 'BAD-1')",
                [],
            )
            .unwrap();
        drop(cconn);

        let engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let err = build_daily_plan(&engine.conn, &fsrs, 30, now, now + 30 * MS_PER_DAY_MS)
            .expect_err("negative expected_secs must not be silently dropped");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("Conversion error") && msg.contains("number too small"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn daily_plan_boosts_focus_subjects_deterministically() {
        let dir = TempDirGuard::new("focus_boost");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(&content_path, "focus", "1", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('ga.quant', 'ga', 'Quant', 5.0, 60, 0),
                        ('os.sync', 'os', 'Sync', 4.6, 60, 0)",
                [],
            )
            .unwrap();
        for (id, topic, q_type, ans) in [
            (
                "GA-1",
                "ga.quant",
                "MSQ",
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "OS-1",
                "os.sync",
                "MSQ",
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
        ] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1, ?2, ?3, 1, 0.0, 90, 3, 2026,
                             ?4, 'OFFICIAL', 1, 0,
                             '[]', '[]', ?1)",
                    params![id, topic, q_type, ans],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_test".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 45 * MS_PER_DAY_MS;
        let base_plan = build_daily_plan(&engine.conn, &fsrs, 30, now, exam).unwrap();
        let base_roi: Vec<_> = base_plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::RoiFrontier)
            .collect();
        assert_eq!(base_roi[0].topic_id, "ga.quant");

        // Boost `os`: 4.6 * 1.15 = 5.29 > 5.0 -> os.sync moves ahead deterministically.
        engine
            .record_event(
                now,
                &SyncEventPayload::PrefUpdated {
                    key: "focus_subjects".into(),
                    val_json: r#"["os"]"#.into(),
                },
            )
            .unwrap();
        let boosted_plan = build_daily_plan(&engine.conn, &fsrs, 30, now, exam).unwrap();
        let boosted_roi: Vec<_> = boosted_plan
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::RoiFrontier)
            .collect();
        assert_eq!(boosted_roi[0].topic_id, "os.sync");
        assert!(boosted_roi[0].rationale.contains("Focus boost"));
    }

    #[test]
    fn false_mastery_graduation_and_skip_floor() {
        let dir = gate_test_support::TempDirGuard::new("fm_grad");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn =
            StorageEngine::create_content_db(&content_path, "fm-grad", "test", 1_766_000_000_000)
                .unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('os.mem','os','Mem',10.0,60,0)",
                [],
            )
            .unwrap();
        cconn
            .execute(
                "INSERT INTO questions
                    (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                     answer_json, answer_source, gradeable, deprecated_2027,
                     prompt_ast, solution_ast, source_label)
                 VALUES ('q1','os.mem','MCQ',2,-0.6667,120,3,2026,'{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]','q1'),
                        ('q2','os.mem','MCQ',2,-0.6667,120,3,2026,'{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]','q2')",
                [],
            )
            .unwrap();
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_fm".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 20 * MS_PER_DAY_MS;

        // 1. Skipped MCQ outside final 10 days gets 2.0d floor.
        let (vs, ps) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q2",
                response: &UserResponse::Skipped,
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 5_000,
                now_ms: now,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert_eq!(vs.fsrs_rating, 1);
        assert!(
            vs.next_interval_days >= 2.0,
            "got {}",
            vs.next_interval_days
        );
        engine.record_event(now, &ps).unwrap();

        // 2. Wrong + SURE triggers false-mastery rescue in Bucket 1.
        let (v0, p0) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q1",
                response: &UserResponse::Mcq { idx: 0 },
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 60_000,
                now_ms: now + 1000,
                exam_ms: exam,
            },
        )
        .unwrap();
        assert!(v0.false_mastery);
        engine.record_event(now + 1000, &p0).unwrap();

        let plan1 = build_daily_plan(&engine.conn, &fsrs, 30, now + 2000, exam).unwrap();
        let q1_b1 = plan1
            .items
            .iter()
            .find(|i| i.item_id == "q1" && i.bucket == PlanBucket::DecayRescue)
            .expect("q1 must be rescued initially");
        assert!(q1_b1.rationale.contains("False-mastery"));

        // 3. One Correct + SURE is not yet graduated.
        let (_, p1) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q1",
                response: &UserResponse::Mcq { idx: 1 },
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 60_000,
                now_ms: now + MS_PER_DAY_MS,
                exam_ms: exam + MS_PER_DAY_MS,
            },
        )
        .unwrap();
        engine.record_event(now + MS_PER_DAY_MS, &p1).unwrap();
        let plan2 =
            build_daily_plan(&engine.conn, &fsrs, 30, now + MS_PER_DAY_MS + 1000, exam).unwrap();
        assert!(
            plan2
                .items
                .iter()
                .any(|i| i.item_id == "q1" && i.rationale.contains("False-mastery"))
        );

        // 4. Hesitant Correct + FIFTY resets streak; still not graduated.
        let (_, pf) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q1",
                response: &UserResponse::Mcq { idx: 1 },
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 60_000,
                now_ms: now + 2 * MS_PER_DAY_MS,
                exam_ms: exam + 2 * MS_PER_DAY_MS,
            },
        )
        .unwrap();
        engine.record_event(now + 2 * MS_PER_DAY_MS, &pf).unwrap();

        // 5. Two consecutive Correct + SURE graduate q1 from the 2.0x override
        // while keeping fsrs_states.false_mastery_flag = 1 for audit history.
        for day in [3i64, 5] {
            let ts = now + day * MS_PER_DAY_MS;
            let (_, pok) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: "q1",
                    response: &UserResponse::Mcq { idx: 1 },
                    confidence: ConfidenceLevel::Sure,
                    elapsed_ms: 60_000,
                    now_ms: ts,
                    exam_ms: ts + 60 * MS_PER_DAY_MS,
                },
            )
            .unwrap();
            engine.record_event(ts, &pok).unwrap();
        }
        let fm_flag: i64 = engine
            .conn
            .query_row(
                "SELECT false_mastery_flag FROM fsrs_states WHERE item_id = 'q1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fm_flag, 1, "audit flag must remain sticky");
        let plan_grad = build_daily_plan(
            &engine.conn,
            &fsrs,
            30,
            now + 6 * MS_PER_DAY_MS,
            now + 66 * MS_PER_DAY_MS,
        )
        .unwrap();
        assert!(
            !plan_grad
                .items
                .iter()
                .any(|i| i.item_id == "q1" && i.rationale.contains("False-mastery")),
            "recovered item must graduate from False-mastery override"
        );
    }

    #[test]
    fn two_hop_prereq_pass1_coverage_and_culprit_detox() {
        let dir = gate_test_support::TempDirGuard::new("sched_root");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn = StorageEngine::create_content_db(
            &content_path,
            "sched-root",
            "test",
            1_766_000_000_000,
        )
        .unwrap();
        for (id, weight) in [("t.a", 10.0), ("t.b", 12.0), ("t.c", 15.0)] {
            cconn
                .execute(
                    "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                     VALUES (?1,'cs',?1,?2,60,0)",
                    params![id, weight],
                )
                .unwrap();
        }
        // 2-hop chain: t.c -> t.b -> t.a
        cconn
            .execute(
                "INSERT INTO topic_prereqs (topic_id, prereq_id, strength)
                 VALUES ('t.c','t.b',1.0), ('t.b','t.a',1.0)",
                [],
            )
            .unwrap();
        for (id, tid, qt, year, ans) in [
            (
                "c1",
                "t.c",
                "MSQ",
                2026,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "c2",
                "t.c",
                "MCQ",
                2026,
                r#"{"mode":"mcq","alternatives":[1]}"#,
            ),
            (
                "b1",
                "t.b",
                "MCQ",
                2026,
                r#"{"mode":"mcq","alternatives":[1]}"#,
            ),
            (
                "a1",
                "t.a",
                "MSQ",
                2018,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a2",
                "t.a",
                "MSQ",
                2019,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "b2",
                "t.b",
                "MSQ",
                2026,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a3",
                "t.a",
                "MSQ",
                2017,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a4",
                "t.a",
                "MSQ",
                2016,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a5",
                "t.a",
                "MSQ",
                2015,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a6",
                "t.a",
                "MSQ",
                2014,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a7",
                "t.a",
                "MSQ",
                2013,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
            (
                "a8",
                "t.a",
                "MSQ",
                2012,
                r#"{"mode":"msq","alternatives":[1]}"#,
            ),
        ] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1,?2,?3,2,0.0,120,3,?4,?5,'OFFICIAL',1,0,'[]','[]',?1)",
                    params![id, tid, qt, year, ans],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_root".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000;
        let exam = now + 45 * MS_PER_DAY_MS;

        // Pass 1 ROI coverage visits all 3 unvisited topics before taking a 2nd item from t.c.
        let p_cov = build_daily_plan(&engine.conn, &fsrs, 20, now, exam).unwrap();
        let roi_topics: Vec<&str> = p_cov
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::RoiFrontier)
            .map(|i| i.topic_id.as_str())
            .collect();
        let unique: HashSet<&str> = roi_topics.iter().copied().collect();
        assert_eq!(
            unique.len(),
            3,
            "expected all 3 topics covered in pass 1: {roi_topics:?}"
        );

        // 4 wrong MSQs on older topic t.a + CONCEPT_GAP on t.c:
        // -> Bucket 2 orders root t.a before t.b
        // -> Bucket 4 MSQ detox picks older culprit t.a over newer non-culprit b2 (2026)
        for (i, qid) in ["a1", "a2", "a3", "a4"].into_iter().enumerate() {
            let ts = now + (i as i64) * 1000;
            let (_, p) = evaluate_and_schedule(
                &engine.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: None,
                    item_id: qid,
                    response: &UserResponse::Msq { mask: 0 },
                    confidence: ConfidenceLevel::Fifty,
                    elapsed_ms: 90_000,
                    now_ms: ts,
                    exam_ms: exam,
                },
            )
            .unwrap();
            engine.record_event(ts, &p).unwrap();
        }
        let (vc, pc) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "c2",
                response: &UserResponse::Mcq { idx: 0 },
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 90_000,
                now_ms: now + 5000,
                exam_ms: exam,
            },
        )
        .unwrap();
        engine.record_event(now + 5000, &pc).unwrap();
        engine
            .record_event(
                now + 5500,
                &SyncEventPayload::ErrorTag {
                    attempt_id: vc.attempt_id,
                    tag: ErrorCategory::ConceptGap,
                },
            )
            .unwrap();

        let p2 = build_daily_plan(&engine.conn, &fsrs, 60, now + 10_000, exam).unwrap();
        let b2_items: Vec<&PlannedItem> = p2
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::PrereqRemediation)
            .collect();
        // Global matroid already placed culprit t.a in Detox (Round 1), so PrereqRemediation
        // puts 1-hop t.b in Round 1 and elevates 2-hop root t.a ("Deep foundation drill") ahead
        // of remaining items in Round 2.
        assert_eq!(
            b2_items.first().map(|i| i.topic_id.as_str()),
            Some("t.b"),
            "Round 1 PrereqRemediation covers t.b while t.a sits in Detox: {b2_items:?}"
        );
        assert!(
            b2_items
                .iter()
                .any(|i| i.topic_id == "t.a" && i.rationale.contains("Deep foundation drill")),
            "2-hop root t.a must receive Deep foundation drill rationale: {b2_items:?}"
        );
        let detox: Vec<&PlannedItem> = p2
            .items
            .iter()
            .filter(|i| i.bucket == PlanBucket::Detox)
            .collect();
        assert!(!detox.is_empty());
        assert_eq!(
            detox.first().map(|i| i.topic_id.as_str()),
            Some("t.a"),
            "culprit MSQ detox must pick older t.a first: {detox:?}"
        );
        let detox_topics: HashSet<&str> = detox.iter().map(|i| i.topic_id.as_str()).collect();
        assert_eq!(
            detox_topics.len(),
            detox.len(),
            "Detox must cap at 1 Q/topic/day: {detox:?}"
        );
        assert_eq!(
            detox.get(1).map(|i| i.topic_id.as_str()),
            Some("t.c"),
            "fallback must prefer highest cs_weight (t.c=15 > t.b=12): {detox:?}"
        );
    }

    #[test]
    fn topic_fsrs_states_incremental_out_of_order_and_lucky_guesses() {
        let dir = TempDirGuard::new("topic_fsrs");
        let content_path = dir.path().join("content.db");
        let user_path = dir.path().join("user.db");
        let cconn =
            StorageEngine::create_content_db(&content_path, "topic-fsrs", "test", 0).unwrap();
        cconn
            .execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES ('os.vm','os','VM',10.0,60,0)",
                [],
            )
            .unwrap();
        for id in ["q1", "q2", "q3"] {
            cconn
                .execute(
                    "INSERT INTO questions
                        (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year,
                         answer_json, answer_source, gradeable, deprecated_2027,
                         prompt_ast, solution_ast, source_label)
                     VALUES (?1,'os.vm','MCQ',2,-0.6667,120,3,2026,
                             '{\"mode\":\"mcq\",\"alternatives\":[1]}','OFFICIAL',1,0,'[]','[]',?1)",
                    params![id],
                )
                .unwrap();
        }
        drop(cconn);

        let mut engine = StorageEngine::open(&user_path, &content_path, "dev_tfs".into()).unwrap();
        let fsrs = FSRS::default();
        let now = 1_766_000_000_000i64;
        let exam = now + 45 * MS_PER_DAY_MS;

        // Lucky guess must keep topic retrievability at 0.0.
        let (_, pg) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q1",
                response: &UserResponse::Mcq { idx: 1 },
                confidence: ConfidenceLevel::Guess,
                elapsed_ms: 20_000,
                now_ms: now,
                exam_ms: exam,
            },
        )
        .unwrap();
        engine.record_event(now, &pg).unwrap();
        let r0 = topic_retrievabilities(&engine.conn, &fsrs, now + 1000).unwrap();
        assert_eq!(r0.get("os.vm").copied().unwrap_or(0.0), 0.0);

        // Real spaced Sure right on day 5 raises topic retrievability > 0.0.
        let ts5 = now + 5 * MS_PER_DAY_MS;
        let (_, p2) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q2",
                response: &UserResponse::Mcq { idx: 1 },
                confidence: ConfidenceLevel::Sure,
                elapsed_ms: 90_000,
                now_ms: ts5,
                exam_ms: exam,
            },
        )
        .unwrap();
        engine.record_event(ts5, &p2).unwrap();
        let inc_state = ensure_topic_fsrs_states(&engine.conn, &fsrs).unwrap()["os.vm"];
        assert_eq!(inc_state.real_correct_n, 1);
        assert!(inc_state.retrievability_at(&fsrs, ts5) > 0.5);
        assert!(
            inc_state.retrievability_at(&fsrs, ts5 + 35 * MS_PER_DAY_MS)
                < inc_state.retrievability_at(&fsrs, ts5 + 2 * MS_PER_DAY_MS),
            "topic recall must decay smoothly over time"
        );

        // Out-of-order attempt on day 2 invalidates topic_fsrs_states and matches full replay.
        let ts2 = now + 2 * MS_PER_DAY_MS;
        let (_, p3) = evaluate_and_schedule(
            &engine.conn,
            &fsrs,
            &AttemptRequest {
                session_id: None,
                item_id: "q3",
                response: &UserResponse::Mcq { idx: 0 },
                confidence: ConfidenceLevel::Fifty,
                elapsed_ms: 90_000,
                now_ms: ts2,
                exam_ms: exam,
            },
        )
        .unwrap();
        engine.record_event(ts2, &p3).unwrap();
        let after_ooo = ensure_topic_fsrs_states(&engine.conn, &fsrs).unwrap()["os.vm"];
        engine.replay_all_events().unwrap();
        let after_replay = ensure_topic_fsrs_states(&engine.conn, &fsrs).unwrap()["os.vm"];
        assert_eq!(after_ooo, after_replay);
    }

    #[test]
    fn cross_bucket_matroid_mems_and_domain_interleaving() {
        let fsrs = FSRS::default();
        let stable_mem = fsrs
            .next_states_with_elapsed_days(None, 0.90, 0.0)
            .unwrap()
            .easy
            .memory;
        let weak_mem = fsrs
            .next_states_with_elapsed_days(None, 0.90, 0.0)
            .unwrap()
            .again
            .memory;
        let (_, d_stable) = delta_r_at_exam(&fsrs, stable_mem, 1.0, 30, 0.90);
        let (_, d_weak) = delta_r_at_exam(&fsrs, weak_mem, 1.0, 30, 0.90);
        assert!(
            d_weak > d_stable,
            "imminent-lapse item must have higher exam gain: {d_weak} <= {d_stable}"
        );

        let mut topics = HashMap::new();
        for (id, dom, w) in [
            ("os.a", "os", 10.0),
            ("os.b", "os", 9.0),
            ("cn.a", "cn", 8.0),
            ("db.a", "db", 7.0),
            ("alg.a", "alg", 6.0),
        ] {
            topics.insert(
                id.to_string(),
                TopicPlanInput {
                    domain: dom.to_string(),
                    cs_weight: w,
                    est_study_mins: 60.0,
                    focus_boosted: false,
                    prereq_boost: 0.0,
                    prereq_for: None,
                    prereq_label: "Foundation drill",
                    r_now: 0.0,
                    delta_r_exam: 0.55,
                },
            );
        }
        let mut candidates = Vec::new();
        for (tid, dom) in [
            ("os.a", "os"),
            ("os.b", "os"),
            ("cn.a", "cn"),
            ("db.a", "db"),
            ("alg.a", "alg"),
        ] {
            for qi in 0..3 {
                candidates.push(ItemPlanInput {
                    item_id: format!("{tid}-Q{qi}"),
                    topic_id: tid.to_string(),
                    domain: dom.to_string(),
                    q_type: QuestionType::Mcq,
                    year: 2026 - qi,
                    est_secs: 120,
                    is_seen: false,
                    item_elapsed_days: 0.0,
                    r_item_now: 0.0,
                    delta_r_item_exam: 0.0,
                    active_fm: false,
                });
            }
        }
        let detox = DetoxPlanInput {
            prescription: DetoxPrescription::SkipDiscipline,
            target_q_type: QuestionType::Mcq,
            reason: "detox".into(),
            culprit_topics: vec!["os.a".into()],
        };
        // 8 min (clamped to 10 min = 5 items) -> 4 distinct topics before any topic repeats.
        let plan = score_and_select_plan(
            &SchedulerConfig::DEFAULT,
            10,
            30,
            0.90,
            &topics,
            &candidates,
            &detox,
        );
        let main: Vec<&PlannedItem> = plan
            .items
            .iter()
            .filter(|i| i.bucket != PlanBucket::Detox)
            .collect();
        let all_topics: HashSet<&str> = plan.items.iter().map(|i| i.topic_id.as_str()).collect();
        assert_eq!(
            all_topics.len(),
            5,
            "all 5 topics must be covered across buckets with zero massing"
        );
        // Verify os.a (already taken by Detox) is never duplicated in Round 1 when 3 others exist.
        assert_eq!(
            main.iter().filter(|i| i.topic_id == "os.a").count(),
            0,
            "Round 1 must avoid duplicating Detox topic os.a: {plan:?}"
        );
        // Domain interleaving must separate os.b from same-domain neighbor when cn.a/db.a exist.
        assert_ne!(
            main[0].topic_id.split('.').next(),
            main[1].topic_id.split('.').next(),
            "consecutive main items should interleave domains: {main:?}"
        );
    }
}
