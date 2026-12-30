//! Integration tests for the coarse `gate_ffi` API against local SQLite.

use gate_ffi::api::{
    export_user_data, export_user_data_to_file, finish_sprint_session, get_asset_bytes,
    get_checkpoint_drill_ids, get_checkpoints, get_daily_plan, get_diagnostics, get_exam_date,
    get_mistakes, get_question_annotation, get_question_answer, get_question_detail,
    get_saved_questions, get_similar_questions, get_sprint_history, get_syllabus_progress,
    get_topic_cards, get_topic_question_ids, get_topic_questions, get_topic_titles, get_user_prefs,
    import_user_data, import_user_data_from_file, init_engine, reset_progress, save_checkpoint,
    search_offline, set_exam_date, set_question_bookmark, set_question_note, set_user_pref,
    start_sprint_session, submit_attempt, tag_attempt_error,
};
use gate_storage::StorageEngine;
use gate_test_support::{
    TempDirGuard, compiled_assets_bin, compiled_content_db, iso_from_days, repo_root,
};
use rusqlite::{Connection, params};
use std::path::Path;

// gate_ffi stores one global runtime, so integration tests must serialize.
static RUNTIME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_runtime() -> std::sync::MutexGuard<'static, ()> {
    RUNTIME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn seed_edge_content_db(path: &Path) -> String {
    let conn = StorageEngine::create_content_db(path, "ffi-fx", "test", 1_766_000_000_000).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem','coa','Cache',3.0,60,0),
                ('cn.legacy_proto','cn','Legacy',0.0,15,1)",
        [],
    )
    .unwrap();
    let raw_webp = b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload";
    let bad_bytes = b"\xDE\xAD\xBE\xEF";
    let mut bin = Vec::with_capacity(raw_webp.len() + bad_bytes.len());
    bin.extend_from_slice(raw_webp);
    let bad_off = bin.len() as i64;
    bin.extend_from_slice(bad_bytes);
    let assets_bin = path.with_file_name("assets.bin");
    std::fs::write(&assets_bin, &bin).unwrap();
    conn.execute(
        "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len) VALUES
            ('a_raw','image/webp','raw',0,?1),
            ('a_bad','image/webp','zstd',?2,?3)",
        params![raw_webp.len() as i64, bad_off, bad_bytes.len() as i64],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            prompt_ast, answer_json, solution_ast
         ) VALUES
            ('q_mcq','coa.cache_mem','MCQ',2,-0.6666666666666666,165,3,1,'S1',2025,0,'OFFICIAL',
             '[{\"t\":\"asset_image\",\"asset_id\":\"a_raw\",\"alt\":\"\"}]',
             '{\"mode\":\"mcq\",\"alternatives\":[1]}','[]'),
            ('q_legacy_null','coa.cache_mem','descriptive',NULL,0.0,90,3,0,'S2',1991,0,'DERIVED',
             '[]',NULL,'[]'),
            ('q_depr','cn.legacy_proto','MCQ',1,-0.3333333333333333,90,3,0,'S3',2010,1,'EXCLUDED',
             '[]','{\"mode\":\"mcq\",\"alternatives\":[0]}','[]')",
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
    assets_bin.to_string_lossy().into_owned()
}

#[test]
fn full_corpus_ffi_roundtrip() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        println!("[full_corpus_ffi_roundtrip] skipped (compiled pack absent)");
        return;
    };
    let dir = TempDirGuard::new("ffi_full");
    assert_eq!(
        init_engine(
            dir.path().join("user.db").to_string_lossy().into_owned(),
            content.to_string_lossy().into_owned(),
            assets.to_string_lossy().into_owned(),
            0,
            -1,
            "dev_ffi".into(),
            "2027-02-07".into(),
        )
        .unwrap(),
        "ready"
    );

    let plan = get_daily_plan(60).unwrap();
    assert!(!plan.items.is_empty());
    assert_eq!(plan.target_retention, 0.90);

    let q = get_question_detail("CS-2026-S1-Q1".into()).unwrap();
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
    let bytes = get_asset_bytes(crop_id).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");

    let verdict = submit_attempt(
        None,
        "CS-2026-S1-Q1".into(),
        match q.q_type.as_str() {
            "MCQ" => r#"{"mode":"mcq","idx":9}"#,
            "MSQ" => r#"{"mode":"msq","mask":0}"#,
            _ => r#"{"mode":"nat","value":9999999.0}"#,
        }
        .into(),
        "SURE".into(),
        0,
    )
    .unwrap();
    assert_eq!(verdict.fsrs_rating, 1);
    assert!(verdict.false_mastery);
    assert!(!verdict.correct_answer_display.is_empty());
    tag_attempt_error(verdict.attempt_id, "CONCEPT_GAP".into()).unwrap();

    let dash = get_diagnostics(14).unwrap();
    assert_eq!(dash.top_roi.len(), 10);
    assert!(dash.mistakes_count >= 1);
    assert!(
        !get_topic_question_ids("coa.cache_mem".into(), 5)
            .unwrap()
            .is_empty()
    );
    assert!(!search_offline("cache".into(), 5).unwrap().is_empty());
}

