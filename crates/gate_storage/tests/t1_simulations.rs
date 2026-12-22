//! T1-stage integration simulations for `gate_domain` + `gate_storage`.
//!
//! No external crates added: uses a deterministic xorshift64 PRNG and a tiny
//! RAII temp-dir guard that respects `TMPDIR`.

use gate_domain::{
    AnswerSpec, ConfidenceLevel, ErrorCategory, MemoryStateSnapshot, QuestionType,
    SyncEventPayload, is_mta, parse_official_answer,
};
use gate_storage::StorageEngine;
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("grater_sim_{name}_{}", ulid::Ulid::new()));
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

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.gen_range(i + 1);
            slice.swap(i, j);
        }
    }
}

#[derive(Clone)]
struct RawEvent {
    event_id: String,
    device_id: &'static str,
    created_at_ms: i64,
    payload: SyncEventPayload,
}

fn insert_raw_event(engine: &mut StorageEngine, ev: &RawEvent) {
    let event_type = match ev.payload {
        SyncEventPayload::Attempt { .. } => "ATTEMPT",
        SyncEventPayload::ErrorTag { .. } => "ERROR_TAG",
        SyncEventPayload::PrefUpdated { .. } => "PREF",
    };
    let payload_json = serde_json::to_string(&ev.payload).unwrap();
    let tx = engine.conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            ev.event_id,
            ev.device_id,
            event_type,
            payload_json,
            ev.created_at_ms
        ],
    )
    .unwrap();
    StorageEngine::project_event(&tx, ev.created_at_ms, &ev.payload).unwrap();
    tx.commit().unwrap();
}

type ProjectionDump = (Vec<String>, Vec<String>, Vec<String>);

fn dump_projection(engine: &StorageEngine) -> ProjectionDump {
    let attempts = engine
        .conn
        .prepare(
            "SELECT attempt_id, item_id, topic_id, q_type, marks, score_delta, is_correct,
                    confidence, error_tag, fsrs_rating, attempted_at_ms
             FROM attempts ORDER BY attempt_id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{}|{}|{}|{:.4}|{}|{}|{:?}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();

    let fsrs = engine
        .conn
        .prepare(
            "SELECT item_id, item_scope, stability, stability_fast, difficulty,
                    due_at_ms, last_review_ms, reps, lapses, false_mastery_flag
             FROM fsrs_states ORDER BY item_id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{:.5}|{:.5}|{:.5}|{}|{}|{}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();

    let prefs = engine
        .conn
        .prepare("SELECT key, val_json FROM user_prefs ORDER BY key")
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}={}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();

    (attempts, fsrs, prefs)
}

#[derive(Debug)]
struct SyllabusNode {
    id: String,
    domain: String,
    weight: f64,
    mins: i64,
    prereqs: Vec<String>,
    deprecated: bool,
}

fn parse_syllabus_yaml(path: &Path) -> Vec<SyllabusNode> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut nodes = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("- {") else {
            continue;
        };
        let inner = rest.trim_end().trim_end_matches('}');
        let (mut id, mut domain, mut weight, mut mins, mut deprecated) =
            (String::new(), String::new(), 0.0f64, 45i64, false);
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
            if let Some(comma_off) = inner[idx..].find(',') {
                let between = inner[idx..idx + comma_off].trim();
                if between.is_empty() {
                    idx += comma_off + 1;
                }
            }
        }
        if !id.is_empty() {
            nodes.push(SyllabusNode {
                id,
                domain,
                weight,
                mins,
                prereqs,
                deprecated,
            });
        }
    }
    nodes
}

fn load_subject_defaults(path: &Path) -> HashMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut map = HashMap::new();
    let mut in_defaults = false;
    for line in text.lines() {
        if line.starts_with("subject_defaults:") {
            in_defaults = true;
            continue;
        }
        if in_defaults {
            if !line.starts_with("  ") {
                break;
            }
            if let Some((k, v)) = line.trim().split_once(':') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn populate_syllabus(conn: &Connection, nodes: &[SyllabusNode]) {
    let tx = conn.unchecked_transaction().unwrap();
    for n in nodes {
        tx.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                n.id,
                n.domain,
                n.id,
                n.weight,
                n.mins,
                i64::from(n.deprecated)
            ],
        )
        .unwrap();
    }
    for n in nodes {
        for p in &n.prereqs {
            tx.execute(
                "INSERT INTO topic_prereqs (topic_id, prereq_id, strength) VALUES (?1, ?2, 1.0)",
                params![n.id, p],
            )
            .unwrap();
        }
    }
    tx.commit().unwrap();
}

