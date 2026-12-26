//! Integration tests for the coarse `gate_ffi` API against local SQLite.

use gate_ffi::api::{
    export_user_data, finish_sprint_session, get_asset_bytes, get_daily_plan, get_diagnostics,
    get_exam_date, get_mistakes, get_question_answer, get_question_detail, get_sprint_history,
    get_topic_question_ids, get_topic_titles, get_user_prefs, init_engine, reset_progress,
    search_offline, set_exam_date, set_user_pref, start_sprint_session, submit_attempt,
    tag_attempt_error,
};
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, repo_root};
use rusqlite::{Connection, params};
use std::path::Path;

// gate_ffi stores one global EngineRuntime, so integration tests must serialize.
static RUNTIME_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn seed_edge_content_db(path: &Path) {
    let conn = StorageEngine::create_content_db(path, "ffi-fx", "test", 1_766_000_000_000).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem','coa','Cache',3.0,60,0),
                ('cn.legacy_proto','cn','Legacy',0.0,15,1)",
        [],
    )
    .unwrap();
    let original = b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload";
    let compressed = zstd::encode_all(&original[..], 3).unwrap();
    conn.execute(
        "INSERT INTO assets (asset_id, mime_type, encoding, data) VALUES
            ('a_zstd','image/webp','zstd',?1),
            ('a_corrupt','image/webp','zstd',X'DEADBEEF')",
        params![compressed],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            prompt_ast, answer_json, solution_ast, search_text
         ) VALUES
            ('q_mcq','coa.cache_mem','MCQ',2,-0.6666666666666666,165,3,1,'S1',2025,0,'OFFICIAL',
             '[{\"t\":\"asset_image\",\"asset_id\":\"a_zstd\",\"alt\":\"\"}]',
             '{\"mode\":\"mcq\",\"alternatives\":[1]}','[]','cache memory'),
            ('q_legacy_null','coa.cache_mem','descriptive',NULL,0.0,90,3,0,'S2',1991,0,'DERIVED',
             '[]',NULL,'[]','legacy null marks → αβγ'),
            ('q_depr','cn.legacy_proto','MCQ',1,-0.3333333333333333,90,3,0,'S3',2010,1,'EXCLUDED',
             '[]','{\"mode\":\"mcq\",\"alternatives\":[0]}','[]','deprecated')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body) VALUES
            ('QUESTION','q_mcq','coa.cache_mem','Cache','cache memory hierarchy'),
            ('QUESTION','q_legacy_null','coa.cache_mem','Legacy','αβγ→ cache δεζ ≥ 100')",
        [],
    )
    .unwrap();
}

#[tokio::test]
async fn full_corpus_ffi_roundtrip() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        println!("[full_corpus_ffi_roundtrip] skipped (out/content.db absent)");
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
    assert!(matches!(q.marks, Some(1 | 2)));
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
    assert!(!verdict.false_mastery);
    assert!(!verdict.correct_answer_display.is_empty());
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
    seed_edge_content_db(&content_path);

    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "dev_zstd".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();
    let (mime, bytes) = get_asset_bytes("a_zstd".into()).await.unwrap();
    assert_eq!(mime, "image/webp");
    assert_eq!(bytes, b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload");
}

#[tokio::test]
async fn init_engine_validation_and_reinit() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_init_val");
    let content_path = dir.path().join("content.db");
    seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");

    for bad_date in ["2027-2-7", " 2027-02-07 ", "2027-13-01", "not-a-date"] {
        assert!(
            init_engine(
                user_path.to_string_lossy().into_owned(),
                content_path.to_string_lossy().into_owned(),
                "dev_val".into(),
                bad_date.into(),
            )
            .await
            .is_err(),
            "expected date rejection for {bad_date:?}"
        );
    }

    assert!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            dir.path().join("missing.db").to_string_lossy().into_owned(),
            "dev_val".into(),
            "2027-02-07".into(),
        )
        .await
        .is_err()
    );

    let empty_meta = dir.path().join("empty_meta.db");
    let conn = StorageEngine::create_uninitialized_content_db(&empty_meta).unwrap();
    drop(conn);
    assert!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            empty_meta.to_string_lossy().into_owned(),
            "dev_val".into(),
            "2027-02-07".into(),
        )
        .await
        .is_err()
    );

    let bad_schema = dir.path().join("bad_schema.db");
    let conn = StorageEngine::create_uninitialized_content_db(&bad_schema).unwrap();
    conn.execute(
        "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
         VALUES ('bad', 99, 'x', 0)",
        [],
    )
    .unwrap();
    drop(conn);
    assert!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            bad_schema.to_string_lossy().into_owned(),
            "dev_val".into(),
            "2027-02-07".into(),
        )
        .await
        .is_err()
    );

    // Re-init switches exam date cleanly (far out -> 0.88 retention ratchet).
    init_engine(
        user_path.to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "dev_val".into(),
        "2030-02-07".into(),
    )
    .await
    .unwrap();
    let plan = get_daily_plan(60).await.unwrap();
    assert_eq!(plan.target_retention, 0.88);
}