#[test]
fn raw_asset_pread_and_bounds_check() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_raw_asset");
    let content_path = dir.path().join("content.db");
    let assets_path = seed_edge_content_db(&content_path);

    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        assets_path,
        0,
        -1,
        "dev_raw".into(),
        "2027-02-07".into(),
    )
    .unwrap();
    let bytes = get_asset_bytes("a_raw".into()).unwrap();
    assert_eq!(bytes, b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload");
    assert!(get_asset_bytes("a_bad".into()).is_err());
}

#[test]
fn init_engine_validation_and_reinit() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_init_val");
    let content_path = dir.path().join("content.db");
    let assets_path = seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");

    for bad_date in ["2027-2-7", " 2027-02-07 ", "2027-13-01", "not-a-date"] {
        assert!(
            init_engine(
                user_path.to_string_lossy().into_owned(),
                content_path.to_string_lossy().into_owned(),
                assets_path.clone(),
                0,
                -1,
                "dev_val".into(),
                bad_date.into(),
            )
            .is_err(),
            "expected date rejection for {bad_date:?}"
        );
    }

    assert!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            dir.path().join("missing.db").to_string_lossy().into_owned(),
            assets_path.clone(),
            0,
            -1,
            "dev_val".into(),
            "2027-02-07".into(),
        )
        .is_err()
    );

    let empty_meta = dir.path().join("empty_meta.db");
    let conn = StorageEngine::create_uninitialized_content_db(&empty_meta).unwrap();
    drop(conn);
    assert!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            empty_meta.to_string_lossy().into_owned(),
            assets_path.clone(),
            0,
            -1,
            "dev_val".into(),
            "2027-02-07".into(),
        )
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
            assets_path.clone(),
            0,
            -1,
            "dev_val".into(),
            "2027-02-07".into(),
        )
        .is_err()
    );

    // Re-init switches exam date cleanly (far out -> constant 0.90 retention target).
    init_engine(
        user_path.to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        assets_path,
        0,
        -1,
        "dev_val".into(),
        "2030-02-07".into(),
    )
    .unwrap();
    let plan = get_daily_plan(60).unwrap();
    assert_eq!(plan.target_retention, 0.90);
}

#[test]
fn error_paths_and_guardrails() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_errors");
    let content_path = dir.path().join("content.db");
    let assets_path = seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");
    init_engine(
        user_path.to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        assets_path,
        0,
        -1,
        "dev_err".into(),
        "2027-02-07".into(),
    )
    .unwrap();

    // Legacy NULL marks decodes cleanly as None; answer lookup matches anti-leak semantics.
    let legacy = get_question_detail("q_legacy_null".into()).unwrap();
    assert_eq!(legacy.marks, None);
    assert!(!legacy.gradeable);
    assert_eq!(
        get_question_answer("q_mcq".into()).unwrap(),
        Some("Option B".into())
    );
    assert_eq!(get_question_answer("q_legacy_null".into()).unwrap(), None);
    assert!(get_question_answer("NO-SUCH".into()).is_err());

    assert!(get_question_detail("NO-SUCH".into()).is_err());
    assert!(get_asset_bytes("NO-SUCH".into()).is_err());
    assert!(get_asset_bytes("a_bad".into()).is_err());

    // Invalid response / confidence / non-gradeable / deprecated / variant mismatch.
    assert!(submit_attempt(None, "q_mcq".into(), "not-json".into(), "SURE".into(), 1000).is_err());
    assert!(
        submit_attempt(
            None,
            "q_mcq".into(),
            r#"{"mode":"mcq","idx":1}"#.into(),
            "CERTAIN".into(),
            1000,
        )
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
    .unwrap();
    assert!(!graded.is_correct);
    assert!(graded.false_mastery);
    assert_eq!(graded.correct_answer_display, "Option B");

    // Invalid tag and nonexistent attempt_id must both fail without writing dangling events.
    assert!(tag_attempt_error("no-such-id".into(), "BOGUS".into()).is_err());
    let err = tag_attempt_error("no-such-id".into(), "CONCEPT_GAP".into())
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
    assert!(search_offline("".into(), 10).unwrap().is_empty());
    assert!(search_offline("  \"\"  ".into(), 10).unwrap().is_empty());
    assert!(search_offline("cache".into(), 0).unwrap().is_empty());
    let hits = search_offline("cache".into(), 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|h| h.snippet.contains("αβγ")));
    let _ = search_offline("OR C++ a:b NOT NEAR".into(), 10).unwrap();

    // Defensive unsupported-encoding error path (bypassing content CHECK constraint).
    let bad_enc_db = dir.path().join("bad_enc.db");
    let bad_enc_bin = dir.path().join("bad_enc.bin");
    std::fs::write(&bad_enc_bin, b"\x01\x02\x03\x04").unwrap();
    let bc = Connection::open(&bad_enc_db).unwrap();
    bc.execute_batch(&format!(
        "CREATE TABLE pack_meta (pack_id TEXT PRIMARY KEY, schema_ver INTEGER NOT NULL, content_ver TEXT NOT NULL, built_at_ms INTEGER NOT NULL);
         INSERT INTO pack_meta VALUES ('bad_enc', {}, 'test', 0);
         CREATE TABLE assets (asset_id TEXT PRIMARY KEY, mime_type TEXT NOT NULL, encoding TEXT NOT NULL, byte_offset INTEGER NOT NULL, byte_len INTEGER NOT NULL);
         INSERT INTO assets VALUES ('a_bad_enc', 'image/webp', 'brotli', 0, 4);",
        gate_storage::CONTENT_SCHEMA_VERSION
    ))
    .unwrap();
    drop(bc);
    init_engine(
        user_path.to_string_lossy().into_owned(),
        bad_enc_db.to_string_lossy().into_owned(),
        bad_enc_bin.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_err".into(),
        "2027-02-07".into(),
    )
    .unwrap();
    let enc_err = get_asset_bytes("a_bad_enc".into()).unwrap_err().to_string();
    assert!(enc_err.contains("unsupported asset encoding: brotli"));
}

