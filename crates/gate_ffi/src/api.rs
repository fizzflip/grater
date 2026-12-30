//! Coarse synchronous commands bridging Flutter to Rust core.
//!
//! FRB executes sync `pub fn` commands on its worker pool (`wrap_normal`),
//! avoiding a redundant `tokio::spawn_blocking` double hop while still exposing
//! `Future<...>` to Dart. Content reads use a dedicated read-only `content.db`
//! connection, read-only user queries use a WAL `user_ro` connection, and WebP
//! reads use lock-free `pread` on `assets.bin` / APK.

use anyhow::{Context, Result, bail};
use gate_analytics::build_dashboard_with_recalls;
use gate_domain::{ConfidenceLevel, ErrorCategory, SyncEventPayload, now_ms};
use gate_scheduler::{
    AttemptRequest, UserResponse, build_daily_plan, ensure_topic_fsrs_states,
    evaluate_and_schedule, topic_retrievabilities_in_tx,
};
use rusqlite::{OptionalExtension, params};
use std::str::FromStr;

use crate::annotations::{
    get_question_annotation_inner, get_saved_questions_inner, set_question_bookmark_inner,
    set_question_note_inner,
};
use crate::checkpoints::{
    get_checkpoint_drill_ids_inner, get_checkpoints_inner, maybe_record_auto_checkpoint,
    save_checkpoint_inner,
};
use crate::content_queries::{
    get_asset_bytes_inner, get_question_answer_inner, get_question_detail_inner,
    get_similar_questions_inner, search_offline_inner,
};
pub use crate::dto::*;
use crate::mistakes::get_mistakes_inner;
use crate::runtime::{
    export_user_data_inner, export_user_data_to_file_inner, get_exam_date_inner,
    get_user_prefs_inner, import_user_data_from_file_inner, import_user_data_inner,
    init_engine_inner, reset_progress_inner, set_exam_date_inner, set_user_pref_inner, with_rw,
    with_user_ro_fsrs_mut,
};
use crate::sessions::{
    finish_sprint_session_inner, get_sprint_history_inner, start_sprint_session_inner,
};
use crate::syllabus::{
    get_syllabus_progress_inner, get_topic_cards_inner, get_topic_question_ids_inner,
    get_topic_questions_inner, get_topic_titles_inner,
};

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Opens `user_state.db`, attaches read-only `content.db`, opens dedicated
/// read-only connections for `content.db` and WAL `user_state.db`, and binds
/// `AssetStore` (`pread` on `assets.bin` or the Android APK uncompressed entry).
/// Pass `assets_pack_len < 0` to use the remaining file length after `assets_pack_offset`.
pub fn init_engine(
    user_db_path: String,
    content_db_path: String,
    assets_pack_path: String,
    assets_pack_offset: i64,
    assets_pack_len: i64,
    device_id: String,
    exam_date_iso: String,
) -> Result<String> {
    init_engine_inner(
        user_db_path,
        content_db_path,
        assets_pack_path,
        assets_pack_offset,
        assets_pack_len,
        device_id,
        exam_date_iso,
    )
}

/// Sets the user's GATE exam date (`YYYY-MM-DD`) and persists it in `user_prefs`.
pub fn set_exam_date(exam_date_iso: String) -> Result<String> {
    set_exam_date_inner(exam_date_iso)
}

/// Returns the saved exam date (`YYYY-MM-DD`), or None if not yet chosen.
pub fn get_exam_date() -> Result<Option<String>> {
    get_exam_date_inner()
}

pub fn get_daily_plan(budget_mins: u32) -> Result<DailyPlanDto> {
    with_rw(move |rt| {
        Ok(build_daily_plan(
            &mut rt.storage.conn,
            &rt.fsrs,
            budget_mins,
            now_ms(),
            rt.exam_ms,
        )?
        .into())
    })
}

pub fn get_question_detail(question_id: String) -> Result<QuestionDetailDto> {
    get_question_detail_inner(question_id)
}

/// Returns the formatted canonical answer string for read-only reference lookup
/// (`None` when `answer_json` is NULL). Kept separate from `QuestionDetailDto` so
/// active Sprint questions never receive answers prior to submission.
pub fn get_question_answer(question_id: String) -> Result<Option<String>> {
    get_question_answer_inner(question_id)
}

/// Reads an image blob via lock-free `pread` from `assets.bin` (or Android APK).
/// Offset lookup uses the dedicated read-only connection, and the file read runs
/// completely outside any mutex.
pub fn get_asset_bytes(asset_id: String) -> Result<Vec<u8>> {
    get_asset_bytes_inner(asset_id)
}

