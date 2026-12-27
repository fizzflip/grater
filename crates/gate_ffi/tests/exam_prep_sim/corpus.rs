//! Synthetic source DB builder, corpus loaders, and held-out exam split.

use gate_domain::{AnswerSpec, QuestionType};
use gate_storage::StorageEngine;
use gate_test_support::{TempDirGuard, XorShift64, compiled_content_db, repo_root};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct TopicInfo {
    pub(crate) domain: String,
    pub(crate) cs_weight: f64,
    pub(crate) est_study_mins: f64,
    pub(crate) prereqs: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct QuestionInfo {
    pub(crate) id: String,
    pub(crate) topic_id: String,
    pub(crate) domain: String,
    pub(crate) q_type: QuestionType,
    pub(crate) marks: u8,
    pub(crate) neg_marks: f64,
    pub(crate) expected_secs: u32,
    pub(crate) difficulty: i64,
    pub(crate) year: i64,
    pub(crate) answer: AnswerSpec,
}

pub(crate) struct CorpusSplit {
    pub(crate) source_label: &'static str,
    pub(crate) train_db_path: PathBuf,
    pub(crate) exam_questions: Vec<QuestionInfo>,
    pub(crate) topics: BTreeMap<String, TopicInfo>,
    pub(crate) train_questions: Vec<QuestionInfo>,
    pub(crate) _dir: TempDirGuard,
}

fn parse_q_type(s: &str) -> QuestionType {
    match s {
        "MCQ" => QuestionType::Mcq,
        "MSQ" => QuestionType::Msq,
        _ => QuestionType::Nat,
    }
}

pub(crate) fn build_synthetic_source_db(path: &Path) {
    let conn = StorageEngine::create_content_db(path, "exam-sim-fx", "test", 1_766_000_000_000)
        .expect("create synthetic db");
    let tx = conn.unchecked_transaction().unwrap();
    let topics: &[(&str, &str, f64, i64, i64)] = &[
        ("ga.quant", "ga", 7.5, 45, 0),
        ("ga.verbal", "ga", 7.5, 40, 0),
        ("em.discrete", "em", 8.0, 50, 0),
        ("em.prob", "em", 5.0, 45, 0),
        ("dl.boolean", "dl", 5.5, 40, 0),
        ("pds.c_prog", "pds", 10.5, 50, 0),
        ("coa.cache_mem", "coa", 8.5, 55, 0),
        ("alg.dp_greedy", "alg", 8.5, 55, 0),
        ("os.virt_mem", "os", 9.5, 55, 0),
        ("toc.cfg_tm", "toc", 8.5, 50, 0),
        ("db.norm_txn", "db", 8.0, 45, 0),
        ("cn.tcp_ip", "cn", 8.0, 45, 0),
        ("cd.parsing", "cd", 5.0, 45, 0),
        ("cn.legacy", "cn", 0.0, 15, 1),
    ];
    for (id, domain, weight, mins, depr) in topics {
        tx.execute(
            "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
             VALUES (?1, ?2, ?1, ?3, ?4, ?5)",
            params![id, domain, weight, mins, depr],
        )
        .unwrap();
    }
    // Includes 2-hop chains: os.virt_mem -> coa.cache_mem -> dl.boolean,
    // alg.dp_greedy -> pds.c_prog -> em.discrete.
    for (t, p) in [
        ("coa.cache_mem", "dl.boolean"),
        ("os.virt_mem", "coa.cache_mem"),
        ("pds.c_prog", "em.discrete"),
        ("alg.dp_greedy", "pds.c_prog"),
        ("toc.cfg_tm", "em.discrete"),
        ("db.norm_txn", "em.discrete"),
        ("cn.tcp_ip", "pds.c_prog"),
        ("cd.parsing", "toc.cfg_tm"),
    ] {
        tx.execute(
            "INSERT INTO topic_prereqs (topic_id, prereq_id, strength) VALUES (?1, ?2, 1.0)",
            params![t, p],
        )
        .unwrap();
    }
    for (ti, (tid, _, _, _, depr)) in topics.iter().enumerate() {
        if *depr == 1 {
            continue;
        }
        for qi in 0..30usize {
            let (qt, ans) = match qi % 10 {
                0..=5 => ("MCQ", r#"{"mode":"mcq","alternatives":[1]}"#),
                6..=7 => ("MSQ", r#"{"mode":"msq","alternatives":[5]}"#),
                _ => ("NAT", r#"{"mode":"nat","ranges":[[10.0,10.0]]}"#),
            };
            let marks = if qi % 2 == 0 { 1 } else { 2 };
            let neg = if qt == "MCQ" {
                -(marks as f64) / 3.0
            } else {
                0.0
            };
            let secs = if marks == 2 { 165 } else { 95 };
            let year = 2026 - (qi % 10) as i64;
            let diff = 1 + (qi % 5) as i64;
            let qid = format!("SYN-{ti:02}-{qi:02}");
            tx.execute(
                "INSERT INTO questions (
                    id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                    gradeable, source_label, year, deprecated_2027, answer_source,
                    discrepancy_ids, answer_json, prompt_ast, solution_ast
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,1,'SYN',?8,0,'OFFICIAL','[]',?9,'[]','[]')",
                params![qid, tid, qt, marks, neg, secs, diff, year, ans],
            )
            .unwrap();
        }
    }
    // Non-gradeable & deprecated guards.
    tx.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source,
            discrepancy_ids, answer_json, prompt_ast, solution_ast
         ) VALUES ('BAD-DEPR','cn.legacy','MCQ',1,-0.333,90,3,0,'BAD',2019,1,'EXCLUDED','[]',NULL,'[]','[]'),
                  ('BAD-DERIVED','os.virt_mem','MCQ',2,-0.666,150,3,0,'BAD',2021,0,'DERIVED','[]',NULL,'[]','[]')",
        [],
    )
    .unwrap();
    tx.commit().unwrap();
}

fn load_topics(conn: &Connection) -> BTreeMap<String, TopicInfo> {
    let mut prereqs_by_topic: HashMap<String, Vec<String>> = HashMap::new();
    let mut ps = conn
        .prepare(
            "SELECT p.topic_id, p.prereq_id FROM topic_prereqs p
             JOIN topics t ON t.id = p.prereq_id
             WHERE t.deprecated_2027 = 0
             ORDER BY p.topic_id ASC, p.prereq_id ASC",
        )
        .unwrap();
    for row in ps
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
    {
        let (tid, pid) = row.unwrap();
        prereqs_by_topic.entry(tid).or_default().push(pid);
    }

    let mut out = BTreeMap::new();
    let mut ts = conn
        .prepare(
            "SELECT id, domain, cs_weight, est_study_mins FROM topics WHERE deprecated_2027 = 0 ORDER BY id ASC",
        )
        .unwrap();
    for row in ts
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })
        .unwrap()
    {
        let (id, domain, cs_weight, est_study_mins) = row.unwrap();
        let prereqs = prereqs_by_topic.remove(&id).unwrap_or_default();
        out.insert(
            id,
            TopicInfo {
                domain,
                cs_weight,
                est_study_mins,
                prereqs,
            },
        );
    }
    out
}