#[test]
fn full_corpus_all_3406_questions_and_utf8_search_sweep() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        println!(
            "[full_corpus_all_3406_questions_and_utf8_search_sweep] skipped (compiled pack absent)"
        );
        return;
    };
    let dir = TempDirGuard::new("ffi_sweep");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_sweep".into(),
        "2027-02-07".into(),
    )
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
        let d = get_question_detail(qid.clone()).unwrap();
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
        let hits = search_offline(q.into(), 50).unwrap();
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

#[test]
fn dynamic_exam_date_persists_across_reinit() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        return;
    };
    let dir = TempDirGuard::new("ffi_exam_date");
    let user = dir.path().join("user.db").to_string_lossy().into_owned();
    let content_s = content.to_string_lossy().into_owned();
    let assets_s = assets.to_string_lossy().into_owned();
    init_engine(
        user.clone(),
        content_s.clone(),
        assets_s.clone(),
        0,
        -1,
        "dev_date".into(),
        "".into(),
    )
    .unwrap();
    assert_eq!(get_exam_date().unwrap(), None);
    assert_eq!(get_daily_plan(30).unwrap().target_retention, 0.90);

    let days_since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .div_euclid(86_400) as i64
        + 45;
    let target_iso = iso_from_days(days_since_epoch);
    assert_eq!(set_exam_date(target_iso.clone()).unwrap(), target_iso);
    assert_eq!(
        get_exam_date().unwrap().as_deref(),
        Some(target_iso.as_str())
    );

    init_engine(
        user,
        content_s,
        assets_s,
        0,
        -1,
        "dev_date".into(),
        "".into(),
    )
    .unwrap();
    assert_eq!(
        get_exam_date().unwrap().as_deref(),
        Some(target_iso.as_str())
    );
    assert_eq!(get_daily_plan(30).unwrap().target_retention, 0.90);
}

#[test]
fn topic_titles_are_human_readable() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        return;
    };
    let dir = TempDirGuard::new("ffi_topic_titles");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_titles".into(),
        "".into(),
    )
    .unwrap();

    let titles = get_topic_titles().unwrap();
    assert!(titles.len() >= 54);
    let verbal = titles.iter().find(|t| t.id == "ga.verbal").unwrap();
    assert_eq!(verbal.title, "Verbal Aptitude");
}

#[test]
fn search_offline_orders_by_bm25_rank() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_bm25");
    let content_path = dir.path().join("content.db");
    let assets_path = dir.path().join("assets.bin");
    std::fs::write(&assets_path, b"").unwrap();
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
        assets_path.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_bm25".into(),
        "".into(),
    )
    .unwrap();
    let hits = search_offline("paging".into(), 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].entity_id, "Z_STRONG");
    assert_eq!(hits[1].entity_id, "A_WEAK");
}