/// Grades a response, updates FSRS-7 state and appends an immutable attempt event.
/// `response_json` is a serialized `gate_scheduler::UserResponse`; `confidence_str`
/// is one of `SURE`, `FIFTY`, `GUESS`.
pub fn submit_attempt(
    session_id: Option<String>,
    item_id: String,
    response_json: String,
    confidence_str: String,
    elapsed_ms: u64,
) -> Result<AttemptVerdictDto> {
    let response: UserResponse =
        serde_json::from_str(&response_json).context("invalid response_json")?;
    let confidence = ConfidenceLevel::from_str(&confidence_str)?;
    with_rw(move |rt| {
        let ts_ms = now_ms();
        let req = AttemptRequest {
            session_id,
            item_id: &item_id,
            response: &response,
            confidence,
            elapsed_ms,
            now_ms: ts_ms,
            exam_ms: rt.exam_ms,
        };
        let (verdict, payload) = evaluate_and_schedule(&rt.storage.conn, &rt.fsrs, &req)?;
        rt.storage.record_event(ts_ms, &payload)?;
        if !verdict.is_skipped {
            let _ = ensure_topic_fsrs_states(&mut rt.storage.conn, &rt.fsrs)?;
            maybe_record_auto_checkpoint(rt, ts_ms)?;
        }
        Ok(verdict.into())
    })
}

