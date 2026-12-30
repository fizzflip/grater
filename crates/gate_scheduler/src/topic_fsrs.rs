//! Incremental topic-level FSRS-7 memory projection.

use anyhow::Result;
use fsrs::{FSRS, MemoryState};
use gate_domain::{DEFAULT_TARGET_RETENTION, MS_PER_DAY_MS};
use gate_storage::sql_i64_to_u32;
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};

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
    let next =
        fsrs.next_states_with_elapsed_days(prev_mem, DEFAULT_TARGET_RETENTION, elapsed_days)?;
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
pub fn delta_r_at_exam(
    fsrs: &FSRS,
    state: MemoryState,
    elapsed_today_days: f32,
    days_to_exam: i64,
    desired_r: f32,
) -> Result<(f32, f32)> {
    let elapsed = elapsed_today_days.max(0.0);
    let horizon = days_to_exam.max(0) as f32;
    let r_now = fsrs.current_retrievability(state, elapsed).clamp(0.0, 1.0);
    let r_skip = fsrs
        .current_retrievability(state, elapsed + horizon)
        .clamp(0.0, 1.0);
    let next = fsrs.next_states_with_elapsed_days(Some(state), desired_r, elapsed)?;
    let r_rev = fsrs
        .current_retrievability(next.good.memory, horizon)
        .clamp(0.0, 1.0);
    Ok((r_now, (r_rev - r_skip).max(0.0)))
}

/// Computes `(r_now, delta_r_exam)` for a topic state (including unvisited / guess-only topics).
pub fn topic_delta_r_at_exam(
    fsrs: &FSRS,
    state: Option<TopicFsrsState>,
    now_ms: i64,
    days_to_exam: i64,
) -> Result<(f64, f64)> {
    let horizon = days_to_exam.max(0) as f32;
    match state {
        Some(st) if st.real_correct_n > 0 => {
            let elapsed = ((now_ms.saturating_sub(st.last_review_ms) as f32)
                / (MS_PER_DAY_MS as f32))
                .max(0.0);
            let (r_now, delta) = delta_r_at_exam(
                fsrs,
                st.memory(),
                elapsed,
                days_to_exam,
                DEFAULT_TARGET_RETENTION,
            )?;
            Ok((f64::from(r_now), f64::from(delta)))
        }
        _ => {
            let next = fsrs.next_states_with_elapsed_days(None, DEFAULT_TARGET_RETENTION, 0.0)?;
            let r_rev = fsrs
                .current_retrievability(next.good.memory, horizon)
                .clamp(0.0, 1.0);
            Ok((0.0, f64::from(r_rev)))
        }
    }
}

struct FoldedTopicStates {
    states: HashMap<String, (TopicFsrsState, String)>,
    dirty: HashSet<String>,
}

fn fold_topic_fsrs_states(conn: &Connection, fsrs: &FSRS) -> Result<FoldedTopicStates> {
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
            let raw_rating: i64 = r.get(3)?;
            let rating = u8::try_from(raw_rating)
                .ok()
                .filter(|&v| (1..=4).contains(&v))
                .ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Integer,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("invalid fsrs_rating {raw_rating}"),
                        )),
                    )
                })?;
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                rating,
                r.get::<_, i64>(4)? != 0,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut dirty: HashSet<String> = HashSet::new();
    for (tid, aid, ts, rating, is_correct) in deltas {
        let prev = states.get(&tid).map(|(st, _)| *st);
        let next = advance_topic_memory(fsrs, prev, ts, rating, is_correct)?;
        states.insert(tid.clone(), (next, aid));
        dirty.insert(tid);
    }
    Ok(FoldedTopicStates { states, dirty })
}

/// Incrementally folds new non-skipped `attempts` into `topic_fsrs_states` inside
/// a single snapshot transaction. Steady-state calls perform no SQLite writes.
pub fn ensure_topic_fsrs_states(
    conn: &mut Connection,
    fsrs: &FSRS,
) -> Result<HashMap<String, TopicFsrsState>> {
    let tx = conn.transaction()?;
    let FoldedTopicStates { states, dirty } = fold_topic_fsrs_states(&tx, fsrs)?;
    if !dirty.is_empty() {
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
    }
    tx.commit()?;

    Ok(states.into_iter().map(|(k, (st, _))| (k, st)).collect())
}

/// Live FSRS-7 topic retrievabilities at `now_ms`, materializing missing deltas.
pub fn topic_retrievabilities(
    conn: &mut Connection,
    fsrs: &FSRS,
    now_ms: i64,
) -> Result<HashMap<String, f64>> {
    let states = ensure_topic_fsrs_states(conn, fsrs)?;
    Ok(states
        .into_iter()
        .map(|(tid, st)| (tid, st.retrievability_at(fsrs, now_ms)))
        .collect())
}

/// Pure read-only variant of [`topic_retrievabilities`] safe on `SQLITE_OPEN_READ_ONLY`
/// WAL handles: wraps both reads in a single `DEFERRED` snapshot transaction so
/// concurrent writers cannot cause snapshot tearing or double-folding.
pub fn topic_retrievabilities_readonly(
    conn: &mut Connection,
    fsrs: &FSRS,
    now_ms: i64,
) -> Result<HashMap<String, f64>> {
    let tx = conn.transaction()?;
    let FoldedTopicStates { states, .. } = fold_topic_fsrs_states(&tx, fsrs)?;
    Ok(states
        .into_iter()
        .map(|(tid, (st, _))| (tid, st.retrievability_at(fsrs, now_ms)))
        .collect())
}

/// Variant of [`topic_retrievabilities_readonly`] operating within an existing
/// caller-owned read transaction (avoids nested transactions on multi-query reads).
pub fn topic_retrievabilities_in_tx(
    conn: &Connection,
    fsrs: &FSRS,
    now_ms: i64,
) -> Result<HashMap<String, f64>> {
    let FoldedTopicStates { states, .. } = fold_topic_fsrs_states(conn, fsrs)?;
    Ok(states
        .into_iter()
        .map(|(tid, (st, _))| (tid, st.retrievability_at(fsrs, now_ms)))
        .collect())
}