#[test]
fn design_support_commands_round_trip() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        return;
    };
    let dir = TempDirGuard::new("ffi_design_support");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_design".into(),
        "".into(),
    )
    .unwrap();

    set_user_pref("focus_subjects".into(), r#"["coa","os"]"#.into()).unwrap();
    assert!(
        get_user_prefs()
            .unwrap()
            .iter()
            .any(|p| p.key == "focus_subjects")
    );
    assert!(set_user_pref("bad".into(), "not-json".into()).is_err());

    set_user_pref("onboarding_done".into(), "true".into()).unwrap();
    let ids = get_topic_question_ids("coa.cache_mem".into(), 3).unwrap();
    let sid = start_sprint_session("DAILY_SPRINT".into()).unwrap();
    let cbt_sid = start_sprint_session("FULL_CBT".into()).unwrap();
    assert!(!cbt_sid.is_empty());
    assert!(start_sprint_session("MOCK".into()).is_err());
    assert!(start_sprint_session("BOGUS".into()).is_err());
    let q0 = get_question_detail(ids[0].clone()).unwrap();
    let wrong0 = match q0.q_type.as_str() {
        "MCQ" => r#"{"mode":"mcq","idx":9}"#,
        "MSQ" => r#"{"mode":"msq","mask":0}"#,
        _ => r#"{"mode":"nat","value":9999999.0}"#,
    };
    let verdict = submit_attempt(
        Some(sid.clone()),
        ids[0].clone(),
        wrong0.into(),
        "SURE".into(),
        1000,
    )
    .unwrap();
    finish_sprint_session(sid.clone()).unwrap();
    assert!(finish_sprint_session("missing".into()).is_err());
    let history = get_sprint_history(10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].session_id, sid);
    assert_eq!(history[0].mode, "DAILY_SPRINT");
    assert_eq!(history[0].total_questions, 1);
    assert_eq!(history[0].wrong, 1);

    tag_attempt_error(verdict.attempt_id.clone(), "CONCEPT_GAP".into()).unwrap();
    assert!(!get_mistakes(30, None, false, None, 20).unwrap().is_empty());
    assert_eq!(
        get_mistakes(30, Some("CONCEPT_GAP".into()), false, None, 20)
            .unwrap()
            .len(),
        1
    );
    assert!(get_mistakes(30, Some("BAD_TAG".into()), false, None, 20).is_err());

    let dash = get_diagnostics(30).unwrap();
    assert_eq!(dash.sprints_count, 1);
    assert_eq!(dash.mistakes_count, 1);

    let export = export_user_data().unwrap();
    assert!(export.contains("focus_subjects"));
    assert!(export.contains(&ids[0]));
    assert!(export.contains(&sid));

    reset_progress().unwrap();
    assert!(get_mistakes(30, None, false, None, 20).unwrap().is_empty());
    assert!(get_sprint_history(10).unwrap().is_empty());
    let prefs_after = get_user_prefs().unwrap();
    assert!(prefs_after.iter().all(|p| p.key != "focus_subjects"));
    assert!(
        prefs_after
            .iter()
            .any(|p| p.key == "onboarding_done" && p.val_json == "true")
    );
}

#[test]
fn orphaned_sessions_finalize_on_reinit() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_orphan_sessions");
    let content_path = dir.path().join("content.db");
    let assets_path = seed_edge_content_db(&content_path);
    let user_path = dir.path().join("user.db");
    let user_s = user_path.to_string_lossy().into_owned();
    let content_s = content_path.to_string_lossy().into_owned();

    init_engine(
        user_s.clone(),
        content_s.clone(),
        assets_path.clone(),
        0,
        -1,
        "dev_orph".into(),
        "".into(),
    )
    .unwrap();

    // Start two sessions without calling finish_sprint_session: one with an attempt, one empty.
    let sid_with_attempt = start_sprint_session("DAILY_SPRINT".into()).unwrap();
    let _sid_empty = start_sprint_session("TOPIC_DRILL".into()).unwrap();
    submit_attempt(
        Some(sid_with_attempt.clone()),
        "q_mcq".into(),
        r#"{"mode":"mcq","idx":0}"#.into(),
        "SURE".into(),
        4_000,
    )
    .unwrap();
    assert!(get_sprint_history(10).unwrap().is_empty());

    // Simulated process restart: init_engine recovers the session with attempts and hides the empty one.
    init_engine(
        user_s,
        content_s,
        assets_path,
        0,
        -1,
        "dev_orph".into(),
        "".into(),
    )
    .unwrap();
    let history = get_sprint_history(10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].session_id, sid_with_attempt);
    assert_eq!(history[0].total_questions, 1);
    assert!(history[0].finished_at_ms.is_some());
    assert!((history[0].total_score - (-2.0 / 3.0)).abs() < 1e-4);
    assert!((history[0].neg_bleed - (2.0 / 3.0)).abs() < 1e-4);
}

