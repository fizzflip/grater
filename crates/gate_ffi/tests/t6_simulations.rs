//! T6 end-to-end FFI simulations: full MVRL sprint + restart persistence,
//! concurrent Tokio access, and Rust <-> Dart FRB contract parity.

use gate_domain::AnswerSpec;
use gate_ffi::api::{
    get_asset_bytes, get_daily_plan, get_diagnostics, get_question_detail, get_topic_question_ids,
    init_engine, search_offline, submit_attempt, tag_attempt_error,
};
use gate_scheduler::UserResponse;
use gate_storage::{CONTENT_SCHEMA_VERSION, StorageEngine};
use gate_test_support::{TempDirGuard, repo_root};
use rusqlite::{Connection, params};
use std::path::Path;
use std::time::Instant;

static RUNTIME_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn build_synthetic_content_db(path: &Path) {
    let conn = StorageEngine::create_content_db(path).unwrap();
    conn.execute(
        "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
         VALUES ('t6-sim', ?1, 'test', 1766000000000)",
        params![CONTENT_SCHEMA_VERSION],
    )
    .unwrap();
    let webp = b"RIFF\x14\x00\x00\x00WEBPVP8 \x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    conn.execute(
        "INSERT INTO assets (asset_id, mime_type, encoding, data)
         VALUES ('img_raw', 'image/webp', 'raw', ?1)",
        params![&webp[..]],
    )
    .unwrap();
    for (id, domain, weight, mins) in [
        ("ga.quant", "ga", 5.5, 45),
        ("coa.cache_mem", "coa", 3.0, 60),
        ("os.scheduling", "os", 2.0, 45),
    ] {
        conn.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?1, ?3, ?4, 0)",
            params![id, domain, weight, mins],
        )
        .unwrap();
        for qi in 0..12usize {
            let (q_type, neg, ans) = match qi % 3 {
                0 => ("MCQ", -2.0 / 3.0, r#"{"mode":"mcq","alternatives":[1]}"#),
                1 => ("MSQ", 0.0, r#"{"mode":"msq","alternatives":[5]}"#),
                _ => ("NAT", 0.0, r#"{"mode":"nat","ranges":[[4.0,4.0]]}"#),
            };
            let qid = format!("{id}-Q{qi:02}");
            conn.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    prompt_ast, answer_json, solution_ast, search_text
                 ) VALUES (?1,?2,?3,2,?4,165,3,1,'SIM',?5,0,'OFFICIAL',
                           '[{\"t\":\"asset_image\",\"asset_id\":\"img_raw\",\"alt\":\"sim\"}]',
                           ?6,'[]','cache scheduling')",
                params![qid, id, q_type, neg, 2026 - (qi % 5) as i64, ans],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
                 VALUES ('QUESTION', ?1, ?2, 'Cache', 'αβγ cache scheduling δεζ → 1')",
                params![qid, id],
            )
            .unwrap();
        }
    }
}

fn response_for(ans: &AnswerSpec, make_correct: bool) -> UserResponse {
    if make_correct {
        match ans {
            AnswerSpec::Mcq { alternatives } => UserResponse::Mcq {
                idx: alternatives[0],
            },
            AnswerSpec::Msq { alternatives } => UserResponse::Msq {
                mask: alternatives[0],
            },
            AnswerSpec::Nat { ranges } => UserResponse::Nat { value: ranges[0].0 },
        }
    } else {
        match ans {
            AnswerSpec::Mcq { alternatives } => UserResponse::Mcq {
                idx: (0u8..4).find(|i| !alternatives.contains(i)).unwrap_or(4),
            },
            AnswerSpec::Msq { alternatives } => UserResponse::Msq {
                mask: (1u8..16).find(|m| !alternatives.contains(m)).unwrap_or(0),
            },
            AnswerSpec::Nat { ranges } => {
                let hi = ranges
                    .iter()
                    .map(|(_, h)| *h)
                    .fold(f64::NEG_INFINITY, f64::max);
                UserResponse::Nat { value: hi + 50.0 }
            }
        }
    }
}

