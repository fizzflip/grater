//! Verifies every post-init `gate_ffi::api` command fails cleanly before `init_engine`.
//!
//! Lives in its own integration test binary so the global `OnceLock<Mutex<...>>`
//! runtime is guaranteed to be `None` regardless of test scheduling order.

use gate_ffi::api::{
    export_user_data, finish_sprint_session, get_asset_bytes, get_daily_plan, get_diagnostics,
    get_exam_date, get_mistakes, get_question_detail, get_sprint_history, get_topic_question_ids,
    get_topic_titles, get_user_prefs, reset_progress, search_offline, set_exam_date, set_user_pref,
    start_sprint_session, submit_attempt, tag_attempt_error,
};

#[tokio::test]
async fn all_commands_reject_before_init_engine() {
    let errors = [
        get_daily_plan(60).await.unwrap_err().to_string(),
        get_question_detail("CS-2026-S1-Q1".into())
            .await
            .unwrap_err()
            .to_string(),
        get_asset_bytes("deadbeef".into())
            .await
            .unwrap_err()
            .to_string(),
        submit_attempt(
            None,
            "CS-2026-S1-Q1".into(),
            r#"{"mode":"skipped"}"#.into(),
            "SURE".into(),
            0,
        )
        .await
        .unwrap_err()
        .to_string(),
        tag_attempt_error("a1".into(), "CONCEPT_GAP".into())
            .await
            .unwrap_err()
            .to_string(),
        get_diagnostics(14).await.unwrap_err().to_string(),
        get_topic_question_ids("coa.cache_mem".into(), 5)
            .await
            .unwrap_err()
            .to_string(),
        search_offline("cache".into(), 5)
            .await
            .unwrap_err()
            .to_string(),
        set_exam_date("2027-02-21".into())
            .await
            .unwrap_err()
            .to_string(),
        get_exam_date().await.unwrap_err().to_string(),
        get_topic_titles().await.unwrap_err().to_string(),
        get_mistakes(14, None, 20).await.unwrap_err().to_string(),
        get_sprint_history(20).await.unwrap_err().to_string(),
        get_user_prefs().await.unwrap_err().to_string(),
        set_user_pref("k".into(), "1".into())
            .await
            .unwrap_err()
            .to_string(),
        export_user_data().await.unwrap_err().to_string(),
        reset_progress().await.unwrap_err().to_string(),
        start_sprint_session("DAILY_SPRINT".into())
            .await
            .unwrap_err()
            .to_string(),
        finish_sprint_session("s1".into())
            .await
            .unwrap_err()
            .to_string(),
    ];
    assert_eq!(errors.len(), 19);
    for (idx, msg) in errors.iter().enumerate() {
        assert!(
            msg.contains("engine not initialized"),
            "command {idx} returned unexpected error: {msg}"
        );
    }
}