#[test]
fn phase1_and_phase2_commands_end_to_end() {
    let _guard = lock_runtime();
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let (Some(content), Some(assets)) = (compiled_content_db(&root), compiled_assets_bin(&root))
    else {
        return;
    };
    let dir = TempDirGuard::new("ffi_p12");
    init_engine(
        dir.path().join("user.db").to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_p12".into(),
        "2027-02-07".into(),
    )
    .unwrap();

    // Similar questions in coa.cache_mem (BM25 keyword overlap).
    let sim = get_similar_questions("CS-2026-S1-Q38".into(), 3).unwrap();
    assert!(!sim.is_empty());
    assert!(sim.iter().all(|h| h.entity_id != "CS-2026-S1-Q38"));
    assert!(sim.iter().all(|h| h.topic_id == "coa.cache_mem"));

    // Authored concept cards compiled with callout & table blocks.
    let cards = get_topic_cards("coa.cache_mem".into()).unwrap();
    assert!(!cards.is_empty());
    assert!(
        cards
            .iter()
            .any(|c| c.ast_json.contains("\"t\":\"callout\""))
    );
    assert!(cards.iter().any(|c| c.ast_json.contains("\"t\":\"table\"")));

    // FTS search surfaces CARD entries.
    let card_hits = search_offline("associativity tag".into(), 20).unwrap();
    assert!(card_hits.iter().any(|h| h.entity_type == "CARD"));

    // Syllabus progress covers 56 topics (54 active + 2 deprecated).
    let syllabus = get_syllabus_progress().unwrap();
    assert_eq!(syllabus.len(), 56);
    assert_eq!(syllabus.iter().filter(|t| !t.deprecated_2027).count(), 54);
    assert_eq!(syllabus.iter().filter(|t| t.deprecated_2027).count(), 2);

    // Topic PYQ sheet honors year filter + repeat_of schema v3.
    let recent_cache =
        get_topic_questions("coa.cache_mem".into(), Some(2020), Some(2026), true, 100).unwrap();
    assert!(!recent_cache.is_empty());
    assert!(
        recent_cache
            .iter()
            .all(|q| q.gradeable && q.year.unwrap_or(0) >= 2020)
    );
    let repeated = get_question_detail("CS-1994-Q73".into()).unwrap();
    assert_eq!(repeated.repeat_of.as_deref(), Some("CS-1992-Q28"));

    // Bookmarks, 500-char note cap, export, and Saved list.
    set_question_bookmark("CS-2026-S1-Q38".into(), true).unwrap();
    set_question_note("CS-2026-S1-Q38".into(), "  Check index bits  ".into()).unwrap();
    assert!(set_question_note("CS-2026-S1-Q38".into(), "x".repeat(501)).is_err());
    let ann = get_question_annotation("CS-2026-S1-Q38".into()).unwrap();
    assert!(ann.is_bookmarked);
    assert_eq!(ann.note_text, "Check index bits");
    let saved = get_saved_questions(None, 50).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].item_id, "CS-2026-S1-Q38");
    assert_eq!(
        get_saved_questions(Some("coa.cache_mem".into()), 50)
            .unwrap()
            .len(),
        1
    );
    assert!(
        get_saved_questions(Some("os.virt_mem".into()), 50)
            .unwrap()
            .is_empty()
    );

    // Early manual save (< 10 attempts) must NOT lock out the real 10-attempt auto-Baseline.
    let early = save_checkpoint("Day 1 note".into()).unwrap();
    assert!(!early.is_baseline);

    // 10 non-skipped attempts trigger automatic Baseline checkpoint; due_only uses fsrs_states.
    let pool = get_topic_question_ids("coa.cache_mem".into(), 10).unwrap();
    let pool_os = get_topic_question_ids("os.virt_mem".into(), 5).unwrap();
    let mut all_ids = pool;
    all_ids.extend(pool_os);
    for qid in all_ids.iter().take(10) {
        let q = get_question_detail(qid.clone()).unwrap();
        let wrong = match q.q_type.as_str() {
            "MCQ" => r#"{"mode":"mcq","idx":9}"#,
            "MSQ" => r#"{"mode":"msq","mask":0}"#,
            _ => r#"{"mode":"nat","value":9999999.0}"#,
        };
        submit_attempt(None, qid.clone(), wrong.into(), "SURE".into(), 30_000).unwrap();
    }
    let cps = get_checkpoints().unwrap();
    assert!(cps.iter().any(|c| c.is_baseline && c.attempts_n >= 10));
    let manual = save_checkpoint("Mid-check".into()).unwrap();
    assert!(!manual.is_baseline);
    assert_eq!(get_checkpoints().unwrap().len(), cps.len() + 1);

    let drill = get_checkpoint_drill_ids(8).unwrap();
    assert!(!drill.is_empty());

    // Force one item due in user DB and verify due_only matches fsrs_states & topic_id filter.
    {
        let uconn = Connection::open(dir.path().join("user.db")).unwrap();
        uconn
            .execute(
                "UPDATE fsrs_states SET due_at_ms = 1 WHERE item_id = ?1",
                params![all_ids[0]],
            )
            .unwrap();
    }
    let due_mistakes = get_mistakes(1, None, true, None, 50).unwrap();
    assert!(due_mistakes.iter().any(|m| m.item_id == all_ids[0]));
    assert!(
        get_mistakes(1, None, true, Some("coa.cache_mem".into()), 50)
            .unwrap()
            .iter()
            .any(|m| m.item_id == all_ids[0])
    );
    assert!(
        get_mistakes(1, None, true, Some("os.virt_mem".into()), 50)
            .unwrap()
            .iter()
            .all(|m| m.item_id != all_ids[0])
    );

    // UTF-8 curly apostrophe regression: CS-1995-Q8 title is "Belady’s anomaly".
    let belady = get_similar_questions("CS-1995-Q8".into(), 3).unwrap();
    assert!(belady.iter().all(|h| h.entity_id != "CS-1995-Q8"));

    // Skip must not pollute mistakes_count or get_mistakes.
    let before_skips = get_mistakes(30, None, false, None, 200).unwrap().len();
    submit_attempt(
        None,
        all_ids[10].clone(),
        r#"{"mode":"skipped"}"#.into(),
        "SURE".into(),
        1_000,
    )
    .unwrap();
    assert_eq!(
        get_mistakes(30, None, false, None, 200).unwrap().len(),
        before_skips
    );

    // set_user_pref("exam_date_iso", ...) must validate strictly and update exam_date.
    assert!(set_user_pref("exam_date_iso".into(), "\"bad-date\"".into()).is_err());
    set_user_pref("exam_date_iso".into(), "\"2027-02-14\"".into()).unwrap();
    assert_eq!(get_exam_date().unwrap().as_deref(), Some("2027-02-14"));

    // Structured export v4: includes sync_events log + object checkpoint snapshots.
    let exported = export_user_data().unwrap();
    let exported_val: serde_json::Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(exported_val["version"], 4);
    assert!(exported_val["sync_events"].is_array());
    assert!(exported_val["checkpoints"][0]["snapshot"].is_object());
    assert!(exported.contains("\"bookmarks\""));
    assert!(exported.contains("Check index bits"));

    // EXPLAIN QUERY PLAN: neither get_topic_questions nor get_similar_questions scans search_fts.
    {
        let uconn =
            StorageEngine::open_user_readonly(&dir.path().join("user.db"), &content).unwrap();
        let plan_topic: Vec<String> = uconn
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT q.id, q.search_title FROM content.questions q
                 WHERE q.topic_id = 'coa.cache_mem'
                 ORDER BY q.year DESC, q.id ASC LIMIT 100",
            )
            .unwrap()
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(
            plan_topic.iter().any(|p| p.contains("idx_q_topic")),
            "expected idx_q_topic in {plan_topic:?}"
        );
        let plan_sim: Vec<String> = uconn
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT topic_id, search_title, prompt_ast, solution_ast
                 FROM content.questions WHERE id = 'CS-1995-Q8' LIMIT 1",
            )
            .unwrap()
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(
            !plan_sim.iter().any(|p| p.contains("search_fts")),
            "unexpected search_fts scan in {plan_sim:?}"
        );
    }

    // Atomic reset clears bookmarks & checkpoints too.
    reset_progress().unwrap();
    assert!(get_saved_questions(None, 50).unwrap().is_empty());
    assert!(get_checkpoints().unwrap().is_empty());
}