#[tokio::test]
async fn error_paths_and_guardrails() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_errors");
    let content_path = dir.path().join("content.db");
    seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");
    init_engine(
        user_path.to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "dev_err".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();

    // Legacy NULL marks decodes cleanly as None; answer lookup matches anti-leak semantics.
    let legacy = get_question_detail("q_legacy_null".into()).await.unwrap();
    assert_eq!(legacy.marks, None);
    assert!(!legacy.gradeable);
    assert_eq!(
        get_question_answer("q_mcq".into()).await.unwrap(),
        Some("Option B".into())
    );
    assert_eq!(
        get_question_answer("q_legacy_null".into()).await.unwrap(),
        None
    );
    assert!(get_question_answer("NO-SUCH".into()).await.is_err());

    assert!(get_question_detail("NO-SUCH".into()).await.is_err());
    assert!(get_asset_bytes("NO-SUCH".into()).await.is_err());
    assert!(get_asset_bytes("a_corrupt".into()).await.is_err());

    // Invalid response / confidence / non-gradeable / deprecated / variant mismatch.
    assert!(
        submit_attempt(None, "q_mcq".into(), "not-json".into(), "SURE".into(), 1000)
            .await
            .is_err()
    );
    assert!(
        submit_attempt(
            None,
            "q_mcq".into(),
            r#"{"mode":"mcq","idx":1}"#.into(),
            "CERTAIN".into(),
            1000,
        )
        .await
        .is_err()
    );
    assert!(
        submit_attempt(
            None,
            "q_legacy_null".into(),
            r#"{"mode":"skipped"}"#.into(),
            "SURE".into(),
            1000,
        )
        .await
        .is_err()
    );
    assert!(
        submit_attempt(
            None,
            "q_depr".into(),
            r#"{"mode":"mcq","idx":0}"#.into(),
            "SURE".into(),
            1000,
        )
        .await
        .is_err()
    );
    assert!(
        submit_attempt(
            None,
            "q_mcq".into(),
            r#"{"mode":"nat","value":1.0}"#.into(),
            "SURE".into(),
            1000,
        )
        .await
        .is_err()
    );

    // Verify post-submit verdict exposes canonical answer display (never leaked on QuestionDetailDto).
    let graded = submit_attempt(
        None,
        "q_mcq".into(),
        r#"{"mode":"mcq","idx":0}"#.into(),
        "SURE".into(),
        5000,
    )
    .await
    .unwrap();
    assert!(!graded.is_correct);
    assert!(graded.false_mastery);
    assert_eq!(graded.correct_answer_display, "Option B");

    // Invalid tag and nonexistent attempt_id must both fail without writing dangling events.
    assert!(
        tag_attempt_error("no-such-id".into(), "BOGUS".into())
            .await
            .is_err()
    );
    let err = tag_attempt_error("no-such-id".into(), "CONCEPT_GAP".into())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("attempt not found"));
    let uconn = Connection::open(&user_path).unwrap();
    let dangling: i64 = uconn
        .query_row(
            "SELECT COUNT(*) FROM sync_events WHERE event_type = 'ERROR_TAG'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dangling, 0);

    // Search edge cases (empty, quotes, FTS5 keywords, punctuation, limit=0, UTF-8).
    assert!(search_offline("".into(), 10).await.unwrap().is_empty());
    assert!(
        search_offline("  \"\"  ".into(), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(search_offline("cache".into(), 0).await.unwrap().is_empty());
    let hits = search_offline("cache".into(), 10).await.unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|h| h.snippet.contains("αβγ")));
    let _ = search_offline("OR C++ a:b NOT NEAR".into(), 10)
        .await
        .unwrap();

    // Defensive unsupported-encoding error path (bypassing content CHECK constraint).
    let bad_enc_db = dir.path().join("bad_enc.db");
    let bc = Connection::open(&bad_enc_db).unwrap();
    bc.execute_batch(
        "CREATE TABLE pack_meta (pack_id TEXT PRIMARY KEY, schema_ver INTEGER NOT NULL, content_ver TEXT NOT NULL, built_at_ms INTEGER NOT NULL);
         INSERT INTO pack_meta VALUES ('bad_enc', 1, 'test', 0);
         CREATE TABLE assets (asset_id TEXT PRIMARY KEY, mime_type TEXT NOT NULL, encoding TEXT NOT NULL, data BLOB NOT NULL);
         INSERT INTO assets VALUES ('a_bad_enc', 'image/webp', 'brotli', X'01020304');",
    )
    .unwrap();
    drop(bc);
    init_engine(
        user_path.to_string_lossy().into_owned(),
        bad_enc_db.to_string_lossy().into_owned(),
        "dev_err".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();
    let enc_err = get_asset_bytes("a_bad_enc".into())
        .await
        .unwrap_err()
        .to_string();
    assert!(enc_err.contains("unsupported asset encoding: brotli"));
}

#[tokio::test]
async fn full_corpus_all_3406_questions_and_utf8_search_sweep() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        println!(
            "[full_corpus_all_3406_questions_and_utf8_search_sweep] skipped (out/content.db absent)"
        );
        return;
    }
    let dir = TempDirGuard::new("ffi_sweep");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        "dev_sweep".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();

    let ro = Connection::open(&content).unwrap();
    let ids: Vec<String> = ro
        .prepare("SELECT id FROM questions ORDER BY id ASC")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(ids.len(), 3406);

    let mut null_marks = 0usize;
    for qid in &ids {
        let d = get_question_detail(qid.clone()).await.unwrap();
        if d.marks.is_none() {
            null_marks += 1;
            assert!(!d.gradeable, "{qid}: gradeable row had NULL marks");
        } else if d.gradeable {
            assert!(matches!(d.marks, Some(1 | 2)));
        }
        assert!(serde_json::from_str::<serde_json::Value>(&d.prompt_ast).is_ok());
        assert!(serde_json::from_str::<serde_json::Value>(&d.solution_ast).is_ok());
    }
    assert_eq!(null_marks, 450);

    // Includes all 14 terms previously proven to trigger UTF-8 byte-slice panics.
    let queries = [
        "the",
        "sum",
        "equal",
        "value",
        "bit",
        "graph",
        "time",
        "function",
        "complexity",
        "tree",
        "memory",
        "prime",
        "algorithm",
        "byte",
        "cache",
        "deadlock",
        "OR",
        "C++",
        "a:b",
        "",
    ];
    let mut total_hits = 0usize;
    for q in queries {
        let hits = search_offline(q.into(), 50).await.unwrap();
        total_hits += hits.len();
    }
    assert!(total_hits > 100);
    println!(
        "[full_corpus_all_3406_questions_and_utf8_search_sweep] questions={} null_marks={} queries={} total_hits={}",
        ids.len(),
        null_marks,
        queries.len(),
        total_hits
    );
}

