//! T2 quality-gate integration tests:
//! 1. Cross-language Rust <-> Python parity for all 1,680 official answers
//!    and all `neg_marks` / `gradeable` / `deprecated_2027` invariants in
//!    `content_repo/manifest.json`.
//! 2. Full 3,406-question `content.db` ingestion (+ all 3,871 raw WebP assets
//!    when `gate-pyq/` is present), Porter FTS5 verification across all 11
//!    active domains, and a 200-attempt mixed MCQ/MSQ/NAT sprint simulation
//!    against the read-only attached `content.db`.

use gate_domain::{
    AnswerSpec, ConfidenceLevel, QuestionType, SyncEventPayload, is_mta, parse_official_answer,
};
use gate_storage::{CONTENT_SCHEMA_VERSION, StorageEngine};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("grater_t2_{name}_{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct SyllabusNode {
    id: String,
    domain: String,
    title: String,
    weight: f64,
    mins: i64,
    prereqs: Vec<String>,
    deprecated: bool,
}

fn parse_syllabus_yaml(path: &Path) -> Vec<SyllabusNode> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut nodes = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("- {") else {
            continue;
        };
        let inner = rest.trim_end().trim_end_matches('}');
        let (mut id, mut domain, mut title, mut weight, mut mins, mut deprecated) = (
            String::new(),
            String::new(),
            String::new(),
            0.0f64,
            45i64,
            false,
        );
        let mut prereqs = Vec::new();
        let mut idx = 0usize;
        while idx < inner.len() {
            let chunk = inner[idx..].trim_start();
            let Some(colon) = chunk.find(':') else {
                break;
            };
            let key = chunk[..colon].trim();
            let after = chunk[colon + 1..].trim_start();
            let (val, consumed) = if after.starts_with('[') {
                let end = after.find(']').unwrap();
                (&after[1..end], chunk.len() - after.len() + end + 1)
            } else if let Some(unquoted) = after.strip_prefix('"') {
                let end = unquoted.find('"').unwrap();
                (&unquoted[..end], chunk.len() - after.len() + end + 2)
            } else if let Some(comma) = after.find(',') {
                (after[..comma].trim(), chunk.len() - after.len() + comma + 1)
            } else {
                (after.trim(), chunk.len())
            };
            match key {
                "id" => id = val.to_string(),
                "domain" => domain = val.to_string(),
                "title" => title = val.to_string(),
                "weight" => weight = val.parse().unwrap(),
                "mins" => mins = val.parse().unwrap(),
                "prereqs" => {
                    prereqs = val
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                }
                "deprecated_2027" => deprecated = val == "true",
                _ => {}
            }
            idx += chunk.len() - chunk.trim_start().len() + consumed;
            if let Some(comma_off) = inner[idx..].find(',')
                && inner[idx..idx + comma_off].trim().is_empty()
            {
                idx += comma_off + 1;
            }
        }
        if !id.is_empty() {
            nodes.push(SyllabusNode {
                id,
                domain,
                title,
                weight,
                mins,
                prereqs,
                deprecated,
            });
        }
    }
    nodes
}

fn parse_md_bodies(md: &str) -> (&str, &str) {
    let (_, after_fm) = md.split_once("\n---\n\n### Prompt\n\n").unwrap();
    after_fm.split_once("\n\n### Solution\n\n").unwrap()
}

fn load_manifest() -> (PathBuf, Value) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raw = std::fs::read_to_string(root.join("content_repo/manifest.json")).unwrap();
    (root, serde_json::from_str(&raw).unwrap())
}

