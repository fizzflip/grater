//! FSRS-7 auto-rating, exam-countdown scheduling, and deterministic daily planner.
//!
//! All grading and planning is pure Rust against local SQLite; no network or LLM.

mod grading;
mod planner;
mod policy;
mod schedule;
mod topic_fsrs;

pub use grading::{UserResponse, auto_fsrs_rating, grade_response};
pub use planner::{
    DailyPlan, DetoxPlanInput, ItemPlanInput, PREREQ_1HOP_MASTERY_THRESHOLD,
    PREREQ_2HOP_MASTERY_THRESHOLD, PlanBucket, PlannedItem, SAME_DAY_REPEAT_CUTOFF_DAYS,
    TopicPlanInput, build_daily_plan, build_daily_plan_with_config, score_and_select_plan,
};
pub use policy::{RetentionPolicy, SchedulerConfig, target_retention};
pub use schedule::{
    AttemptRequest, AttemptVerdict, evaluate_and_schedule, evaluate_and_schedule_with_policy,
};
pub use topic_fsrs::{
    TopicFsrsState, advance_topic_memory, delta_r_at_exam, ensure_topic_fsrs_states,
    topic_delta_r_at_exam, topic_retrievabilities, topic_retrievabilities_in_tx,
    topic_retrievabilities_readonly,
};

#[cfg(test)]
mod tests;