fn p95(samples: &mut [f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(f64::total_cmp);
    let idx = ((samples.len() - 1) * 95) / 100;
    samples[idx]
}

fn snake_to_pascal(s: &str) -> String {
    s.split('_')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[tokio::test]
async fn sim_ffi_sprint_restart_and_persistence() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let real_content = root.join("out/content.db");
    let dir = TempDirGuard::new("ffi_sim");
    let (content_path, source_label) = if real_content.is_file() {
        (real_content, "out/content.db")
    } else {
        let p = dir.path().join("content.db");
        build_synthetic_content_db(&p);
        (p, "synthetic")
    };
    let user_path = dir.path().join("user_state.db");

    assert_eq!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            content_path.to_string_lossy().into_owned(),
            "sim_device".into(),
            "2027-02-07".into(),
        )
        .await
        .unwrap(),
        "ready"
    );

    let t_plan = Instant::now();
    let plan = get_daily_plan(60).await.unwrap();
    let plan_ms = t_plan.elapsed().as_secs_f64() * 1000.0;
    assert!(!plan.items.is_empty());

    let ro = Connection::open(&content_path).unwrap();
    let mut detail_ms = Vec::new();
    let mut asset_ms = Vec::new();
    let mut submit_ms = Vec::new();
    let mut search_ms = Vec::new();
    let mut tagged = 0usize;

    for (idx, item) in plan.items.iter().take(20).enumerate() {
        let t0 = Instant::now();
        let detail = get_question_detail(item.item_id.clone()).await.unwrap();
        detail_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(detail.gradeable);
        assert!(matches!(detail.marks, Some(1 | 2)));

        let prompt: serde_json::Value = serde_json::from_str(&detail.prompt_ast).unwrap();
        if let Some(aid) = prompt
            .as_array()
            .and_then(|arr| arr.iter().find(|b| b["t"] == "asset_image"))
            .and_then(|b| b["asset_id"].as_str())
        {
            let ta = Instant::now();
            let (mime, bytes) = get_asset_bytes(aid.to_string()).await.unwrap();
            asset_ms.push(ta.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(mime, "image/webp");
            assert_eq!(&bytes[..4], b"RIFF");
        }

        let ans_json: String = ro
            .query_row(
                "SELECT answer_json FROM questions WHERE id = ?1",
                params![item.item_id],
                |r| r.get(0),
            )
            .unwrap();
        let ans: AnswerSpec = serde_json::from_str(&ans_json).unwrap();
        let (resp, conf) = match idx % 4 {
            0 => (response_for(&ans, true), "SURE"),
            1 => (response_for(&ans, false), "SURE"),
            2 => (response_for(&ans, false), "GUESS"),
            _ => (UserResponse::Skipped, "FIFTY"),
        };
        let ts = Instant::now();
        let verdict = submit_attempt(
            Some("s-sim-1".into()),
            item.item_id.clone(),
            serde_json::to_string(&resp).unwrap(),
            conf.into(),
            65_000,
        )
        .await
        .unwrap();
        submit_ms.push(ts.elapsed().as_secs_f64() * 1000.0);
        if !verdict.is_correct && !verdict.is_skipped {
            let tag = if idx % 2 == 0 {
                "SILLY_CALC"
            } else {
                "CONCEPT_GAP"
            };
            tag_attempt_error(verdict.attempt_id, tag.into())
                .await
                .unwrap();
            tagged += 1;
        }
    }

    let t_search = Instant::now();
    let hits = search_offline("cache".into(), 10).await.unwrap();
    search_ms.push(t_search.elapsed().as_secs_f64() * 1000.0);
    assert!(!hits.is_empty());
    let topic_qs = get_topic_question_ids("coa.cache_mem".into(), 5)
        .await
        .unwrap();
    assert!(!topic_qs.is_empty());

    let t_diag = Instant::now();
    let dash_before = get_diagnostics(14).await.unwrap();
    let diag_ms = t_diag.elapsed().as_secs_f64() * 1000.0;
    let plan_before = get_daily_plan(60).await.unwrap();
    assert!(tagged > 0);
    assert!(!dash_before.top_roi.is_empty());

    // Simulate full app restart by re-initializing on the same user_state.db.
    assert_eq!(
        init_engine(
            user_path.to_string_lossy().into_owned(),
            content_path.to_string_lossy().into_owned(),
            "sim_device".into(),
            "2027-02-07".into(),
        )
        .await
        .unwrap(),
        "ready"
    );
    let dash_after = get_diagnostics(14).await.unwrap();
    let plan_after = get_daily_plan(60).await.unwrap();
    assert_eq!(dash_before, dash_after);
    assert_eq!(
        plan_before
            .items
            .iter()
            .map(|i| (&i.item_id, i.bucket))
            .collect::<Vec<_>>(),
        plan_after
            .items
            .iter()
            .map(|i| (&i.item_id, i.bucket))
            .collect::<Vec<_>>()
    );

    println!(
        "[sim_ffi_sprint_restart_and_persistence] source={source_label} attempted={} tagged={tagged} plan_ms={plan_ms:.2} detail_p95_ms={:.2} asset_p95_ms={:.2} submit_p95_ms={:.2} search_ms={:.2} diag_ms={diag_ms:.2}",
        plan.items.len().min(20),
        p95(&mut detail_ms),
        p95(&mut asset_ms),
        p95(&mut submit_ms),
        p95(&mut search_ms),
    );
}