#[test]
fn t2_manifest_python_rust_answer_parity() {
    let (_, manifest) = load_manifest();
    let qs = manifest["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 3406);

    let (mut checked_answers, mut mta_count, mut gradeable_count, mut neg_mcq_count) =
        (0usize, 0usize, 0usize, 0usize);
    for q in qs {
        let qid = q["id"].as_str().unwrap();
        let q_type_str = q["q_type"].as_str().unwrap();
        let gradeable = q["gradeable"].as_bool().unwrap();
        let deprecated = q["deprecated_2027"].as_bool().unwrap();
        let neg_marks = q["neg_marks"].as_f64().unwrap();
        let answer_source = q["answer_source"].as_str().unwrap();
        assert!(neg_marks <= 0.0, "{qid}: positive neg_marks {neg_marks}");

        if gradeable {
            gradeable_count += 1;
            assert_eq!(answer_source, "OFFICIAL", "{qid}");
            assert!(!deprecated, "{qid}");
            let marks = q["marks"].as_i64().unwrap();
            assert!(marks == 1 || marks == 2, "{qid}");
            if q_type_str == "MCQ" {
                let expected = -(marks as f64) / 3.0;
                assert!(
                    (neg_marks - expected).abs() < 1e-9,
                    "{qid}: neg_marks {neg_marks} != {expected}"
                );
                neg_mcq_count += 1;
            } else {
                assert_eq!(neg_marks, 0.0, "{qid}");
            }
        } else {
            assert_eq!(neg_marks, 0.0, "{qid}");
        }

        let Some(raw_ans) = q["answer_raw"].as_str() else {
            assert!(q["answer"].is_null(), "{qid}");
            continue;
        };
        if is_mta(raw_ans) {
            mta_count += 1;
            assert!(q["answer"].is_null(), "{qid}: MTA must have null answer");
            assert!(!gradeable, "{qid}: MTA must not be gradeable");
            continue;
        }
        let qt = match q_type_str {
            "MCQ" => QuestionType::Mcq,
            "MSQ" => QuestionType::Msq,
            "NAT" => QuestionType::Nat,
            other => panic!("{qid}: unexpected official q_type {other}"),
        };
        let rust_spec = parse_official_answer(qt, raw_ans)
            .unwrap_or_else(|e| panic!("{qid}: Rust parser failed on {raw_ans:?}: {e}"));
        let py_spec: AnswerSpec = serde_json::from_value(q["answer"].clone())
            .unwrap_or_else(|e| panic!("{qid}: Python answer JSON mismatch: {e}"));
        assert_eq!(rust_spec, py_spec, "{qid}: Rust vs Python AnswerSpec drift");
        checked_answers += 1;
    }

    assert_eq!(checked_answers, 1680);
    assert_eq!(mta_count, 10);
    assert_eq!(gradeable_count, 1505);
    assert_eq!(neg_mcq_count, 931);
    println!(
        "[t2_manifest_python_rust_answer_parity] checked={checked_answers} mta={mta_count} gradeable={gradeable_count} neg_mcqs={neg_mcq_count}"
    );
}

#[test]
fn t2_full_corpus_content_db_and_sprint_simulation() {
    let (root, manifest) = load_manifest();
    let nodes = parse_syllabus_yaml(&root.join("content_repo/syllabus.yaml"));
    assert_eq!(nodes.len(), 56);
    let node_domain: HashMap<&str, &str> = nodes
        .iter()
        .map(|n| (n.id.as_str(), n.domain.as_str()))
        .collect();

    let dir = TempDirGuard::new("full_corpus");
    let tmp_content = dir.path().join("content.db.tmp");
    let content_db = dir.path().join("content.db");
    let user_db = dir.path().join("user_state.db");
    let crop_dir = root.join("gate-pyq/site-assets/q");
    let has_crops = crop_dir.is_dir();

    let t_build = Instant::now();
    let (mut raw_webp_bytes, mut total_ref_bytes, mut loaded_assets) = (0u64, 0u64, 0usize);
    {
        let conn: Connection = StorageEngine::create_content_db(&tmp_content).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        tx.execute(
            "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
             VALUES ('t2-sim', ?1, '2027.1', 1766000000000)",
            params![CONTENT_SCHEMA_VERSION],
        )
        .unwrap();
        for n in &nodes {
            tx.execute(
                "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    n.id,
                    n.domain,
                    n.title,
                    n.weight,
                    n.mins,
                    i64::from(n.deprecated)
                ],
            )
            .unwrap();
        }
        for n in &nodes {
            for p in &n.prereqs {
                tx.execute(
                    "INSERT INTO topic_prereqs (topic_id, prereq_id, strength) VALUES (?1, ?2, 1.0)",
                    params![n.id, p],
                )
                .unwrap();
            }
        }

        let assets_obj = manifest["assets"].as_object().unwrap();
        if has_crops {
            for (sha, meta) in assets_obj {
                let file = meta["file"].as_str().unwrap();
                let bytes = std::fs::read(crop_dir.join(file)).unwrap();
                assert!(bytes.len() >= 12);
                assert_eq!(&bytes[..4], b"RIFF", "{file}");
                assert_eq!(&bytes[8..12], b"WEBP", "{file}");
                raw_webp_bytes += bytes.len() as u64;
                tx.execute(
                    "INSERT INTO assets (asset_id, mime_type, encoding, data)
                     VALUES (?1, 'image/webp', 'raw', ?2)",
                    params![sha, bytes],
                )
                .unwrap();
                loaded_assets += 1;
            }
        }

        let qs = manifest["questions"].as_array().unwrap();
        for q in qs {
            let id = q["id"].as_str().unwrap();
            let topic_id = q["topic_id"].as_str().unwrap();
            let q_type = q["q_type"].as_str().unwrap();
            let marks = q["marks"].as_i64();
            let neg_marks = q["neg_marks"].as_f64().unwrap();
            let expected_secs = q["expected_secs"].as_i64().unwrap();
            let difficulty = q["difficulty"].as_i64().unwrap();
            let gradeable = i64::from(q["gradeable"].as_bool().unwrap());
            let source_label = q["source_label"].as_str().unwrap();
            let year = q["year"].as_i64().unwrap();
            let deprecated = i64::from(q["deprecated_2027"].as_bool().unwrap());
            let answer_source = q["answer_source"].as_str().unwrap();
            let disc_ids = serde_json::to_string(&q["discrepancy_ids"]).unwrap();
            let answer_json = if q["answer"].is_null() {
                None
            } else {
                Some(serde_json::to_string(&q["answer"]).unwrap())
            };
            let title = q["search_title"].as_str().unwrap();
            let md_path = root
                .join("content_repo")
                .join(q["md_path"].as_str().unwrap());
            let md = std::fs::read_to_string(&md_path).unwrap();
            let (prompt, solution) = parse_md_bodies(&md);

            for sha in q["crops"].as_array().unwrap() {
                total_ref_bytes += assets_obj[sha.as_str().unwrap()]["bytes"].as_u64().unwrap();
            }

            let prompt_ast = serde_json::to_string(&q["crops"]).unwrap();
            let search_text = format!("{title}\n{prompt}\n{solution}");
            tx.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    discrepancy_ids, prompt_ast, answer_json, solution_ast, search_text
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'[]',?16)",
                params![
                    id,
                    topic_id,
                    q_type,
                    marks,
                    neg_marks,
                    expected_secs,
                    difficulty,
                    gradeable,
                    source_label,
                    year,
                    deprecated,
                    answer_source,
                    disc_ids,
                    prompt_ast,
                    answer_json,
                    search_text,
                ],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
                 VALUES ('question', ?1, ?2, ?3, ?4)",
                params![id, topic_id, title, search_text],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    StorageEngine::finalize_content_db_atomic(&tmp_content, &content_db).unwrap();
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = std::fs::metadata(&content_db).unwrap().len();

    let mut engine = StorageEngine::open(&user_db, &content_db, "t2_sim".into()).unwrap();
    let content_integrity: String = engine
        .conn
        .query_row("PRAGMA content.integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(content_integrity, "ok");
    let fk_errs: usize = engine
        .conn
        .prepare("PRAGMA content.foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count();
    assert_eq!(fk_errs, 0);

    let total_q: i64 = engine
        .conn
        .query_row("SELECT COUNT(*) FROM content.questions", [], |r| r.get(0))
        .unwrap();
    let gradeable_q: i64 = engine
        .conn
        .query_row(
            "SELECT COUNT(*) FROM content.questions WHERE gradeable = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let gradeable_2020: i64 = engine
        .conn
        .query_row(
            "SELECT COUNT(*) FROM content.questions WHERE gradeable = 1 AND year >= 2020",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let deprecated_q: i64 = engine
        .conn
        .query_row(
            "SELECT COUNT(*) FROM content.questions WHERE deprecated_2027 = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total_q, 3406);
    assert_eq!(gradeable_q, 1505);
    assert_eq!(gradeable_2020, 664);
    assert_eq!(deprecated_q, 165);

    // Confirm FTS5 returns hits across all 11 active domains.
    let mut domains_hit: HashSet<&str> = HashSet::new();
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
        let tids: Vec<String> = engine
            .conn
            .prepare("SELECT DISTINCT topic_id FROM content.search_fts WHERE search_fts MATCH ?1")
            .unwrap()
            .query_map(params![term], |r| r.get(0))
            .unwrap()
            .map(|x| x.unwrap())
            .collect();
        assert!(!tids.is_empty(), "zero FTS5 hits for {term}");
        for tid in tids {
            if let Some(&dom) = node_domain.get(tid.as_str()) {
                domains_hit.insert(dom);
            }
        }
    }
    assert_eq!(
        domains_hit.len(),
        11,
        "expected all 11 domains hit: {domains_hit:?}"
    );

    // Simulate a 200-attempt mixed MCQ/MSQ/NAT sprint using real content.db rows & neg_marks.
    let sprint_rows: Vec<(String, String, String, i64, f64, i64)> = engine
        .conn
        .prepare(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs
             FROM content.questions
             WHERE gradeable = 1 AND year >= 2020
             ORDER BY q_type, id
             LIMIT 200",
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
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    assert_eq!(sprint_rows.len(), 200);

    let mut expected_bleed = 0.0f64;
    let mut expected_fm = 0usize;
    let base_ts = 1_766_000_000_000_i64;
    for (idx, (id, topic_id, q_type_str, marks, neg_marks, expected_secs)) in
        sprint_rows.iter().enumerate()
    {
        let qt = match q_type_str.as_str() {
            "MCQ" => QuestionType::Mcq,
            "MSQ" => QuestionType::Msq,
            "NAT" => QuestionType::Nat,
            other => panic!("unexpected sprint q_type {other}"),
        };
        let is_correct = idx % 3 == 0;
        let confidence = if idx % 4 == 0 {
            ConfidenceLevel::Sure
        } else if idx % 2 == 0 {
            ConfidenceLevel::Fifty
        } else {
            ConfidenceLevel::Guess
        };
        let score_delta = if is_correct {
            *marks as f64
        } else {
            *neg_marks
        };
        if !is_correct {
            expected_bleed += *neg_marks;
            assert!(score_delta <= 0.0);
            if qt != QuestionType::Mcq {
                assert_eq!(score_delta, 0.0);
            }
            if confidence == ConfidenceLevel::Sure {
                expected_fm += 1;
            }
        }
        let payload = SyncEventPayload::Attempt {
            attempt_id: format!("t2_att_{idx:03}"),
            session_id: Some("t2_sprint".into()),
            item_id: id.clone(),
            topic_id: topic_id.clone(),
            q_type: qt,
            marks: *marks as u8,
            score_delta,
            is_correct,
            is_skipped: false,
            elapsed_ms: (*expected_secs as u64) * 800,
            expected_ms: (*expected_secs as u64) * 1000,
            confidence,
            fsrs_rating: if is_correct { 3 } else { 1 },
            prev_state: None,
            elapsed_days_f32: 0.0,
            new_stability: if is_correct { 5.0 } else { 1.0 },
            new_stability_fast: if is_correct { 3.5 } else { 0.8 },
            new_difficulty: 5.0,
            next_due_ms: base_ts + 86_400_000,
        };
        engine
            .record_event(base_ts + idx as i64 * 1000, &payload)
            .unwrap();
    }

    let (actual_bleed, actual_fm): (f64, i64) = engine
        .conn
        .query_row(
            "SELECT
                (SELECT COALESCE(SUM(score_delta), 0.0) FROM attempts WHERE is_correct = 0),
                (SELECT COUNT(*) FROM fsrs_states WHERE false_mastery_flag = 1)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!((actual_bleed - expected_bleed).abs() < 1e-6);
    assert!(
        actual_bleed < 0.0,
        "expected negative MCQ bleed, got {actual_bleed}"
    );
    assert_eq!(actual_fm as usize, expected_fm);

    let t_replay = Instant::now();
    assert_eq!(engine.replay_all_events().unwrap(), 200);
    let replay_ms = t_replay.elapsed().as_secs_f64() * 1000.0;
    let user_integrity: String = engine
        .conn
        .query_row("PRAGMA main.integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(user_integrity, "ok");

    let dedup_saved_mb = total_ref_bytes.saturating_sub(raw_webp_bytes) as f64 / (1024.0 * 1024.0);
    println!(
        "[t2_full_corpus_content_db_and_sprint_simulation] build_ms={build_ms:.1} db_mb={:.1} assets={loaded_assets} dedup_saved_mb={dedup_saved_mb:.1} domains_hit={} sprint_bleed={actual_bleed:.2} false_mastery={actual_fm} replay_ms={replay_ms:.1}",
        db_bytes as f64 / (1024.0 * 1024.0),
        domains_hit.len(),
    );
}