pub fn tag_attempt_error(attempt_id: String, error_tag: String) -> Result<()> {
    let tag = ErrorCategory::from_str(&error_tag)?;
    with_rw(move |rt| {
        let exists: Option<i64> = rt
            .storage
            .conn
            .query_row(
                "SELECT 1 FROM attempts WHERE attempt_id = ?1 LIMIT 1",
                params![attempt_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            bail!("attempt not found: {attempt_id}");
        }
        rt.storage
            .record_event(now_ms(), &SyncEventPayload::ErrorTag { attempt_id, tag })?;
        Ok(())
    })
}

pub fn get_diagnostics(window_days: u32) -> Result<DiagnosticDashboardDto> {
    with_user_ro_fsrs_mut(move |conn, fsrs| {
        let tx = conn.transaction()?;
        let now = now_ms();
        let recalls = topic_retrievabilities_in_tx(&tx, fsrs, now)?;
        Ok(build_dashboard_with_recalls(&tx, now, window_days, &recalls)?.into())
    })
}

/// Human-readable syllabus topic titles from `content.topics` (source: syllabus.yaml).
pub fn get_topic_titles() -> Result<Vec<TopicTitleDto>> {
    get_topic_titles_inner()
}

pub fn get_topic_question_ids(topic_id: String, limit: u32) -> Result<Vec<String>> {
    get_topic_question_ids_inner(topic_id, limit)
}

pub fn search_offline(query: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    search_offline_inner(query, limit)
}

/// Recent tagged or wrong non-skipped attempts for the Mistakes & History screen.
/// When `due_only` is true, ignores `window_days`, ranks all non-skipped attempts
/// per item first, and returns unresolved mistakes whose FSRS state is due now.
pub fn get_mistakes(
    window_days: u32,
    error_tag: Option<String>,
    due_only: bool,
    topic_id: Option<String>,
    limit: u32,
) -> Result<Vec<MistakeRowDto>> {
    get_mistakes_inner(window_days, error_tag, due_only, topic_id, limit)
}

/// Finds up to `limit` gradeable non-deprecated questions in the same topic via
/// PK lookup on `questions` + FTS5 BM25 keyword overlap (zero `answer_json` exposure).
pub fn get_similar_questions(question_id: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    get_similar_questions_inner(question_id, limit)
}

/// Manually saves a diagnostic checkpoint snapshot (labeled by the user or default).
/// Only marks `is_baseline = true` once the user has at least 10 graded attempts.
pub fn save_checkpoint(label: String) -> Result<DiagnosticCheckpointDto> {
    save_checkpoint_inner(label)
}

/// Returns saved diagnostic checkpoints ordered newest first.
pub fn get_checkpoints() -> Result<Vec<DiagnosticCheckpointDto>> {
    get_checkpoints_inner()
}

/// Per-topic syllabus coverage, live FSRS-7 recall, due counts, prerequisites,
/// unlocks, weak prerequisite flags, and authored card counts across all 56 topics.
pub fn get_syllabus_progress() -> Result<Vec<TopicProgressDto>> {
    get_syllabus_progress_inner()
}

/// Topic PYQ sheet rows with year and gradeable filters (zero `answer_json`).
pub fn get_topic_questions(
    topic_id: String,
    year_min: Option<i64>,
    year_max: Option<i64>,
    gradeable_only: bool,
    limit: u32,
) -> Result<Vec<TopicQuestionRowDto>> {
    get_topic_questions_inner(topic_id, year_min, year_max, gradeable_only, limit)
}

/// Builds a domain-interleaved weekly checkpoint drill combining FSRS-due unresolved
/// mistakes and weak high-weight active topics (zero `answer_json` exposure).
pub fn get_checkpoint_drill_ids(limit: u32) -> Result<Vec<String>> {
    get_checkpoint_drill_ids_inner(limit)
}

/// Toggles or sets a local-first bookmark for a question via `sync_events`.
pub fn set_question_bookmark(item_id: String, bookmarked: bool) -> Result<()> {
    set_question_bookmark_inner(item_id, bookmarked)
}

/// Sets or clears a short revision note (<= 500 UTF-8 chars) via `sync_events`.
pub fn set_question_note(item_id: String, note_text: String) -> Result<()> {
    set_question_note_inner(item_id, note_text)
}

/// Fetches bookmark + personal note state for a single question.
pub fn get_question_annotation(item_id: String) -> Result<QuestionAnnotationDto> {
    get_question_annotation_inner(item_id)
}

/// Lists bookmarked or annotated questions ordered by most recently updated,
/// optionally scoped to `topic_id`.
pub fn get_saved_questions(
    topic_id: Option<String>,
    limit: u32,
) -> Result<Vec<SavedQuestionRowDto>> {
    get_saved_questions_inner(topic_id, limit)
}

/// Returns authored revision/pattern concept cards for a syllabus topic.
pub fn get_topic_cards(topic_id: String) -> Result<Vec<ConceptCardDto>> {
    get_topic_cards_inner(topic_id)
}

/// Starts a deterministic sprint session recorded in `sync_events` and projected into `mock_sessions`.
pub fn start_sprint_session(mode: String) -> Result<String> {
    start_sprint_session_inner(mode)
}

/// Finalizes a sprint session by aggregating its recorded attempts from SQLite.
pub fn finish_sprint_session(session_id: String) -> Result<()> {
    finish_sprint_session_inner(session_id)
}

/// Completed sprint sessions with per-session attempt aggregates.
pub fn get_sprint_history(limit: u32) -> Result<Vec<SprintHistoryRowDto>> {
    get_sprint_history_inner(limit)
}

/// All local user preferences from `user_prefs`.
pub fn get_user_prefs() -> Result<Vec<UserPrefDto>> {
    get_user_prefs_inner()
}

/// Persists a local user preference via the deterministic event log.
/// Validates `exam_date_iso` strictly and keeps cached `exam_ms` synchronized.
pub fn set_user_pref(key: String, val_json: String) -> Result<()> {
    set_user_pref_inner(key, val_json)
}

/// Local JSON snapshot of the immutable `sync_events` log plus readable projections
/// (FSRS state, attempts, sessions, annotations, checkpoints, preferences; format v4).
pub fn export_user_data() -> Result<String> {
    export_user_data_inner()
}

/// Validates and atomically imports a version-4 backup JSON snapshot into `sync_events`,
/// replaying deterministically in causal order (`merge` when `replace_existing` is false).
pub fn import_user_data(backup_json: String, replace_existing: bool) -> Result<ImportSummaryDto> {
    import_user_data_inner(backup_json, replace_existing)
}

/// Streams a version-4 backup JSON snapshot directly to `dest_path` atomically (zero
/// large-string bridge copy).
pub fn export_user_data_to_file(dest_path: String) -> Result<()> {
    export_user_data_to_file_inner(dest_path)
}

/// Reads, validates, and atomically imports a version-4 backup JSON file from `src_path`
/// without routing the full payload through Dart / `MethodChannel` strings.
pub fn import_user_data_from_file(
    src_path: String,
    replace_existing: bool,
) -> Result<ImportSummaryDto> {
    import_user_data_from_file_inner(src_path, replace_existing)
}

/// Clears local review history and mistake tags in a single atomic transaction
/// while preserving the offline corpus, exam date, and onboarding completion flag.
pub fn reset_progress() -> Result<()> {
    reset_progress_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_confidence_and_error_tag_validate_exact_strings() {
        assert_eq!(
            ConfidenceLevel::from_str("SURE").unwrap(),
            ConfidenceLevel::Sure
        );
        assert_eq!(
            ConfidenceLevel::from_str("FIFTY").unwrap(),
            ConfidenceLevel::Fifty
        );
        assert_eq!(
            ConfidenceLevel::from_str("GUESS").unwrap(),
            ConfidenceLevel::Guess
        );
        for bad in ["", "sure", "MAYBE", "SURE "] {
            assert!(
                ConfidenceLevel::from_str(bad).is_err(),
                "bad confidence {bad:?}"
            );
        }

        for (raw, expected) in [
            ("CONCEPT_GAP", ErrorCategory::ConceptGap),
            ("FORGOT_FORMULA", ErrorCategory::ForgotFormula),
            ("SILLY_CALC", ErrorCategory::SillyCalc),
            ("MISREAD", ErrorCategory::Misread),
            ("MSQ_PARTIAL", ErrorCategory::MsqPartial),
            ("TIME_PRESSURE", ErrorCategory::TimePressure),
        ] {
            assert_eq!(ErrorCategory::from_str(raw).unwrap(), expected);
        }
        for bad in ["", "concept_gap", "CONCEPT_GAP\"", "UNKNOWN"] {
            assert!(
                ErrorCategory::from_str(bad).is_err(),
                "bad error_tag {bad:?}"
            );
        }
    }
}