#[tokio::test]
async fn dynamic_exam_date_persists_across_reinit() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        return;
    }
    let dir = TempDirGuard::new("ffi_exam_date");
    let user = dir.path().join("user.db").to_string_lossy().into_owned();
    let content_s = content.to_string_lossy().into_owned();
    init_engine(
        user.clone(),
        content_s.clone(),
        "dev_date".into(),
        "".into(),
    )
    .await
    .unwrap();
    assert_eq!(get_exam_date().await.unwrap(), None);
    assert_eq!(get_daily_plan(30).await.unwrap().target_retention, 0.88);

    let days_since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .div_euclid(86_400) as i64
        + 45;
    // Howard Hinnant's civil_from_days.
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let target_iso = format!("{y:04}-{m:02}-{d:02}");
    assert_eq!(set_exam_date(target_iso.clone()).await.unwrap(), target_iso);
    assert_eq!(
        get_exam_date().await.unwrap().as_deref(),
        Some(target_iso.as_str())
    );

    // Re-initialize with empty ISO -> reads persisted pref back from user_state.db.
    init_engine(user, content_s, "dev_date".into(), "".into())
        .await
        .unwrap();
    assert_eq!(
        get_exam_date().await.unwrap().as_deref(),
        Some(target_iso.as_str())
    );
    // Relative +45 days always falls inside 22..=60 -> ratchet 0.90 (up from 0.88 when unset).
    assert_eq!(get_daily_plan(30).await.unwrap().target_retention, 0.90);
}

#[tokio::test]
async fn topic_titles_are_human_readable() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        return;
    }
    let dir = TempDirGuard::new("ffi_topic_titles");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        "dev_titles".into(),
        "".into(),
    )
    .await
    .unwrap();

    let titles = get_topic_titles().await.unwrap();
    assert!(titles.len() >= 54);
    let verbal = titles.iter().find(|t| t.id == "ga.verbal").unwrap();
    assert_eq!(verbal.title, "Verbal Aptitude");
}

