//! T3 integration tests, negative validation matrix, determinism check, and
//! full-corpus `out/content.db` lazy-fetch + sprint simulation.

use gate_domain::{ConfidenceLevel, MS_PER_DAY_MS, QuestionType, SyncEventPayload};
use gate_pack::build_pack_with_gate_pyq;
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, compiled_content_db, repo_root};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn sha256_file(path: &Path) -> String {
    sha256_hex(&std::fs::read(path).unwrap())
}

struct Fixture {
    _dir: TempDirGuard,
    repo: PathBuf,
    gate_pyq: PathBuf,
    out_db: PathBuf,
    webp1: Vec<u8>,
    webp2: Vec<u8>,
}

fn make_fixture(name: &str, with_repeats: bool) -> Fixture {
    let dir = TempDirGuard::new(name);
    let repo = dir.path().join("content_repo");
    let gate_pyq = dir.path().join("gate-pyq");
    let out_db = dir.path().join("out/content.db");
    std::fs::create_dir_all(repo.join("questions")).unwrap();
    std::fs::create_dir_all(gate_pyq.join("data")).unwrap();
    std::fs::create_dir_all(gate_pyq.join("site-assets/q")).unwrap();

    let syllabus = r#"version: "2027.1"
paper: "CS"
topics:
  - { id: coa.cache_mem, domain: coa, title: "Cache", weight: 60.0, mins: 60, prereqs: [] }
  - { id: os.deadlock, domain: os, title: "Deadlock", weight: 40.0, mins: 35, prereqs: [coa.cache_mem] }
  - { id: cn.legacy_proto, domain: cn, title: "Legacy", weight: 0.0, mins: 15, prereqs: [], deprecated_2027: true }
"#;
    let aliases = "subject_defaults:\n  02-coa: coa.cache_mem\ntopic_overrides:\n  02-coa/cache: coa.cache_mem\n";
    std::fs::write(repo.join("syllabus.yaml"), syllabus).unwrap();
    std::fs::write(repo.join("topic_aliases.yaml"), aliases).unwrap();
    std::fs::write(gate_pyq.join("data/questions.json"), "[]").unwrap();
    std::fs::write(gate_pyq.join("data/syllabus.json"), "{}").unwrap();
    std::fs::write(gate_pyq.join("data/topics.json"), "{}").unwrap();
    std::fs::write(gate_pyq.join("site-assets/q/manifest.json"), "{}").unwrap();
    if with_repeats {
        std::fs::write(gate_pyq.join("data/repeats.json"), r#"{"pairs":[]}"#).unwrap();
    }

    let webp1 = b"RIFF\x10\x00\x00\x00WEBPAAAA11112222".to_vec();
    let webp2 = b"RIFF\x10\x00\x00\x00WEBPBBBB33334444".to_vec();
    let sha1 = sha256_hex(&webp1);
    let sha2 = sha256_hex(&webp2);
    std::fs::write(gate_pyq.join("site-assets/q/q1-1.webp"), &webp1).unwrap();
    std::fs::write(gate_pyq.join("site-assets/q/q1-2.webp"), &webp2).unwrap();

    let md_mcq = "---\nid: CS-2025-S1-Q1\n---\n\n### Prompt\n\nCache hit rate prompt.\n\n### Solution\n\n1. Step one with **bold** k<n.\n\n2. Step two.\n   - Nested detail.\n\n```c\nint x = 1;\n```\n";
    let md_msq = "---\nid: CS-2025-S1-Q2\n---\n\n### Prompt\n\nDeadlock conditions.\n\n### Solution\n\nMutual exclusion and *hold and wait*.\n";
    let md_nat = "---\nid: CS-2025-S1-Q3\n---\n\n### Prompt\n\nCompute latency.\n\n### Solution\n\nAnswer is 13.3 or 13.5.\n";
    std::fs::write(repo.join("questions/CS-2025-S1-Q1.md"), md_mcq).unwrap();
    std::fs::write(repo.join("questions/CS-2025-S1-Q2.md"), md_msq).unwrap();
    std::fs::write(repo.join("questions/CS-2025-S1-Q3.md"), md_nat).unwrap();

    let repeats_hash: Value = if with_repeats {
        json!(sha256_file(&gate_pyq.join("data/repeats.json")))
    } else {
        Value::Null
    };
    let manifest = json!({
        "schema_ver": 1,
        "source": {
            "questions_sha256": sha256_file(&gate_pyq.join("data/questions.json")),
            "syllabus_sha256": sha256_file(&gate_pyq.join("data/syllabus.json")),
            "topics_sha256": sha256_file(&gate_pyq.join("data/topics.json")),
            "crop_manifest_sha256": sha256_file(&gate_pyq.join("site-assets/q/manifest.json")),
            "repeats_sha256": repeats_hash,
            "syllabus_yaml_sha256": sha256_file(&repo.join("syllabus.yaml")),
            "topic_aliases_sha256": sha256_file(&repo.join("topic_aliases.yaml")),
        },
        "counts": {
            "questions": 3,
            "deprecated_2027": 0,
            "gradeable": 3,
            "assets_unique": 2,
        },
        "assets": {
            sha1.clone(): { "file": "q1-1.webp", "mime_type": "image/webp", "encoding": "raw", "bytes": webp1.len() },
            sha2.clone(): { "file": "q1-2.webp", "mime_type": "image/webp", "encoding": "zstd", "bytes": webp2.len() },
        },
        "questions": [
            {
                "id": "CS-2025-S1-Q1",
                "topic_id": "coa.cache_mem",
                "q_type": "MCQ",
                "marks": 2,
                "neg_marks": -2.0 / 3.0,
                "expected_secs": 165,
                "difficulty": 3,
                "gradeable": true,
                "source_label": "GATE CS-2025-S1 Q1",
                "year": 2025,
                "deprecated_2027": false,
                "answer_source": "OFFICIAL",
                "discrepancy_ids": [],
                "answer_raw": "B",
                "answer": { "mode": "mcq", "alternatives": [1] },
                "crops": [sha1.clone(), sha2],
                "search_title": "Cache hit rate",
                "md_path": "questions/CS-2025-S1-Q1.md",
            },
            {
                "id": "CS-2025-S1-Q2",
                "topic_id": "os.deadlock",
                "q_type": "MSQ",
                "marks": 1,
                "neg_marks": 0.0,
                "expected_secs": 90,
                "difficulty": 2,
                "gradeable": true,
                "source_label": "GATE CS-2025-S1 Q2",
                "year": 2025,
                "deprecated_2027": false,
                "answer_source": "OFFICIAL",
                "discrepancy_ids": [],
                "answer_raw": "A; C",
                "answer": { "mode": "msq", "alternatives": [5] },
                "crops": [sha1.clone()],
                "search_title": "Deadlock conditions",
                "md_path": "questions/CS-2025-S1-Q2.md",
            },
            {
                "id": "CS-2025-S1-Q3",
                "topic_id": "coa.cache_mem",
                "q_type": "NAT",
                "marks": 1,
                "neg_marks": 0.0,
                "expected_secs": 90,
                "difficulty": 4,
                "gradeable": true,
                "source_label": "GATE CS-2025-S1 Q3",
                "year": 2025,
                "deprecated_2027": false,
                "answer_source": "OFFICIAL",
                "discrepancy_ids": [],
                "answer_raw": "13.3 to 13.3 OR 13.5 to 13.5",
                "answer": { "mode": "nat", "ranges": [[13.3, 13.3], [13.5, 13.5]] },
                "crops": [sha1],
                "search_title": "Latency NAT",
                "md_path": "questions/CS-2025-S1-Q3.md",
            },
        ],
    });
    std::fs::write(
        repo.join("manifest.json"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    Fixture {
        _dir: dir,
        repo,
        gate_pyq,
        out_db,
        webp1,
        webp2,
    }
}

fn rewrite_manifest(fixture: &Fixture, mut edit: impl FnMut(&mut Value)) {
    let p = fixture.repo.join("manifest.json");
    let mut val: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    edit(&mut val);
    std::fs::write(&p, serde_json::to_string(&val).unwrap()).unwrap();
}

fn update_syllabus_hash(fixture: &Fixture) {
    let hash = sha256_file(&fixture.repo.join("syllabus.yaml"));
    rewrite_manifest(fixture, |m| {
        m["source"]["syllabus_yaml_sha256"] = json!(hash);
    });
}

fn assert_no_tmp_files(out_db: &Path) {
    let Some(parent) = out_db.parent() else {
        return;
    };
    if !parent.is_dir() {
        return;
    }
    let tmps: Vec<_> = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(tmps.is_empty(), "leaked temp files: {tmps:?}");
}

fn dump_questions(db: &Path) -> Vec<(String, String, String, String)> {
    let conn = Connection::open(db).unwrap();
    conn.prepare("SELECT id, prompt_ast, answer_json, solution_ast FROM questions ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|x| x.unwrap())
        .collect()
}

#[test]
fn fixture_build_roundtrip_determinism_and_readonly_attach() {
    let f1 = make_fixture("happy_no_repeats", false);
    let report1 = build_pack_with_gate_pyq(&f1.repo, &f1.gate_pyq, &f1.out_db).unwrap();
    assert_no_tmp_files(&f1.out_db);
    assert_eq!(report1.questions, 3);
    assert_eq!(report1.assets, 2);

    let out2 = f1._dir.path().join("out2/content.db");
    let report2 = build_pack_with_gate_pyq(&f1.repo, &f1.gate_pyq, &out2).unwrap();
    assert_eq!(report1.topics, report2.topics);
    assert_eq!(report1.questions, report2.questions);
    assert_eq!(dump_questions(&f1.out_db), dump_questions(&out2));

    let pm: Value = serde_json::from_str(
        &std::fs::read_to_string(f1.out_db.with_file_name("pack_manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(pm["db_sha256"].as_str().unwrap(), sha256_file(&f1.out_db));

    let user_db = f1.out_db.with_file_name("user.db");
    let eng = StorageEngine::open(&user_db, &f1.out_db, "dev".into()).unwrap();

    // Verify raw + zstd asset round-trip via assets.bin offsets.
    let assets_bin = f1.out_db.with_file_name("assets.bin");
    let assets_bytes = std::fs::read(&assets_bin).unwrap();
    assert_eq!(
        pm["assets_bin_bytes"].as_u64().unwrap(),
        assets_bytes.len() as u64
    );
    assert_eq!(
        pm["assets_bin_sha256"].as_str().unwrap(),
        sha256_file(&assets_bin)
    );
    let sha1 = sha256_hex(&f1.webp1);
    let sha2 = sha256_hex(&f1.webp2);
    let (enc1, off1, len1): (String, i64, i64) = eng
        .conn
        .query_row(
            "SELECT encoding, byte_offset, byte_len FROM content.assets WHERE asset_id=?1",
            params![sha1],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(enc1, "raw");
    assert_eq!(
        &assets_bytes[off1 as usize..(off1 + len1) as usize],
        f1.webp1.as_slice()
    );

    let (enc2, off2, len2): (String, i64, i64) = eng
        .conn
        .query_row(
            "SELECT encoding, byte_offset, byte_len FROM content.assets WHERE asset_id=?1",
            params![sha2],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let data2 = &assets_bytes[off2 as usize..(off2 + len2) as usize];
    assert_eq!(enc2, "zstd");
    assert_eq!(&data2[..4], &[0x28, 0xb5, 0x2f, 0xfd]);
    assert_eq!(zstd::decode_all(data2).unwrap(), f1.webp2);

    // Verify AST quality: zero empty bullet items, nested child preserved, coalesced text.
    let sol_ast: Value = serde_json::from_str(
        &eng.conn
            .query_row(
                "SELECT solution_ast FROM content.questions WHERE id='CS-2025-S1-Q1'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap(),
    )
    .unwrap();
    let sol_str = sol_ast.to_string();
    assert!(
        sol_str.contains("Nested detail."),
        "missing nested list item"
    );
    assert!(sol_str.contains("k<n."), "text not coalesced");
    assert!(sol_str.contains("\"code_block\""), "missing code block");
    for block in sol_ast.as_array().unwrap() {
        if block["t"] == "bullet_list" {
            for item in block["items"].as_array().unwrap() {
                assert!(!item.as_array().unwrap().is_empty());
            }
        }
    }

    let hit: String = eng
        .conn
        .query_row(
            "SELECT entity_id FROM content.search_fts WHERE search_fts MATCH 'deadlock'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hit, "CS-2025-S1-Q2");
}

#[test]
fn rejects_invalid_inputs_and_leaves_no_tmp_files() {
    // 1. Cyclic DAG
    {
        let f = make_fixture("cyclic", true);
        std::fs::write(
            f.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: a, domain: coa, weight: 50.0, mins: 10, prereqs: [b] }\n  - { id: b, domain: os, weight: 50.0, mins: 10, prereqs: [a] }\n",
        )
        .unwrap();
        update_syllabus_hash(&f);
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 2. Duplicate topic id
    {
        let f = make_fixture("dup_id", true);
        std::fs::write(
            f.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: a, domain: coa, weight: 50.0, mins: 10, prereqs: [] }\n  - { id: a, domain: os, weight: 50.0, mins: 10, prereqs: [] }\n",
        )
        .unwrap();
        update_syllabus_hash(&f);
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 3. Unknown prereq
    {
        let f = make_fixture("bad_prereq", true);
        std::fs::write(
            f.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: a, domain: coa, weight: 100.0, mins: 10, prereqs: [missing] }\n",
        )
        .unwrap();
        update_syllabus_hash(&f);
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 4. Bad active weight sum
    {
        let f = make_fixture("bad_weight", true);
        std::fs::write(
            f.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: coa.cache_mem, domain: coa, weight: 50.0, mins: 10, prereqs: [] }\n",
        )
        .unwrap();
        update_syllabus_hash(&f);
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 5. Negative weight and nonzero weight on deprecated topic
    {
        let f = make_fixture("neg_weight", true);
        std::fs::write(
            f.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: coa.cache_mem, domain: coa, weight: 110.0, mins: 10, prereqs: [] }\n  - { id: os.deadlock, domain: os, weight: -10.0, mins: 10, prereqs: [] }\n",
        )
        .unwrap();
        update_syllabus_hash(&f);
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);

        let f2 = make_fixture("dep_weight", true);
        std::fs::write(
            f2.repo.join("syllabus.yaml"),
            "version: \"2027.1\"\npaper: \"CS\"\ntopics:\n  - { id: coa.cache_mem, domain: coa, weight: 100.0, mins: 10, prereqs: [] }\n  - { id: cn.legacy_proto, domain: cn, weight: 2.0, mins: 10, prereqs: [], deprecated_2027: true }\n",
        )
        .unwrap();
        update_syllabus_hash(&f2);
        assert!(build_pack_with_gate_pyq(&f2.repo, &f2.gate_pyq, &f2.out_db).is_err());
        assert_no_tmp_files(&f2.out_db);
    }
    // 6. Stale source hash
    {
        let f = make_fixture("stale_src", true);
        std::fs::write(f.gate_pyq.join("data/repeats.json"), r#"{"pairs":[1]}"#).unwrap();
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 7. Corrupt WebP magic header & SHA-256 mismatch
    {
        let f = make_fixture("bad_webp", true);
        let bad_bytes = b"NOT_A_WEBP_FILE_1234".to_vec();
        let bad_sha = sha256_hex(&bad_bytes);
        let old_sha = sha256_hex(&f.webp1);
        std::fs::write(f.gate_pyq.join("site-assets/q/q1-1.webp"), &bad_bytes).unwrap();
        rewrite_manifest(&f, |m| {
            let meta = m["assets"]
                .as_object_mut()
                .unwrap()
                .remove(&old_sha)
                .unwrap();
            let mut meta = meta;
            meta["bytes"] = json!(bad_bytes.len());
            m["assets"]
                .as_object_mut()
                .unwrap()
                .insert(bad_sha.clone(), meta);
            m["questions"][0]["crops"][0] = json!(bad_sha);
        });
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);

        let f2 = make_fixture("bad_sha", true);
        std::fs::write(f2.gate_pyq.join("site-assets/q/q1-1.webp"), &f2.webp2).unwrap();
        assert!(build_pack_with_gate_pyq(&f2.repo, &f2.gate_pyq, &f2.out_db).is_err());
        assert_no_tmp_files(&f2.out_db);
    }
    // 8. Unresolved crop ref
    {
        let f = make_fixture("bad_crop_ref", true);
        rewrite_manifest(&f, |m| {
            m["questions"][0]["crops"][0] = json!("deadbeef");
        });
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
    // 9. AnswerSpec parity mismatch on BOTH gradeable and non-gradeable official keys
    {
        let f = make_fixture("parity_gradeable", true);
        rewrite_manifest(&f, |m| {
            m["questions"][0]["answer"] = json!({"mode": "mcq", "alternatives": [0]});
        });
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);

        let f2 = make_fixture("parity_discrepancy", true);
        rewrite_manifest(&f2, |m| {
            m["counts"]["gradeable"] = json!(2);
            m["questions"][0]["gradeable"] = json!(false);
            m["questions"][0]["answer_source"] = json!("DISCREPANCY");
            m["questions"][0]["neg_marks"] = json!(0.0);
            m["questions"][0]["answer"] = json!({"mode": "mcq", "alternatives": [0]});
        });
        assert!(build_pack_with_gate_pyq(&f2.repo, &f2.gate_pyq, &f2.out_db).is_err());
        assert_no_tmp_files(&f2.out_db);
    }
    // 10. Positive neg_marks & invalid encoding
    {
        let f = make_fixture("pos_neg", true);
        rewrite_manifest(&f, |m| {
            m["questions"][0]["neg_marks"] = json!(0.5);
        });
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);

        let f2 = make_fixture("bad_enc", true);
        let sha1 = sha256_hex(&f2.webp1);
        rewrite_manifest(&f2, |m| {
            m["assets"][&sha1]["encoding"] = json!("gzip");
        });
        assert!(build_pack_with_gate_pyq(&f2.repo, &f2.gate_pyq, &f2.out_db).is_err());
        assert_no_tmp_files(&f2.out_db);
    }
    // 11. Missing ### Solution
    {
        let f = make_fixture("no_solution", true);
        std::fs::write(
            f.repo.join("questions/CS-2025-S1-Q1.md"),
            "---\nid: CS-2025-S1-Q1\n---\n\n### Prompt\n\nOops.\n",
        )
        .unwrap();
        assert!(build_pack_with_gate_pyq(&f.repo, &f.gate_pyq, &f.out_db).is_err());
        assert_no_tmp_files(&f.out_db);
    }
}

#[test]
fn full_corpus_out_db_simulation() {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let Some(out_db) = compiled_content_db(&root) else {
        println!("[full_corpus_out_db_simulation] skipped (compiled pack absent)");
        return;
    };

    let dir = TempDirGuard::new("out_sim");
    let user_db = dir.path().join("user_state.db");
    let mut eng = StorageEngine::open(&user_db, &out_db, "t3_sim".into()).unwrap();

    let integrity: String = eng
        .conn
        .query_row("PRAGMA content.integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let fk_errs: usize = eng
        .conn
        .prepare("PRAGMA content.foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count();
    assert_eq!(fk_errs, 0);

    // Zero empty bullet_list items and zero empty ASTs across all 3,406 questions.
    let mut empty_list_items = 0usize;
    let rows: Vec<(String, String, String)> = eng
        .conn
        .prepare("SELECT id, prompt_ast, solution_ast FROM content.questions")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    assert_eq!(rows.len(), 3406);
    for (qid, p_raw, s_raw) in &rows {
        let p: Value = serde_json::from_str(p_raw).unwrap();
        let s: Value = serde_json::from_str(s_raw).unwrap();
        assert!(!p.as_array().unwrap().is_empty(), "{qid}: empty prompt_ast");
        assert!(
            !s.as_array().unwrap().is_empty(),
            "{qid}: empty solution_ast"
        );
        for b in s.as_array().unwrap() {
            if b["t"] == "bullet_list" {
                for item in b["items"].as_array().unwrap() {
                    if item.as_array().unwrap().is_empty() {
                        empty_list_items += 1;
                    }
                }
            }
        }
    }
    assert_eq!(empty_list_items, 0, "found empty bullet_list items");

    // 11-domain FTS5 smoke check.
    let mut domains_hit = HashSet::new();
    for term in [
        "probability",
        "eigenvalue",
        "boolean",
        "cache",
        "pointer",
        "sorting",
        "automata",
        "parser",
        "deadlock",
        "normalization",
        "tcp",
    ] {
        let doms: Vec<String> = eng
            .conn
            .prepare(
                "SELECT DISTINCT t.domain
                 FROM content.search_fts f
                 JOIN content.topics t ON t.id = f.topic_id
                 WHERE f.search_fts MATCH ?1",
            )
            .unwrap()
            .query_map(params![term], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        assert!(!doms.is_empty(), "zero hits for {term}");
        domains_hit.extend(doms);
    }
    assert_eq!(domains_hit.len(), 11);

    // Lazy single-question AST + single-WebP fetch latency across 100 gradeable questions.
    let sample_q: Vec<(String, String, String, i64, f64, i64, String)> = eng
        .conn
        .prepare(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs, prompt_ast
             FROM content.questions
             WHERE gradeable = 1 AND year >= 2020
             ORDER BY q_type, id
             LIMIT 100",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    assert_eq!(sample_q.len(), 100);

    let assets_bin = out_db.with_file_name("assets.bin");
    let assets_file = std::fs::File::open(&assets_bin).unwrap();
    let mut fetch_us = Vec::with_capacity(100);
    let mut expected_bleed = 0.0f64;
    let base_ts = 1_766_000_000_000_i64;
    for (idx, (id, topic_id, q_type_str, marks, neg_marks, expected_secs, p_raw)) in
        sample_q.iter().enumerate()
    {
        let p: Value = serde_json::from_str(p_raw).unwrap();
        let asset_id = p.as_array().unwrap()[0]["asset_id"].as_str().unwrap();
        let t0 = Instant::now();
        let (_sol, _ans): (String, String) = eng
            .conn
            .query_row(
                "SELECT solution_ast, answer_json FROM content.questions WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let (off, len): (i64, i64) = eng
            .conn
            .query_row(
                "SELECT byte_offset, byte_len FROM content.assets WHERE asset_id=?1",
                params![asset_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let mut blob = vec![0u8; len as usize];
        std::os::unix::fs::FileExt::read_exact_at(&assets_file, &mut blob, off as u64).unwrap();
        fetch_us.push(t0.elapsed().as_micros());
        assert!(blob.len() >= 12 && &blob[..4] == b"RIFF" && &blob[8..12] == b"WEBP");

        let is_correct = idx % 3 == 0;
        let score_delta = if is_correct {
            *marks as f64
        } else {
            expected_bleed += *neg_marks;
            *neg_marks
        };
        let qt = match q_type_str.as_str() {
            "MCQ" => QuestionType::Mcq,
            "MSQ" => QuestionType::Msq,
            "NAT" => QuestionType::Nat,
            other => panic!("unexpected {other}"),
        };
        eng.record_event(
            base_ts + idx as i64 * 1000,
            &SyncEventPayload::Attempt {
                attempt_id: format!("t3_att_{idx:03}"),
                session_id: Some("t3_sprint".into()),
                item_id: id.clone(),
                topic_id: topic_id.clone(),
                q_type: qt,
                marks: *marks as u8,
                score_delta,
                is_correct,
                is_skipped: false,
                elapsed_ms: (*expected_secs as u64) * 750,
                expected_ms: (*expected_secs as u64) * 1000,
                confidence: ConfidenceLevel::Sure,
                fsrs_rating: if is_correct { 3 } else { 1 },
                prev_state: None,
                elapsed_days_f32: 0.0,
                new_stability: 4.0,
                new_stability_fast: 3.0,
                new_difficulty: 5.0,
                next_due_ms: base_ts + MS_PER_DAY_MS,
            },
        )
        .unwrap();
    }
    fetch_us.sort_unstable();
    let p50_ms = fetch_us[50] as f64 / 1000.0;
    let p95_ms = fetch_us[95] as f64 / 1000.0;

    let actual_bleed: f64 = eng
        .conn
        .query_row(
            "SELECT COALESCE(SUM(score_delta), 0.0) FROM attempts WHERE is_correct = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!((actual_bleed - expected_bleed).abs() < 1e-6);
    assert!(actual_bleed < 0.0);
    let t_replay = Instant::now();
    assert_eq!(eng.replay_all_events().unwrap(), 100);
    let replay_ms = t_replay.elapsed().as_secs_f64() * 1000.0;

    println!(
        "[full_corpus_out_db_simulation] db_mb={:.1} empty_list_items={empty_list_items} domains_hit={} fetch_p50_ms={p50_ms:.3} fetch_p95_ms={p95_ms:.3} sprint_bleed={actual_bleed:.2} replay_ms={replay_ms:.1}",
        std::fs::metadata(&out_db).unwrap().len() as f64 / (1024.0 * 1024.0),
        domains_hit.len(),
    );
}