#[test]
fn export_and_import_backup_roundtrip_merge_replace_and_rejects_corrupt() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_backup_roundtrip");
    let content_path = dir.path().join("content.db");
    let assets_path = seed_edge_content_db(&content_path);
    let user_a = dir.path().join("user_a.db");
    let user_b = dir.path().join("user_b.db");
    let content_s = content_path.to_string_lossy().into_owned();

    // Seed Device A with prefs, session, attempt, error tag, bookmark, note, checkpoint.
    init_engine(
        user_a.to_string_lossy().into_owned(),
        content_s.clone(),
        assets_path.clone(),
        0,
        -1,
        "dev_a".into(),
        "2027-02-07".into(),
    )
    .unwrap();
    set_user_pref("theme_mode".into(), "\"dark\"".into()).unwrap();
    let sid = start_sprint_session("DAILY_SPRINT".into()).unwrap();
    let v = submit_attempt(
        Some(sid.clone()),
        "q_mcq".into(),
        r#"{"mode":"mcq","idx":0}"#.into(),
        "SURE".into(),
        5_000,
    )
    .unwrap();
    tag_attempt_error(v.attempt_id, "CONCEPT_GAP".into()).unwrap();
    finish_sprint_session(sid).unwrap();
    set_question_bookmark("q_mcq".into(), true).unwrap();
    set_question_note("q_mcq".into(), "Backup note".into()).unwrap();
    let _cp = save_checkpoint("Week 1".into()).unwrap();

    let backup_a = export_user_data().unwrap();
    let export_file = dir.path().join("backup_file.json");
    export_user_data_to_file(export_file.to_string_lossy().into_owned()).unwrap();
    let parsed_a: serde_json::Value = serde_json::from_str(&backup_a).unwrap();
    assert_eq!(parsed_a["version"], 4);
    assert!(parsed_a["sync_events"].as_array().unwrap().len() >= 7);

    // Seed Device B with a distinct bookmark and exam date, then MERGE backup_a.
    init_engine(
        user_b.to_string_lossy().into_owned(),
        content_s,
        assets_path,
        0,
        -1,
        "dev_b".into(),
        "2027-02-21".into(),
    )
    .unwrap();
    set_question_bookmark("q_legacy_null".into(), true).unwrap();
    let saved_before = get_saved_questions(None, 50).unwrap();
    assert_eq!(saved_before.len(), 1);

    // Corrupt / unsupported backups fail cleanly without mutating Device B.
    assert!(
        import_user_data(r#"{"version":3,"sync_events":[]}"#.into(), false)
            .unwrap_err()
            .to_string()
            .contains("unsupported backup version 3")
    );
    let type_err = import_user_data(
        r#"{"version":4,"sync_events":[{"event_id":"e1","device_id":"d","event_type":"ERROR_TAG","payload_json":"{\"event\":\"PREF_UPDATED\",\"key\":\"k\",\"val_json\":\"1\"}","created_at_ms":1}]}"#.into(),
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(type_err.contains("event_type mismatch"), "got: {type_err}");
    let date_err = import_user_data(
        r#"{"version":4,"sync_events":[{"event_id":"e1","device_id":"d","event_type":"PREF","payload_json":"{\"event\":\"PREF_UPDATED\",\"key\":\"exam_date_iso\",\"val_json\":\"\\\"not-a-date\\\"\"}","created_at_ms":1}]}"#.into(),
        true,
    )
    .unwrap_err()
    .to_string();
    assert!(
        date_err.contains("invalid exam_date_iso"),
        "got: {date_err}"
    );
    let stab_err = import_user_data(
        r#"{"version":4,"sync_events":[{"event_id":"e1","device_id":"d","event_type":"ATTEMPT","payload_json":"{\"event\":\"ATTEMPT\",\"attempt_id\":\"a1\",\"session_id\":null,\"item_id\":\"q_mcq\",\"topic_id\":\"coa.cache_mem\",\"q_type\":\"MCQ\",\"marks\":1,\"score_delta\":0.0,\"is_correct\":true,\"is_skipped\":false,\"elapsed_ms\":1000,\"expected_ms\":60000,\"confidence\":\"SURE\",\"fsrs_rating\":3,\"prev_state\":null,\"elapsed_days_f32\":0.0,\"new_stability\":-1.0,\"new_stability_fast\":1.0,\"new_difficulty\":5.0,\"next_due_ms\":1000}","created_at_ms":1}]}"#.into(),
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(
        stab_err.contains("invalid new_stability"),
        "got: {stab_err}"
    );
    let dup_err = import_user_data(
        r#"{"version":4,"sync_events":[{"event_id":"dup","device_id":"d","event_type":"PREF","payload_json":"{\"event\":\"PREF_UPDATED\",\"key\":\"a\",\"val_json\":\"1\"}","created_at_ms":1},{"event_id":"dup","device_id":"d","event_type":"PREF","payload_json":"{\"event\":\"PREF_UPDATED\",\"key\":\"b\",\"val_json\":\"2\"}","created_at_ms":2}]}"#.into(),
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(dup_err.contains("conflicting payload"), "got: {dup_err}");
    assert_eq!(get_saved_questions(None, 50).unwrap().len(), 1);

    // Streaming file import merges Device A's backup without large bridge strings.
    let sf = import_user_data_from_file(export_file.to_string_lossy().into_owned(), false).unwrap();
    assert!(!sf.replaced_existing);
    assert!(sf.imported_events >= 7, "got: {sf:?}");
    assert_eq!(get_saved_questions(None, 50).unwrap().len(), 2);
    assert_eq!(get_checkpoints().unwrap().len(), 1);
    assert_eq!(get_sprint_history(10).unwrap().len(), 1);
    assert_eq!(
        get_mistakes(30, Some("CONCEPT_GAP".into()), false, None, 20)
            .unwrap()
            .len(),
        1
    );

    // Re-importing the exact same backup is idempotent (all duplicates skipped).
    let s1 = import_user_data(backup_a.clone(), false).unwrap();
    assert!(!s1.replaced_existing);
    assert_eq!(s1.imported_events, 0);
    assert_eq!(s1.skipped_duplicates, sf.imported_events);
    let s2 = import_user_data(backup_a.clone(), false).unwrap();
    assert_eq!(s2.imported_events, 0);
    assert_eq!(s2.skipped_duplicates, sf.imported_events);
    assert_eq!(s2.total_events, sf.total_events);

    // Replace import wipes Device B's q_legacy_null bookmark and restores Device A verbatim.
    let s3 = import_user_data(backup_a, true).unwrap();
    assert!(s3.replaced_existing);
    assert_eq!(s3.imported_events, sf.imported_events);
    assert_eq!(s3.skipped_duplicates, 0);
    let saved_after = get_saved_questions(None, 50).unwrap();
    assert_eq!(saved_after.len(), 1);
    assert_eq!(saved_after[0].item_id, "q_mcq");
    assert_eq!(saved_after[0].note_text, "Backup note");
    assert_eq!(get_exam_date().unwrap().as_deref(), Some("2027-02-07"));
}

#[test]
fn remediation_regressions_sessions_similarity_snippets_and_init_validation() {
    let _guard = lock_runtime();
    let dir = TempDirGuard::new("ffi_remediation_reg");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    let conn =
        StorageEngine::create_content_db(&content, "ffi-reg", "test", 1_766_000_000_000).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem','coa','Cache',3.0,60,0),
                ('os.sched','os','Scheduling',2.0,45,0)",
        [],
    )
    .unwrap();
    let assets_bin = dir.path().join("assets.bin");
    std::fs::write(&assets_bin, b"RIFF\x00\x00\x00\x00WEBPx").unwrap();
    // q_img_a and q_img_b share AST JSON keys ("paragraph", "asset_image") and a
    // SHA-256-like asset_id, with completely disjoint plain text across topics.
    // q_real_match shares actual text ("associative cache hit") with q_img_a.
    let shared_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            prompt_ast, answer_json, solution_ast
         ) VALUES
            ('q_img_a','coa.cache_mem','MCQ',2,-0.6667,165,3,1,'S1',2025,0,'OFFICIAL',
             ?1,'{\"mode\":\"mcq\",\"alternatives\":[0]}','[]'),
            ('q_img_b','coa.cache_mem','MCQ',2,-0.6667,165,3,1,'S1',2024,0,'OFFICIAL',
             ?2,'{\"mode\":\"mcq\",\"alternatives\":[0]}','[]'),
            ('q_real_match','coa.cache_mem','MCQ',2,-0.6667,165,3,1,'S1',2023,0,'OFFICIAL',
             '[{\"t\":\"paragraph\",\"inlines\":[{\"t\":\"text\",\"v\":\"Direct associative cache hit rate\"}]}]',
             '{\"mode\":\"mcq\",\"alternatives\":[0]}','[]')",
        params![
            format!(
                r#"[{{"t":"paragraph","inlines":[{{"t":"text","v":"associative cache hit latency"}}]}},{{"t":"asset_image","asset_id":"{shared_hash}","alt":"diagram"}}]"#
            ),
            format!(
                r#"[{{"t":"paragraph","inlines":[{{"t":"text","v":"preemptive round robin quantum"}}]}},{{"t":"asset_image","asset_id":"{shared_hash}","alt":"diagram"}}]"#
            ),
        ],
    )
    .unwrap();
    // Long (>100 char) non-ASCII body containing an ASCII needle late in the text.
    let long_utf8_body = format!(
        "{} pipelined {} hazard detection",
        "αβγδ".repeat(35),
        "δεζθ".repeat(10)
    );
    conn.execute(
        "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
         VALUES
            ('QUESTION','q_img_a','coa.cache_mem','UTF8 Pipe',?1),
            ('QUESTION','q_img_b','coa.cache_mem','Paragraph Asset',?2),
            ('QUESTION','q_real_match','coa.cache_mem','Cache Hit','Direct associative cache hit rate')",
        params![
            long_utf8_body,
            format!("paragraph asset_image {shared_hash} preemptive round robin quantum"),
        ],
    )
    .unwrap();
    drop(conn);

    // Invalid exam_date_iso must fail before creating user.db on disk.
    let init_err = init_engine(
        user.to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets_bin.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_reg".into(),
        "not-a-date".into(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        init_err.contains("exam_date") || init_err.contains("YYYY-MM-DD"),
        "unexpected error: {init_err}"
    );
    assert!(
        !user.exists(),
        "invalid init_engine must not create user.db"
    );

    init_engine(
        user.to_string_lossy().into_owned(),
        content.to_string_lossy().into_owned(),
        assets_bin.to_string_lossy().into_owned(),
        0,
        -1,
        "dev_reg".into(),
        "2027-02-07".into(),
    )
    .unwrap();

    // FULL_CBT is accepted; deprecated MOCK is rejected.
    let cbt_id = start_sprint_session("FULL_CBT".into()).unwrap();
    assert!(!cbt_id.is_empty());
    let mock_err = start_sprint_session("MOCK".into()).unwrap_err().to_string();
    assert!(
        mock_err.contains("MOCK") || mock_err.contains("session mode"),
        "got: {mock_err}"
    );

    // Similarity uses extracted AST text only, ignoring JSON keys and shared asset hashes.
    let sim = get_similar_questions("q_img_a".into(), 5).unwrap();
    let sim_ids: Vec<&str> = sim.iter().map(|s| s.entity_id.as_str()).collect();
    assert!(
        sim_ids.contains(&"q_real_match"),
        "expected q_real_match in {sim_ids:?}"
    );
    assert!(
        !sim_ids.contains(&"q_img_b"),
        "shared JSON keys/asset_id must not match q_img_b: {sim_ids:?}"
    );

    // ASCII needle inside a long non-ASCII body produces a centered snippet containing the needle.
    let hits = search_offline("pipelined".into(), 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0].snippet.contains("pipelined"),
        "snippet missed needle: {:?}",
        hits[0].snippet
    );

    // Also verify real-corpus CS-2025-S2-Q1 when pack is compiled locally.
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    if let (Some(c_real), Some(a_real)) = (compiled_content_db(&root), compiled_assets_bin(&root)) {
        let user_real = dir.path().join("user_real.db");
        init_engine(
            user_real.to_string_lossy().into_owned(),
            c_real.to_string_lossy().into_owned(),
            a_real.to_string_lossy().into_owned(),
            0,
            -1,
            "dev_reg_real".into(),
            "2027-02-07".into(),
        )
        .unwrap();
        let real_sim = get_similar_questions("CS-2025-S2-Q1".into(), 5).unwrap();
        for hit in &real_sim {
            assert_ne!(hit.entity_id, "CS-2025-S2-Q1");
        }
    }
}
