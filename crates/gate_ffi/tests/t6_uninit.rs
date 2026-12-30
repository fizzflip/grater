//! Verifies every post-init `gate_ffi::api` command fails cleanly before `init_engine`.
//!
//! Lives in its own integration test binary so the global `OnceLock<Mutex<...>>`
//! runtime is guaranteed to be `None` regardless of test scheduling order.

use gate_ffi::api::{
    export_user_data, export_user_data_to_file, finish_sprint_session, get_asset_bytes,
    get_checkpoint_drill_ids, get_checkpoints, get_daily_plan, get_diagnostics, get_exam_date,
    get_mistakes, get_question_annotation, get_question_answer, get_question_detail,
    get_saved_questions, get_similar_questions, get_sprint_history, get_syllabus_progress,
    get_topic_cards, get_topic_question_ids, get_topic_questions, get_topic_titles, get_user_prefs,
    import_user_data, import_user_data_from_file, reset_progress, save_checkpoint, search_offline,
    set_exam_date, set_question_bookmark, set_question_note, set_user_pref, start_sprint_session,
    submit_attempt, tag_attempt_error,
};

#[test]
fn all_commands_reject_before_init_engine() {
    let errors = [
        get_daily_plan(60).unwrap_err().to_string(),
        get_question_detail("CS-2026-S1-Q1".into())
            .unwrap_err()
            .to_string(),
        get_question_answer("CS-2026-S1-Q1".into())
            .unwrap_err()
            .to_string(),
        get_asset_bytes("deadbeef".into()).unwrap_err().to_string(),
        submit_attempt(
            None,
            "CS-2026-S1-Q1".into(),
            r#"{"mode":"skipped"}"#.into(),
            "SURE".into(),
            0,
        )
        .unwrap_err()
        .to_string(),
        tag_attempt_error("a1".into(), "CONCEPT_GAP".into())
            .unwrap_err()
            .to_string(),
        get_diagnostics(14).unwrap_err().to_string(),
        get_topic_question_ids("coa.cache_mem".into(), 5)
            .unwrap_err()
            .to_string(),
        search_offline("cache".into(), 5).unwrap_err().to_string(),
        set_exam_date("2027-02-21".into()).unwrap_err().to_string(),
        get_exam_date().unwrap_err().to_string(),
        get_topic_titles().unwrap_err().to_string(),
        get_mistakes(14, None, false, None, 20)
            .unwrap_err()
            .to_string(),
        get_sprint_history(20).unwrap_err().to_string(),
        get_user_prefs().unwrap_err().to_string(),
        set_user_pref("k".into(), "1".into())
            .unwrap_err()
            .to_string(),
        export_user_data().unwrap_err().to_string(),
        reset_progress().unwrap_err().to_string(),
        start_sprint_session("DAILY_SPRINT".into())
            .unwrap_err()
            .to_string(),
        finish_sprint_session("s1".into()).unwrap_err().to_string(),
        get_similar_questions("CS-2026-S1-Q38".into(), 3)
            .unwrap_err()
            .to_string(),
        save_checkpoint("Baseline".into()).unwrap_err().to_string(),
        get_checkpoints().unwrap_err().to_string(),
        get_syllabus_progress().unwrap_err().to_string(),
        get_topic_questions("coa.cache_mem".into(), None, None, true, 50)
            .unwrap_err()
            .to_string(),
        get_checkpoint_drill_ids(10).unwrap_err().to_string(),
        set_question_bookmark("CS-2026-S1-Q1".into(), true)
            .unwrap_err()
            .to_string(),
        set_question_note("CS-2026-S1-Q1".into(), "note".into())
            .unwrap_err()
            .to_string(),
        get_question_annotation("CS-2026-S1-Q1".into())
            .unwrap_err()
            .to_string(),
        get_saved_questions(None, 20).unwrap_err().to_string(),
        get_topic_cards("coa.cache_mem".into())
            .unwrap_err()
            .to_string(),
        import_user_data(r#"{"version":4,"sync_events":[]}"#.into(), false)
            .unwrap_err()
            .to_string(),
        export_user_data_to_file("/tmp/grater-uninit-should-not-exist.json".into())
            .unwrap_err()
            .to_string(),
        import_user_data_from_file("/tmp/grater-uninit-missing.json".into(), false)
            .unwrap_err()
            .to_string(),
    ];
    assert_eq!(errors.len(), 34);
    for (idx, msg) in errors.iter().enumerate() {
        assert!(
            msg.contains("engine not initialized"),
            "command {idx} returned unexpected error: {msg}"
        );
    }
}