#[tokio::test]
async fn sim_concurrent_ffi_calls_no_deadlock() {
    let _guard = RUNTIME_TEST_LOCK.lock().await;
    let dir = TempDirGuard::new("ffi_concurrent");
    let content_path = dir.path().join("content.db");
    build_synthetic_content_db(&content_path);
    let user_path = dir.path().join("user_state.db");
    init_engine(
        user_path.to_string_lossy().into_owned(),
        content_path.to_string_lossy().into_owned(),
        "conc_dev".into(),
        "2027-02-07".into(),
    )
    .await
    .unwrap();

    let mut handles = Vec::new();
    for tid in 0..16usize {
        handles.push(tokio::spawn(async move {
            match tid % 4 {
                0 => {
                    let qid = format!("ga.quant-Q{:02}", (tid / 4) % 12);
                    let v = submit_attempt(
                        Some("conc".into()),
                        qid,
                        r#"{"mode":"skipped"}"#.into(),
                        "FIFTY".into(),
                        10_000,
                    )
                    .await
                    .unwrap();
                    tag_attempt_error(v.attempt_id, "TIME_PRESSURE".into())
                        .await
                        .unwrap();
                }
                1 => {
                    let _ = get_daily_plan(60).await.unwrap();
                    let _ = get_question_detail("coa.cache_mem-Q00".into())
                        .await
                        .unwrap();
                }
                2 => {
                    let (_, bytes) = get_asset_bytes("img_raw".into()).await.unwrap();
                    assert_eq!(&bytes[..4], b"RIFF");
                    let _ = search_offline("cache".into(), 5).await.unwrap();
                }
                _ => {
                    let _ = get_diagnostics(14).await.unwrap();
                    let _ = get_topic_question_ids("os.scheduling".into(), 5)
                        .await
                        .unwrap();
                }
            }
        }));
    }
    for h in handles {
        h.await.unwrap();
    }

    let uconn = Connection::open(&user_path).unwrap();
    let count: i64 = uconn
        .query_row("SELECT COUNT(*) FROM attempts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 4);
}

#[test]
fn frb_dart_binding_contract_matches_api_rs() {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let api_rs = std::fs::read_to_string(root.join("crates/gate_ffi/src/api.rs")).unwrap();
    let api_dart = std::fs::read_to_string(root.join("app/lib/bridge/api.dart")).unwrap();

    let mut rust_cmds = Vec::new();
    for line in api_rs.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("pub async fn ") {
            let name = rest.split('(').next().unwrap().trim();
            rust_cmds.push(name.to_string());
        }
    }
    assert_eq!(
        rust_cmds.len(),
        11,
        "unexpected command list: {rust_cmds:?}"
    );
    for cmd in &rust_cmds {
        let needle = format!("crateApi{}", snake_to_pascal(cmd));
        assert!(
            api_dart.contains(&needle),
            "app/lib/bridge/api.dart missing binding {needle} for {cmd}"
        );
    }
    assert!(
        api_dart.contains("final PlatformInt64? marks;"),
        "app/lib/bridge/api.dart QuestionDetailDto.marks must be nullable (Option<i64>)"
    );
}