#[tokio::test]
async fn search_offline_orders_by_bm25_rank() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_bm25");
    let content_path = dir.path().join("content.db");
    let conn = StorageEngine::create_content_db(&content_path, "ffi-bm25", "test", 0).unwrap();
    conn.execute(
        "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body) VALUES
            ('QUESTION', 'A_WEAK', 'os.mem', 'General overview', 'paging appears once among many unrelated filler words alpha beta gamma delta epsilon zeta'),
            ('QUESTION', 'Z_STRONG', 'os.mem', 'Paging paging', 'paging paging demand paging page fault')",
        [],
    )
    .unwrap();
    drop(conn);

    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "dev_bm25".into(),
        "".into(),
    )
    .await
    .unwrap();
    let hits = search_offline("paging".into(), 10).await.unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].entity_id, "Z_STRONG");
    assert_eq!(hits[1].entity_id, "A_WEAK");
}

#[tokio::test]
async fn design_support_commands_round_trip() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("out/content.db");
    if !content.is_file() {
        return;
    }
    let dir = TempDirGuard::new("ffi_design_support");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        "dev_design".into(),
        "".into(),
    )
    .await
    .unwrap();

    set_user_pref("focus_subjects".into(), r#"["coa","os"]"#.into())
        .await
        .unwrap();
    assert!(
        get_user_prefs()
            .await
            .unwrap()
            .iter()
            .any(|p| p.key == "focus_subjects")
    );
    assert!(
        set_user_pref("bad".into(), "not-json".into())
            .await
            .is_err()
    );

    set_user_pref("onboarding_done".into(), "true".into())
        .await
        .unwrap();
    let ids = get_topic_question_ids("coa.cache_mem".into(), 3)
        .await
        .unwrap();
    let sid = start_sprint_session("DAILY_SPRINT".into()).await.unwrap();
    assert!(start_sprint_session("BOGUS".into()).await.is_err());
    let verdict = submit_attempt(
        Some(sid.clone()),
        ids[0].clone(),
        r#"{"mode":"skipped"}"#.into(),
        "SURE".into(),
        1000,
    )
    .await
    .unwrap();
    finish_sprint_session(sid.clone()).await.unwrap();
    assert!(finish_sprint_session("missing".into()).await.is_err());
    let history = get_sprint_history(10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].session_id, sid);
    assert_eq!(history[0].mode, "DAILY_SPRINT");
    assert_eq!(history[0].total_questions, 1);
    assert_eq!(history[0].skipped, 1);

    tag_attempt_error(verdict.attempt_id.clone(), "CONCEPT_GAP".into())
        .await
        .unwrap();
    assert!(!get_mistakes(30, None, 20).await.unwrap().is_empty());
    assert_eq!(
        get_mistakes(30, Some("CONCEPT_GAP".into()), 20)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(get_mistakes(30, Some("BAD_TAG".into()), 20).await.is_err());

    let export = export_user_data().await.unwrap();
    assert!(export.contains("focus_subjects"));
    assert!(export.contains(&ids[0]));
    assert!(export.contains(&sid));

    reset_progress().await.unwrap();
    assert!(get_mistakes(30, None, 20).await.unwrap().is_empty());
    assert!(get_sprint_history(10).await.unwrap().is_empty());
    let prefs_after = get_user_prefs().await.unwrap();
    assert!(prefs_after.iter().all(|p| p.key != "focus_subjects"));
    assert!(
        prefs_after
            .iter()
            .any(|p| p.key == "onboarding_done" && p.val_json == "true")
    );
}

#[tokio::test]
async fn orphaned_sessions_finalize_on_reinit() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_orphan_sessions");
    let content_path = dir.path().join("content.db");
    seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");
    let user_s = user_path.to_string_lossy().into_owned();
    let content_s = content_path.to_string_lossy().into_owned();

    init_engine(
        user_s.clone(),
        content_s.clone(),
        "dev_orph".into(),
        "".into(),
    )
    .await
    .unwrap();

    // Start two sessions without calling finish_sprint_session: one with an attempt, one empty.
    let sid_with_attempt = start_sprint_session("DAILY_SPRINT".into()).await.unwrap();
    let _sid_empty = start_sprint_session("TOPIC_DRILL".into()).await.unwrap();
    submit_attempt(
        Some(sid_with_attempt.clone()),
        "q_mcq".into(),
        r#"{"mode":"mcq","idx":0}"#.into(),
        "SURE".into(),
        4_000,
    )
    .await
    .unwrap();
    assert!(get_sprint_history(10).await.unwrap().is_empty());

    // Simulated process restart: init_engine recovers the session with attempts and hides the empty one.
    init_engine(user_s, content_s, "dev_orph".into(), "".into())
        .await
        .unwrap();
    let history = get_sprint_history(10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].session_id, sid_with_attempt);
    assert_eq!(history[0].total_questions, 1);
    assert!(history[0].finished_at_ms.is_some());
    assert!((history[0].total_score - (-2.0 / 3.0)).abs() < 1e-4);
    assert!((history[0].neg_bleed - (2.0 / 3.0)).abs() < 1e-4);
}
