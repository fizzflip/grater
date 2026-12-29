//! Real-clock `gate_ffi` lifecycle smoke test covering user-facing flows.

use crate::corpus::build_synthetic_source_db;
use gate_ffi::api::{
    export_user_data, finish_sprint_session, get_asset_bytes, get_daily_plan, get_diagnostics,
    get_mistakes, get_question_answer, get_question_detail, get_sprint_history, get_topic_titles,
    init_engine, reset_progress, search_offline, set_exam_date, set_user_pref,
    start_sprint_session, submit_attempt, tag_attempt_error,
};
use gate_test_support::{TempDirGuard, compiled_assets_bin, compiled_content_db, repo_root};
use rusqlite::{Connection, params};

// ---------- Real-clock gate_ffi lifecycle smoke ----------

static RUNTIME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn sim_ffi_promised_user_journey() {
    let _guard = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let dir = TempDirGuard::new("ffi_journey");
    let (content, assets) = if let (Some(real_content), Some(real_assets)) =
        (compiled_content_db(&root), compiled_assets_bin(&root))
    {
        (real_content, real_assets)
    } else {
        let fx = dir.path().join("content.db");
        build_synthetic_source_db(&fx);
        let webp = b"RIFF\x14\x00\x00\x00WEBPVP8 \x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
        let bin = dir.path().join("assets.bin");
        std::fs::write(&bin, webp).unwrap();
        let c = Connection::open(&fx).unwrap();
        c.execute(
            "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
             VALUES ('fx_img', 'image/webp', 'raw', 0, ?1)",
            params![webp.len() as i64],
        )
        .unwrap();
        c.execute(
            "UPDATE questions SET prompt_ast = '[{\"t\":\"asset_image\",\"asset_id\":\"fx_img\",\"alt\":\"fx\"}]' WHERE id = 'SYN-00-00'",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
             VALUES ('QUESTION', 'SYN-00-00', 'ga.quant', 'Quant', 'αβγ probability cache test')",
            [],
        )
        .unwrap();
        (fx, bin)
    };
    let user = dir.path().join("user.db");

    assert_eq!(
        init_engine(
            user.to_string_lossy().into_owned(),
            content.to_string_lossy().into_owned(),
            assets.to_string_lossy().into_owned(),
            0,
            -1,
            "journey_dev".into(),
            "".into(),
        )
        .unwrap(),
        "ready"
    );
    let titles = get_topic_titles().unwrap();
    assert!(!titles.is_empty());

    assert_eq!(set_exam_date("2027-02-07".into()).unwrap(), "2027-02-07");
    set_user_pref("focus_subjects".into(), r#"["os","coa"]"#.into()).unwrap();
    let sess_id = start_sprint_session("DAILY_SPRINT".into()).unwrap();
    let plan = get_daily_plan(30).unwrap();
    assert!(!plan.items.is_empty());

    let first_id = plan.items[0].item_id.clone();
    let detail = get_question_detail(first_id.clone()).unwrap();
    assert!(detail.gradeable);
    assert!(!detail.prompt_ast.contains("alternatives"));
    assert!(get_question_answer(first_id.clone()).unwrap().is_some());

    if let Some(aid) = serde_json::from_str::<serde_json::Value>(&detail.prompt_ast)
        .ok()
        .and_then(|v| {
            v.as_array()?.iter().find(|b| b["t"] == "asset_image")?["asset_id"]
                .as_str()
                .map(str::to_string)
        })
    {
        let bytes = get_asset_bytes(aid).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
    }

    let wrong = match detail.q_type.as_str() {
        "MCQ" => r#"{"mode":"mcq","idx":9}"#,
        "MSQ" => r#"{"mode":"msq","mask":0}"#,
        _ => r#"{"mode":"nat","value":9999999.0}"#,
    };
    let verdict = submit_attempt(
        Some(sess_id.clone()),
        first_id,
        wrong.into(),
        "SURE".into(),
        45_000,
    )
    .unwrap();
    assert!(!verdict.is_correct && verdict.false_mastery);
    tag_attempt_error(verdict.attempt_id, "CONCEPT_GAP".into()).unwrap();
    finish_sprint_session(sess_id).unwrap();

    let dash = get_diagnostics(14).unwrap();
    let mistakes = get_mistakes(14, None, false, None, 50).unwrap();
    let tagged = get_mistakes(14, Some("CONCEPT_GAP".into()), false, None, 50).unwrap();
    let history = get_sprint_history(20).unwrap();
    assert_eq!(dash.mistakes_count as usize, mistakes.len());
    assert_eq!(tagged.len(), 1);
    assert_eq!(dash.sprints_count as usize, history.len());
    assert_eq!(history.len(), 1);

    let hits = search_offline("probability".into(), 10).unwrap();
    assert!(!hits.is_empty());

    let exported = export_user_data().unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&exported).expect("valid export json");
    assert!(parsed.get("attempts").is_some());

    // Restart preserves state.
    assert_eq!(
        init_engine(
            user.to_string_lossy().into_owned(),
            content.to_string_lossy().into_owned(),
            assets.to_string_lossy().into_owned(),
            0,
            -1,
            "journey_dev".into(),
            "".into(),
        )
        .unwrap(),
        "ready"
    );
    assert_eq!(get_diagnostics(14).unwrap(), dash);
    assert_eq!(get_sprint_history(20).unwrap().len(), 1);

    // Reset returns clean slate.
    reset_progress().unwrap();
    assert_eq!(get_diagnostics(14).unwrap().mistakes_count, 0);
    assert_eq!(get_sprint_history(20).unwrap().len(), 0);
}