#[test]
fn sim_multidevice_sync_convergence() {
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_2027);
    let devices = ["laptop", "desktop", "phone"];
    let confidences = [
        ConfidenceLevel::Sure,
        ConfidenceLevel::Fifty,
        ConfidenceLevel::Guess,
    ];
    let error_tags = [
        ErrorCategory::ConceptGap,
        ErrorCategory::ForgotFormula,
        ErrorCategory::SillyCalc,
        ErrorCategory::Misread,
        ErrorCategory::MsqPartial,
        ErrorCategory::TimePressure,
    ];
    let pref_keys = ["exam_date", "daily_budget_mins", "default_year_min"];
    let q_types = [QuestionType::Mcq, QuestionType::Msq, QuestionType::Nat];

    let base_ts = 1_766_000_000_000_i64;
    let mut events: Vec<RawEvent> = Vec::with_capacity(1500);
    let mut unique_attempts: Vec<(String, i64, String, bool, u8)> = Vec::new();
    let mut expected_fm_items: HashSet<String> = HashSet::new();
    let mut expected_reps: HashMap<String, i64> = HashMap::new();
    let mut expected_lapses: HashMap<String, i64> = HashMap::new();

    for i in 0..1500 {
        let device_id = devices[rng.gen_range(devices.len())];
        // Intentionally introduce timestamp ties every 7th event.
        let created_at_ms = base_ts + ((i / 7) * 7 + (i % 7).min(5)) as i64 * 1_000;
        let event_id = format!("SIM{:023}", i);
        let roll = rng.gen_range(100);

        let payload = if roll < 5 && !unique_attempts.is_empty() {
            // ~5% duplicate attempt_id redelivery with a fresh event_id.
            let (ref att_id, _, ref item_id, _, _) =
                unique_attempts[rng.gen_range(unique_attempts.len())];
            SyncEventPayload::Attempt {
                attempt_id: att_id.clone(),
                session_id: None,
                item_id: item_id.clone(),
                topic_id: "coa.cache_mem".into(),
                q_type: QuestionType::Mcq,
                marks: 2,
                score_delta: 2.0,
                is_correct: true,
                is_skipped: false,
                elapsed_ms: 42_000,
                expected_ms: 120_000,
                confidence: ConfidenceLevel::Sure,
                fsrs_rating: 4,
                prev_state: None,
                elapsed_days_f32: 0.25,
                new_stability: 12.0,
                new_stability_fast: 10.0,
                new_difficulty: 3.0,
                next_due_ms: created_at_ms + 86_400_000,
            }
        } else if roll < 75 || unique_attempts.is_empty() {
            let item_num = rng.gen_range(200);
            let item_id = if item_num < 180 {
                format!("CS-2025-Q{:03}", item_num)
            } else {
                format!("gen:tpl_{:02}", item_num - 180)
            };
            let confidence = confidences[rng.gen_range(confidences.len())];
            let is_correct = rng.gen_range(100) < 55;
            let rating = if !is_correct || confidence == ConfidenceLevel::Guess {
                1u8
            } else if confidence == ConfidenceLevel::Sure {
                3u8 + rng.gen_range(2) as u8
            } else {
                2u8 + rng.gen_range(2) as u8
            };
            let marks = if rng.gen_range(2) == 0 { 1u8 } else { 2u8 };
            let q_type = q_types[rng.gen_range(q_types.len())];
            let attempt_id = format!("att_{i:04}");
            let score_delta = if is_correct {
                marks as f64
            } else if q_type == QuestionType::Mcq {
                -(marks as f64) / 3.0
            } else {
                0.0
            };

            *expected_reps.entry(item_id.clone()).or_default() += 1;
            if rating == 1 {
                *expected_lapses.entry(item_id.clone()).or_default() += 1;
            }
            if confidence == ConfidenceLevel::Sure && !is_correct {
                expected_fm_items.insert(item_id.clone());
            }
            unique_attempts.push((
                attempt_id.clone(),
                created_at_ms,
                item_id.clone(),
                confidence == ConfidenceLevel::Sure && !is_correct,
                rating,
            ));

            SyncEventPayload::Attempt {
                attempt_id,
                session_id: Some(format!("sess_{}", i / 25)),
                item_id,
                topic_id: "os.virt_mem".into(),
                q_type,
                marks,
                score_delta,
                is_correct,
                is_skipped: false,
                elapsed_ms: 15_000 + rng.gen_range(180_000) as u64,
                expected_ms: 120_000,
                confidence,
                fsrs_rating: rating,
                prev_state: Some(MemoryStateSnapshot {
                    stability: 2.5,
                    stability_fast: 1.8,
                    difficulty: 5.0,
                }),
                elapsed_days_f32: (rng.gen_range(24) as f32) / 24.0,
                new_stability: 1.0 + rng.gen_range(30) as f32,
                new_stability_fast: 0.8 + rng.gen_range(15) as f32,
                new_difficulty: 1.0 + rng.gen_range(9) as f32,
                next_due_ms: created_at_ms + (1 + rng.gen_range(14)) as i64 * 86_400_000,
            }
        } else if roll < 92 {
            let (ref att_id, _, _, _, _) = unique_attempts[rng.gen_range(unique_attempts.len())];
            SyncEventPayload::ErrorTag {
                attempt_id: att_id.clone(),
                tag: error_tags[rng.gen_range(error_tags.len())],
            }
        } else {
            let key = pref_keys[rng.gen_range(pref_keys.len())].to_string();
            let val_json = format!("\"v_{i}\"");
            SyncEventPayload::PrefUpdated { key, val_json }
        };

        events.push(RawEvent {
            event_id,
            device_id,
            created_at_ms,
            payload,
        });
    }

    let mut order_rev = events.clone();
    order_rev.reverse();
    let mut order_shuf = events.clone();
    rng.shuffle(&mut order_shuf);

    let dir = TempDirGuard::new("multidevice");
    let content = dir.path().join("content.db");
    StorageEngine::create_content_db(&content).unwrap();

    let mut engines = [
        StorageEngine::open(&dir.path().join("a.db"), &content, "laptop".into()).unwrap(),
        StorageEngine::open(&dir.path().join("b.db"), &content, "desktop".into()).unwrap(),
        StorageEngine::open(&dir.path().join("c.db"), &content, "phone".into()).unwrap(),
    ];

    for ev in &events {
        insert_raw_event(&mut engines[0], ev);
    }
    for ev in &order_rev {
        insert_raw_event(&mut engines[1], ev);
    }
    for ev in &order_shuf {
        insert_raw_event(&mut engines[2], ev);
    }

    let mut dumps = Vec::new();
    for eng in &mut engines {
        assert_eq!(eng.replay_all_events().unwrap(), events.len());
        let first = dump_projection(eng);
        assert_eq!(eng.replay_all_events().unwrap(), events.len());
        let second = dump_projection(eng);
        assert_eq!(first, second, "replay must be idempotent");
        dumps.push(first);
    }

    assert_eq!(dumps[0], dumps[1], "causal vs reverse diverged");
    assert_eq!(dumps[0], dumps[2], "causal vs shuffled diverged");

    let attempt_rows: i64 = engines[0]
        .conn
        .query_row("SELECT COUNT(*) FROM attempts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(attempt_rows as usize, unique_attempts.len());

    let mut stmt = engines[0]
        .conn
        .prepare("SELECT item_id, reps, lapses, false_mastery_flag FROM fsrs_states")
        .unwrap();
    let states: Vec<(String, i64, i64, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    for (item_id, reps, lapses, fm) in &states {
        assert_eq!(
            *reps, expected_reps[item_id],
            "reps mismatch on {item_id} (duplicate delivery leaked?)"
        );
        assert_eq!(
            *lapses,
            *expected_lapses.get(item_id).unwrap_or(&0),
            "lapses mismatch on {item_id}"
        );
        assert_eq!(
            *fm == 1,
            expected_fm_items.contains(item_id),
            "false_mastery_flag mismatch on {item_id}"
        );
    }

    println!(
        "[sim_multidevice_sync_convergence] events={} unique_attempts={} dup_attempts_suppressed={} items={} false_mastery_items={} devices_converged=3",
        events.len(),
        unique_attempts.len(),
        events
            .iter()
            .filter(|e| matches!(e.payload, SyncEventPayload::Attempt { .. }))
            .count()
            - unique_attempts.len(),
        states.len(),
        expected_fm_items.len(),
    );
}

#[test]
fn sim_season_persistence_restart_and_replay_scale() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let nodes = parse_syllabus_yaml(&root.join("content_repo/syllabus.yaml"));
    assert_eq!(nodes.len(), 56, "expected 54 active + 2 deprecated nodes");

    let dir = TempDirGuard::new("season_scale");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user_state.db");

    let conn = StorageEngine::create_content_db(&content).unwrap();
    populate_syllabus(&conn, &nodes);

    let tx = conn.unchecked_transaction().unwrap();
    for i in 0..3406usize {
        let node = &nodes[i % nodes.len()];
        let qid = format!("CS-SIM-Q{:04}", i);
        let q_type = match i % 3 {
            0 => "MCQ",
            1 => "MSQ",
            _ => "NAT",
        };
        let marks = if i % 2 == 0 { 1 } else { 2 };
        let term = if i % 5 == 0 {
            "cache direct mapped miss penalty"
        } else if i % 5 == 1 {
            "deadlock banker algorithm safe sequence"
        } else if i % 5 == 2 {
            "turing machine halting undecidable"
        } else if i % 5 == 3 {
            "tcp congestion window slow start"
        } else {
            "sql relational algebra normalization bcnf"
        };
        tx.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast, search_text
             ) VALUES (?1,?2,?3,?4,?5,120,3,'SIM',2025,?6,'OFFICIAL','[]','{}','[]',?7)",
            params![
                qid,
                node.id,
                q_type,
                marks,
                if q_type == "MCQ" {
                    -(marks as f64) / 3.0
                } else {
                    0.0
                },
                i64::from(node.deprecated),
                term
            ],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
             VALUES ('question', ?1, ?2, ?3, ?4)",
            params![qid, node.id, qid, term],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(conn);

    let mut rng = XorShift64(0x1234_5678_9ABC_DEF0);
    let base_ts = 1_766_000_000_000_i64;
    let t_write = Instant::now();
    let mut last_dump = None;

    for cycle in 0..10usize {
        let mut eng = StorageEngine::open(&user, &content, format!("dev_{cycle}")).unwrap();
        for j in 0..500usize {
            let idx = cycle * 500 + j;
            let q_idx = rng.gen_range(3406);
            let ts = base_ts + idx as i64 * 1000;
            let payload = if j % 5 == 4 && idx > 0 {
                SyncEventPayload::ErrorTag {
                    attempt_id: format!("s_{}", idx - 1),
                    tag: ErrorCategory::SillyCalc,
                }
            } else {
                let is_correct = rng.gen_range(100) < 60;
                SyncEventPayload::Attempt {
                    attempt_id: format!("s_{idx}"),
                    session_id: Some(format!("cycle_{cycle}")),
                    item_id: format!("CS-SIM-Q{:04}", q_idx),
                    topic_id: nodes[q_idx % nodes.len()].id.clone(),
                    q_type: QuestionType::Mcq,
                    marks: 2,
                    score_delta: if is_correct { 2.0 } else { -0.6667 },
                    is_correct,
                    is_skipped: false,
                    elapsed_ms: 90_000,
                    expected_ms: 150_000,
                    confidence: ConfidenceLevel::Sure,
                    fsrs_rating: if is_correct { 3 } else { 1 },
                    prev_state: None,
                    elapsed_days_f32: 0.5,
                    new_stability: 4.5,
                    new_stability_fast: 3.1,
                    new_difficulty: 5.0,
                    next_due_ms: ts + 86_400_000,
                }
            };
            eng.record_event(ts, &payload).unwrap();
        }
        last_dump = Some(dump_projection(&eng));
    }
    let write_elapsed = t_write.elapsed();

    let mut eng = StorageEngine::open(&user, &content, "verify".into()).unwrap();
    let pre = dump_projection(&eng);
    assert_eq!(Some(&pre), last_dump.as_ref());

    let t_replay = Instant::now();
    assert_eq!(eng.replay_all_events().unwrap(), 5000);
    let replay_elapsed = t_replay.elapsed();
    assert_eq!(dump_projection(&eng), pre);

    let integrity: String = eng
        .conn
        .query_row("PRAGMA main.integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let fk_errs: i64 = eng
        .conn
        .prepare("PRAGMA content.foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count() as i64;
    assert_eq!(fk_errs, 0);

    let t_fts = Instant::now();
    let fts_hits: i64 = eng
        .conn
        .query_row(
            "SELECT COUNT(*) FROM content.search_fts WHERE search_fts MATCH 'normalization'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let fts_elapsed = t_fts.elapsed();
    assert!(fts_hits > 600);

    println!(
        "[sim_season_persistence_restart_and_replay_scale] cycles=10 events=5000 write_and_reopen_ms={:.1} replay_ms={:.1} fts_hits={} fts_ms={:.2}",
        write_elapsed.as_secs_f64() * 1000.0,
        replay_elapsed.as_secs_f64() * 1000.0,
        fts_hits,
        fts_elapsed.as_secs_f64() * 1000.0,
    );
}

#[test]
fn sim_upstream_corpus_content_db_dry_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let q_path = root.join("gate-pyq/data/questions.json");
    if !q_path.exists() {
        println!("[sim_upstream_corpus_content_db_dry_run] skipped (gate-pyq absent)");
        return;
    }

    let nodes = parse_syllabus_yaml(&root.join("content_repo/syllabus.yaml"));
    let subject_defaults = load_subject_defaults(&root.join("content_repo/topic_aliases.yaml"));
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(&q_path).unwrap()).unwrap();
    let topics_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("gate-pyq/data/topics.json")).unwrap(),
    )
    .unwrap();
    let syl_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("gate-pyq/data/syllabus.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(rows.len(), 3406);

    let mut q_topic_slug: HashMap<String, (String, String)> = HashMap::new();
    for (subj, blob) in topics_json.as_object().unwrap() {
        if let Some(assign) = blob.get("assign").and_then(|v| v.as_object()) {
            for (qid, slug) in assign {
                q_topic_slug.insert(
                    qid.clone(),
                    (subj.clone(), slug.as_str().unwrap().to_string()),
                );
            }
        }
    }
    let mut topic_nl: HashSet<(String, String)> = HashSet::new();
    for (subj, slugs) in syl_json["not_listed"].as_object().unwrap() {
        for slug in slugs.as_object().unwrap().keys() {
            topic_nl.insert((subj.clone(), slug.clone()));
        }
    }
    let q_nl: HashSet<String> = syl_json["questions"]["not_listed"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let q_listed: HashSet<String> = syl_json["questions"]["listed"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();

    let dir = TempDirGuard::new("corpus_dry_run");
    let content = dir.path().join("content.db");
    let conn = StorageEngine::create_content_db(&content).unwrap();
    populate_syllabus(&conn, &nodes);

    let (mut inserted, mut mta_count, mut matched_total, mut excluded_total) =
        (0usize, 0usize, 0usize, 0usize);
    let (mut clean_official, mut clean_2020_2026, mut matched_2020_2026) = (0usize, 0usize, 0usize);
    let (mut matched_excl, mut matched_with_disc, mut matched_mta, mut disc_official) =
        (0usize, 0usize, 0usize, 0usize);

    let tx = conn.unchecked_transaction().unwrap();
    for row in &rows {
        let qid = row["question_id"].as_str().unwrap();
        let (real_subj, slug) = q_topic_slug
            .get(qid)
            .unwrap_or_else(|| panic!("missing topics.json assignment for {qid}"));
        let is_excluded = (q_nl.contains(qid)
            || topic_nl.contains(&(real_subj.clone(), slug.clone())))
            && !q_listed.contains(qid);
        if is_excluded {
            excluded_total += 1;
        }
        let status = row
            .get("verification_status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let has_disc = row
            .get("discrepancy_ids")
            .and_then(|v| v.as_array())
            .is_some_and(|a| !a.is_empty());
        let Some(ans) = row.get("official_answer").and_then(|v| v.as_str()) else {
            continue;
        };

        let paper = row.get("paper_id").and_then(|v| v.as_str()).unwrap_or("");
        let is_2020_2026 = (2020..=2026).any(|y| paper.contains(&format!("CS-{y}")));
        let is_matched = status == "official_key_matched";
        if is_matched {
            matched_total += 1;
            if is_2020_2026 {
                matched_2020_2026 += 1;
            }
            if is_excluded {
                matched_excl += 1;
            }
            if has_disc {
                matched_with_disc += 1;
            }
            if is_mta(ans) {
                matched_mta += 1;
            }
        }
        if is_mta(ans) {
            mta_count += 1;
            continue;
        }
        let qt = match row.get("question_type").and_then(|v| v.as_str()) {
            Some("MCQ") => QuestionType::Mcq,
            Some("MSQ") => QuestionType::Msq,
            Some("NAT") => QuestionType::Nat,
            _ => continue,
        };
        let spec: AnswerSpec = parse_official_answer(qt, ans).unwrap();
        let marks = row.get("marks").and_then(|v| v.as_i64()).unwrap();
        assert!(marks == 1 || marks == 2);
        let topic_id = subject_defaults
            .get(real_subj)
            .unwrap_or_else(|| panic!("missing subject_default for {real_subj}"));
        let tier = if is_excluded {
            "EXCLUDED"
        } else if has_disc || status == "discrepancy_open" {
            disc_official += 1;
            "DISCREPANCY"
        } else if is_matched {
            clean_official += 1;
            if is_2020_2026 {
                clean_2020_2026 += 1;
            }
            "OFFICIAL"
        } else {
            "DERIVED"
        };
        let q_text = row
            .get("question_text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let title = row
            .get("question_title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(qid);
        let year = paper.split('-').nth(1).and_then(|s| s.parse::<i64>().ok());

        tx.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast, search_text
             ) VALUES (?1,?2,?3,?4,?5,?6,3,?7,?8,?9,?10,'[]',?11,'[]',?12)",
            params![
                qid,
                topic_id,
                qt.as_str(),
                marks,
                if qt == QuestionType::Mcq {
                    -(marks as f64) / 3.0
                } else {
                    0.0
                },
                if marks == 1 { 90 } else { 150 },
                paper,
                year,
                i64::from(is_excluded),
                tier,
                serde_json::to_string(&spec).unwrap(),
                q_text,
            ],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
             VALUES ('question', ?1, ?2, ?3, ?4)",
            params![qid, topic_id, title, q_text],
        )
        .unwrap();
        inserted += 1;
    }
    tx.commit().unwrap();

    assert_eq!(inserted, 1680);
    assert_eq!(mta_count, 10);
    assert_eq!(excluded_total, 165);
    assert_eq!(matched_total, 1580);
    assert_eq!(clean_official, 1505);
    assert_eq!(matched_2020_2026, 680);
    assert_eq!(clean_2020_2026, 664);

    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let fk_errs: i64 = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count() as i64;
    assert_eq!(fk_errs, 0);

    let mut fts_summary = Vec::new();
    for term in ["cache", "deadlock", "turing", "subnet"] {
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM search_fts WHERE search_fts MATCH ?1",
                params![term],
                |r| r.get(0),
            )
            .unwrap();
        assert!(hits > 0, "expected FTS5 hits for {term}");
        fts_summary.push(format!("{term}={hits}"));
    }

    println!(
        "[sim_upstream_corpus_content_db_dry_run] inserted={inserted} mta={mta_count} syllabus_excluded={excluded_total} official_key_matched={matched_total} clean_official={clean_official} matched_2020_2026={matched_2020_2026} clean_2020_2026={clean_2020_2026} matched_excl={matched_excl} matched_with_disc={matched_with_disc} matched_mta={matched_mta} disc_official={disc_official} fts=[{}]",
        fts_summary.join(", ")
    );
}
