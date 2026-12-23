//! Integration tests for the coarse `gate_ffi` API against local SQLite.

use gate_ffi::api::{
    get_asset_bytes, get_daily_plan, get_diagnostics, get_question_detail, get_topic_question_ids,
    init_engine, search_offline, submit_attempt, tag_attempt_error,
};
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, repo_root};
use rusqlite::params;

// gate_ffi stores one global EngineRuntime, so integration tests must serialize.
static RUNTIME_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn full_corpus_ffi_roundtrip() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        return;
    }
    let dir = TempDirGuard::new("ffi_full");
    assert_eq!(
        init_engine(
            dir.path().join("user.db").to_string_lossy().into_owned(),
            content.to_string_lossy().into_owned(),
            "dev_ffi".into(),
            "2027-02-07".into(),
        )
        .await
        .unwrap(),
        "ready"
    );

    let plan = get_daily_plan(60).await.unwrap();
    assert!(!plan.items.is_empty());
    assert_eq!(plan.target_retention, 0.90);

    let q = get_question_detail("CS-2026-S1-Q1".into()).await.unwrap();
    assert_eq!(q.id, "CS-2026-S1-Q1");
    assert!(q.gradeable);
    let prompt: serde_json::Value = serde_json::from_str(&q.prompt_ast).unwrap();
    let crop_id = prompt
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["t"] == "asset_image")
        .unwrap()["asset_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (mime, bytes) = get_asset_bytes(crop_id).await.unwrap();
    assert_eq!(mime, "image/webp");
    assert_eq!(&bytes[..4], b"RIFF");

    let verdict = submit_attempt(
        None,
        "CS-2026-S1-Q1".into(),
        r#"{"mode":"skipped"}"#.into(),
        "SURE".into(),
        0,
    )
    .await
    .unwrap();
    assert_eq!(verdict.fsrs_rating, 1);
    tag_attempt_error(verdict.attempt_id, "CONCEPT_GAP".into())
        .await
        .unwrap();

    let dash = get_diagnostics(14).await.unwrap();
    assert_eq!(dash.top_roi.len(), 10);
    assert!(
        !get_topic_question_ids("coa.cache_mem".into(), 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!search_offline("cache".into(), 5).await.unwrap().is_empty());
}

#[tokio::test]
async fn zstd_asset_decompression() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_zstd");
    let content_path = dir.path().join("content.db");
    let conn = StorageEngine::create_content_db(&content_path).unwrap();
    let original = b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload";
    let compressed = zstd::encode_all(&original[..], 3).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem','coa','Cache',3.0,60,0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO assets (asset_id, mime_type, encoding, data) VALUES ('a1','image/webp','zstd',?1)",
        params![compressed],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            prompt_ast, answer_json, solution_ast, search_text
         ) VALUES ('q1','coa.cache_mem','MCQ',1,0.0,90,3,0,'S',2025,0,'DERIVED',
                   '[{\"t\":\"asset_image\",\"asset_id\":\"a1\",\"alt\":\"\"}]',NULL,'[]','cache')",
        [],
    )
    .unwrap();
    drop(conn);

    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "dev_zstd".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();
    let (mime, bytes) = get_asset_bytes("a1".into()).await.unwrap();
    assert_eq!(mime, "image/webp");
    assert_eq!(bytes, original);
}