fn load_gradeable_questions(
    conn: &Connection,
    topics: &BTreeMap<String, TopicInfo>,
) -> Vec<QuestionInfo> {
    let mut stmt = conn
        .prepare(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, year, answer_json
             FROM questions
             WHERE gradeable = 1 AND deprecated_2027 = 0
             ORDER BY id ASC",
        )
        .unwrap();
    stmt.query_map([], |r| {
        let tid: String = r.get(1)?;
        let ans_json: String = r.get(8)?;
        let ans: AnswerSpec = serde_json::from_str(&ans_json).expect("valid answer_json");
        let qt_str: String = r.get(2)?;
        Ok(QuestionInfo {
            id: r.get(0)?,
            domain: topics
                .get(&tid)
                .map(|t| t.domain.clone())
                .unwrap_or_default(),
            topic_id: tid,
            q_type: parse_q_type(&qt_str),
            marks: r.get::<_, i64>(3)? as u8,
            neg_marks: r.get(4)?,
            expected_secs: r.get::<_, i64>(5)? as u32,
            difficulty: r.get(6)?,
            year: r.get::<_, Option<i64>>(7)?.unwrap_or(2020),
            answer: ans,
        })
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

/// Deterministic stratified 65-Q / 100-mark GATE CS mock exam holdout.
/// Excludes held-out IDs from a temporary `train_content.db` copy.
pub(crate) fn prepare_corpus_split(split_seed: u64) -> CorpusSplit {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let dir = TempDirGuard::new("exam_prep_sim");
    let (src_path, source_label, _is_real_corpus) =
        if let Some(real_db) = compiled_content_db(&root) {
            (real_db, "compiled content pack", true)
        } else {
            let fx = dir.path().join("source_fixture.db");
            build_synthetic_source_db(&fx);
            (fx, "synthetic", false)
        };

    let src_conn = StorageEngine::open_content_readonly(&src_path).expect("open source RO");
    let topics = load_topics(&src_conn);
    let all_q = load_gradeable_questions(&src_conn, &topics);
    let mut rng = XorShift64(split_seed);

    // Group questions by topic and shuffle deterministically so holdouts represent the corpus.
    let mut by_topic: BTreeMap<String, Vec<QuestionInfo>> = BTreeMap::new();
    for q in &all_q {
        by_topic
            .entry(q.topic_id.clone())
            .or_default()
            .push(q.clone());
    }
    for qs in by_topic.values_mut() {
        rng.shuffle(qs);
    }

    // Only hold out from topics with >= 4 gradeable questions so every topic stays trainable.
    let mut used: HashSet<String> = HashSet::new();
    let mut exam: Vec<QuestionInfo> = Vec::new();
    let mut pick_slot = |is_ga: bool, marks: u8, count: usize, exam: &mut Vec<QuestionInfo>| {
        // Weight-sorted topic list cycled proportionally so all domains appear.
        let mut eligible: Vec<(&String, f64)> = topics
            .iter()
            .filter(|(tid, t)| {
                (t.domain == "ga") == is_ga && by_topic.get(*tid).is_some_and(|v| v.len() >= 4)
            })
            .map(|(tid, t)| (tid, t.cs_weight))
            .collect();
        eligible.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));

        let mut picked = 0usize;
        let mut round = 0usize;
        while picked < count && round < 20 {
            for (tid, _) in &eligible {
                if picked >= count {
                    break;
                }
                let pool = by_topic.get(*tid).unwrap();
                let remaining_in_topic = pool.iter().filter(|q| !used.contains(&q.id)).count();
                if remaining_in_topic <= 2 {
                    continue;
                }
                if let Some(q) = pool
                    .iter()
                    .find(|q| q.marks == marks && !used.contains(&q.id))
                {
                    used.insert(q.id.clone());
                    exam.push(q.clone());
                    picked += 1;
                }
            }
            round += 1;
        }
        assert_eq!(
            picked, count,
            "failed to fill mock exam slot (ga={is_ga}, marks={marks}): {picked}/{count}"
        );
    };

    // Real GATE CS blueprint: 10 GA (5x1m + 5x2m = 15m) + 55 CS/EM (25x1m + 30x2m = 85m).
    pick_slot(true, 1, 5, &mut exam);
    pick_slot(true, 2, 5, &mut exam);
    pick_slot(false, 1, 25, &mut exam);
    pick_slot(false, 2, 30, &mut exam);
    assert_eq!(exam.len(), 65);
    assert_eq!(exam.iter().map(|q| u32::from(q.marks)).sum::<u32>(), 100);

    // Clone source DB via SQLite copy and drop held-out rows from temp `train_content.db`.
    let train_db_path = dir.path().join("train_content.db");
    std::fs::copy(&src_path, &train_db_path).expect("copy content db to temp");
    drop(src_conn);
    {
        let train_conn = Connection::open(&train_db_path).expect("open temp train db");
        train_conn
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .unwrap();
        let tx = train_conn.unchecked_transaction().unwrap();
        for q in &exam {
            tx.execute("DELETE FROM questions WHERE id = ?1", params![q.id])
                .unwrap();
        }
        tx.commit().unwrap();
        let leaked: i64 = {
            let mut stmt = train_conn
                .prepare("SELECT COUNT(*) FROM questions WHERE id = ?1")
                .unwrap();
            exam.iter()
                .map(|q| {
                    stmt.query_row(params![q.id], |r| r.get::<_, i64>(0))
                        .unwrap()
                })
                .sum()
        };
        assert_eq!(leaked, 0, "held-out exam ID leaked into train_content.db");
    }

    let train_questions: Vec<QuestionInfo> = all_q
        .into_iter()
        .filter(|q| !used.contains(&q.id))
        .collect();
    CorpusSplit {
        source_label,

        train_db_path,
        exam_questions: exam,
        topics,
        train_questions,
        _dir: dir,
    }
}
