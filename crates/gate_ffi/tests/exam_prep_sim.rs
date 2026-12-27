//! End-to-end GATE CS 2027 exam-prep outcome simulation (zero production-code changes).
//!
//! Unlike `t4`/`t5`/`t6` (which use static Bernoulli coin flips), this suite tests
//! whether following `grater` actually achieves the *outcomes* promised by the app:
//!
//! 1. Independent, non-circular learner model (Wixted power-law forgetting,
//!    prerequisite-coupled topic mastery, MSQ/NAT/skip/calibration skills).
//! 2. Held-out GATE CS 2027 mock exam (65 unseen Qs / 100 marks matching real
//!    domain weights) excluded from a temp `train_content.db` so strategies cannot
//!    cheat by memorizing exam items.
//! 3. Six learner archetypes + `focus_subjects` variant compared across five
//!    controlled strategies (`grater`, `random`, `newest_fifo`,
//!    `grater_no_ratchet_no_clamp`, `grater_naive_guess`).
//! 4. Hard outcome assertions + diagnostic telemetry for real-code risks:
//!    sticky `false_mastery_flag` Bucket 1 drag, review avalanche across budgets,
//!    1-hop vs 2-hop prerequisite latency, 2020-2026 clean pool exhaustion day,
//!    Detox topic alignment, and Brier/ECE calibration.
//! 5. Real-clock `gate_ffi` lifecycle smoke covering all user-facing flows.
//!
//! Default `cargo test --workspace` runs the fast 3-seed suite (`< 5s`).
//! Run the exhaustive 20-seed x 4-budget sweep with `make sim-exam`.

use fsrs::{FSRS, MemoryState};
use gate_analytics::{build_dashboard, query_roi};
use gate_domain::{
    AnswerSpec, ConfidenceLevel, DetoxMetrics, DetoxPrescription, ErrorCategory, MS_PER_DAY_MS,
    QuestionType, SyncEventPayload, classify_detox,
};
use gate_ffi::api::{
    export_user_data, finish_sprint_session, get_asset_bytes, get_daily_plan, get_diagnostics,
    get_mistakes, get_question_answer, get_question_detail, get_sprint_history, get_topic_titles,
    init_engine, reset_progress, search_offline, set_exam_date, set_user_pref,
    start_sprint_session, submit_attempt, tag_attempt_error,
};
use gate_scheduler::{
    AttemptRequest, DailyPlan, DetoxPlanInput, ItemPlanInput, PlanBucket, RetentionPolicy,
    SchedulerConfig, TopicFsrsState, TopicPlanInput, UserResponse, advance_topic_memory,
    auto_fsrs_rating, build_daily_plan_with_config, delta_r_at_exam, evaluate_and_schedule,
    evaluate_and_schedule_with_policy, grade_response, score_and_select_plan,
    topic_delta_r_at_exam,
};
use gate_storage::StorageEngine;
use gate_test_support::{
    TempDirGuard, XorShift64, compiled_assets_bin, compiled_content_db, repo_root,
};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

// ---------- RNG helpers ----------

fn rand_f64(rng: &mut XorShift64) -> f64 {
    // Upper 53 bits for uniform [0, 1).
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

fn rand_normal(rng: &mut XorShift64) -> f64 {
    // Irwin-Hall approximation (mean 0, std 1) — deterministic and allocation-free.
    let mut sum = 0.0;
    for _ in 0..12 {
        sum += rand_f64(rng);
    }
    sum - 6.0
}

fn fnv1a_64(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Decoupled Common-Random-Numbers stream per `(seed, day, q_id)` so strategies
/// experience identical difficulty/perception draws regardless of queue order.
fn crn_answer_rng(seed: u64, day: i64, q_id: &str) -> XorShift64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    h = fnv1a_64(h, &seed.to_le_bytes());
    h = fnv1a_64(h, &day.to_le_bytes());
    h = fnv1a_64(h, q_id.as_bytes());
    XorShift64(if h == 0 { 0x9E37_79B9_7F4A_7C15 } else { h })
}

/// Abramowitz & Stegun 7.1.26 approximation of standard normal CDF (max error < 1.5e-7).
fn std_normal_cdf(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * ax);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-ax * ax).exp();
    0.5 * (1.0 + sign * y)
}

fn paired_diff_stats(a: &[f64], b: &[f64]) -> (f64, f64, f64) {
    assert_eq!(a.len(), b.len());
    let n = a.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let diffs: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let m = mean(&diffs);
    if n < 2 {
        return (m, 0.0, 0.0);
    }
    let s = stddev(&diffs) * ((n as f64) / ((n - 1) as f64)).sqrt();
    let se = s / (n as f64).sqrt();
    let t975 = match n - 1 {
        1 => 12.706,
        2 => 4.303,
        3 => 3.182,
        4 => 2.776,
        5 => 2.571,
        6..=8 => 2.365,
        9..=12 => 2.201,
        13..=20 => 2.093,
        21..=35 => 2.045,
        _ => 1.960,
    };
    (m, se, t975 * se)
}

fn spearman_rank_corr(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len();
    if n < 2 || n != ys.len() {
        return 0.0;
    }
    let rank = |vs: &[f64]| -> Vec<f64> {
        let mut idx: Vec<usize> = (0..vs.len()).collect();
        idx.sort_by(|&a, &b| vs[a].total_cmp(&vs[b]));
        let mut r = vec![0.0; vs.len()];
        for (pos, &i) in idx.iter().enumerate() {
            r[i] = (pos + 1) as f64;
        }
        r
    };
    let rx = rank(xs);
    let ry = rank(ys);
    let mx = mean(&rx);
    let my = mean(&ry);
    let num: f64 = rx.iter().zip(&ry).map(|(a, b)| (a - mx) * (b - my)).sum();
    let den_x: f64 = rx.iter().map(|a| (a - mx) * (a - mx)).sum();
    let den_y: f64 = ry.iter().map(|b| (b - my) * (b - my)).sum();
    let den = (den_x * den_y).sqrt();
    if den > 0.0 { num / den } else { 0.0 }
}

// ---------- Corpus & held-out exam split ----------

#[derive(Clone)]
struct TopicInfo {
    domain: String,
    cs_weight: f64,
    est_study_mins: f64,
    prereqs: Vec<String>,
}

#[derive(Clone)]
struct QuestionInfo {
    id: String,
    topic_id: String,
    domain: String,
    q_type: QuestionType,
    marks: u8,
    neg_marks: f64,
    expected_secs: u32,
    difficulty: i64,
    year: i64,
    answer: AnswerSpec,
}

struct CorpusSplit {
    source_label: &'static str,
    is_real_corpus: bool,
    train_db_path: PathBuf,
    exam_questions: Vec<QuestionInfo>,
    topics: BTreeMap<String, TopicInfo>,
    train_questions: Vec<QuestionInfo>,
    _dir: TempDirGuard,
}

fn parse_q_type(s: &str) -> QuestionType {
    match s {
        "MCQ" => QuestionType::Mcq,
        "MSQ" => QuestionType::Msq,
        _ => QuestionType::Nat,
    }
}

fn build_synthetic_source_db(path: &Path) {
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
fn prepare_corpus_split(split_seed: u64) -> CorpusSplit {
    let root = repo_root(env!("CARGO_MANIFEST_DIR"));
    let dir = TempDirGuard::new("exam_prep_sim");
    let (src_path, source_label, is_real_corpus) = if let Some(real_db) = compiled_content_db(&root)
    {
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
        is_real_corpus,
        train_db_path,
        exam_questions: exam,
        topics,
        train_questions,
        _dir: dir,
    }
}

// ---------- Non-circular learner model ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Archetype {
    BalancedDisciplined,
    RecklessGuesser,
    OverconfidentFalseMaster,
    MsqWeakCalcSloppy,
    PrereqGapStudent,
    Crammer30mLate,
    FocusBoostStudent,
}

impl Archetype {
    fn name(self) -> &'static str {
        match self {
            Self::BalancedDisciplined => "balanced_disciplined",
            Self::RecklessGuesser => "reckless_guesser",
            Self::OverconfidentFalseMaster => "overconfident_false_master",
            Self::MsqWeakCalcSloppy => "msq_weak_calc_sloppy",
            Self::PrereqGapStudent => "prereq_gap_student",
            Self::Crammer30mLate => "crammer_30m_late",
            Self::FocusBoostStudent => "focus_boost_student",
        }
    }

    fn days(self) -> i64 {
        match self {
            Self::Crammer30mLate | Self::FocusBoostStudent => 30,
            _ => 60,
        }
    }

    fn default_budget_mins(self) -> u32 {
        match self {
            Self::Crammer30mLate => 30,
            _ => 60,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Strategy {
    Grater,
    Random,
    NewestFifo,
    GraterNoRatchetNoClamp,
    GraterNaiveGuess,
}

impl Strategy {
    fn name(self) -> &'static str {
        match self {
            Self::Grater => "grater",
            Self::Random => "random",
            Self::NewestFifo => "newest_fifo",
            Self::GraterNoRatchetNoClamp => "no_ratchet_no_clamp",
            Self::GraterNaiveGuess => "naive_guess",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ForgettingLaw {
    /// Primary independent model: Wixted power-law forgetting + stronger episodic trace.
    WixtedPowerLaw,
    /// Robustness check: Ebbinghaus exponential forgetting + weaker episodic trace.
    EbbinghausExponential,
}

impl ForgettingLaw {
    fn retained(self, dt: f64, tau_days: f64) -> f64 {
        match self {
            Self::WixtedPowerLaw => (1.0 + dt / tau_days.max(0.5)).powf(-0.40),
            Self::EbbinghausExponential => (-dt / (tau_days.max(0.5) * 1.4)).exp(),
        }
    }

    fn episodic_weight(self) -> f64 {
        match self {
            Self::WixtedPowerLaw => 0.45,
            Self::EbbinghausExponential => 0.15,
        }
    }
}

#[derive(Clone)]
struct TopicMemory {
    peak_theta: f64,
    tau_days: f64,
    last_day: f64,
    ever_studied: bool,
}

impl TopicMemory {
    fn current_theta(&self, day: f64, law: ForgettingLaw) -> f64 {
        const FLOOR: f64 = 0.08;
        let dt = (day - self.last_day).max(0.0);
        let retained = law.retained(dt, self.tau_days);
        (FLOOR + (self.peak_theta - FLOOR) * retained).clamp(FLOOR, 0.98)
    }
}

#[derive(Clone)]
struct EpisodicTrace {
    strength: f64,
    tau_days: f64,
    last_day: f64,
}

impl EpisodicTrace {
    fn recall(&self, day: f64) -> f64 {
        let dt = (day - self.last_day).max(0.0);
        (self.strength * (1.0 + dt / self.tau_days.max(0.5)).powf(-0.45)).clamp(0.0, 1.0)
    }
}

struct Learner {
    law: ForgettingLaw,
    topic_mem: HashMap<String, TopicMemory>,
    episodic: HashMap<String, EpisodicTrace>,
    msq_skill: f64,
    nat_calc_skill: f64,
    speed_skill: f64,
    skip_threshold: f64,
    calibration_bias: f64,
}

impl Learner {
    fn new(
        archetype: Archetype,
        law: ForgettingLaw,
        topics: &BTreeMap<String, TopicInfo>,
        rng: &mut XorShift64,
    ) -> Self {
        let mut topic_mem = HashMap::new();
        for (tid, info) in topics {
            let mut init_theta = 0.25 + rand_f64(rng) * 0.28; // U[0.25, 0.53]
            if matches!(archetype, Archetype::PrereqGapStudent) {
                if info.prereqs.is_empty() || matches!(info.domain.as_str(), "dl" | "pds" | "em") {
                    init_theta = 0.12 + rand_f64(rng) * 0.10; // weak foundations
                } else {
                    init_theta = 0.48 + rand_f64(rng) * 0.12;
                }
            } else if matches!(archetype, Archetype::OverconfidentFalseMaster) {
                init_theta = 0.20 + rand_f64(rng) * 0.22;
            }
            topic_mem.insert(
                tid.clone(),
                TopicMemory {
                    peak_theta: init_theta,
                    tau_days: 7.0 + rand_f64(rng) * 4.0,
                    last_day: 0.0,
                    ever_studied: false,
                },
            );
        }

        let (msq_skill, nat_calc_skill, speed_skill, skip_threshold, calibration_bias) =
            match archetype {
                Archetype::BalancedDisciplined => (0.85, 0.85, 1.0, 0.28, 0.02),
                Archetype::RecklessGuesser => (0.82, 0.82, 0.90, 0.0, 0.05),
                Archetype::OverconfidentFalseMaster => (0.80, 0.80, 0.95, 0.18, 0.34),
                Archetype::MsqWeakCalcSloppy => (0.30, 0.88, 1.05, 0.30, 0.02),
                Archetype::PrereqGapStudent => (0.82, 0.82, 1.02, 0.28, 0.03),
                Archetype::Crammer30mLate => (0.78, 0.78, 1.10, 0.25, 0.06),
                Archetype::FocusBoostStudent => (0.84, 0.84, 1.0, 0.28, 0.02),
            };
        Self {
            law,
            topic_mem,
            episodic: HashMap::new(),
            msq_skill,
            nat_calc_skill,
            speed_skill,
            skip_threshold,
            calibration_bias,
        }
    }

    /// Computes prerequisite-coupled effective understanding across up to 3 hops.
    fn eff_thetas(&self, topics: &BTreeMap<String, TopicInfo>, day: f64) -> HashMap<String, f64> {
        let raw: HashMap<String, f64> = self
            .topic_mem
            .iter()
            .map(|(k, v)| (k.clone(), v.current_theta(day, self.law)))
            .collect();
        let mut eff = raw.clone();
        for _ in 0..3 {
            let prev = eff.clone();
            for (tid, info) in topics {
                if info.prereqs.is_empty() {
                    continue;
                }
                let sum: f64 = info
                    .prereqs
                    .iter()
                    .map(|p| prev.get(p).copied().unwrap_or(0.5))
                    .sum();
                let mean_p = sum / info.prereqs.len() as f64;
                let base = raw.get(tid).copied().unwrap_or(0.2);
                eff.insert(tid.clone(), base * (0.55 + 0.45 * mean_p));
            }
        }
        eff
    }

    /// Answers a question. On held-out exam day, `allow_episodic = false`.
    fn answer_question(
        &self,
        q: &QuestionInfo,
        eff_thetas: &HashMap<String, f64>,
        day: f64,
        allow_episodic: bool,
        force_no_skip: bool,
        rng: &mut XorShift64,
    ) -> (
        UserResponse,
        ConfidenceLevel,
        u64,
        bool, /*knew*/
        f64,  /*perceived_p*/
    ) {
        let eff = eff_thetas.get(&q.topic_id).copied().unwrap_or(0.25);
        let type_skill = match q.q_type {
            QuestionType::Mcq => 1.0,
            QuestionType::Msq => self.msq_skill,
            QuestionType::Nat => self.nat_calc_skill,
        };
        let diff_factor = match q.difficulty {
            1 | 2 => 1.08,
            3 => 1.0,
            _ => 0.90,
        };
        let p_concept = (eff * type_skill * diff_factor).clamp(0.02, 0.95);
        let p_ep = if allow_episodic {
            self.episodic.get(&q.id).map_or(0.0, |e| e.recall(day))
        } else {
            0.0
        };
        let p_know =
            (1.0 - (1.0 - p_concept) * (1.0 - self.law.episodic_weight() * p_ep)).clamp(0.02, 0.97);

        let perceived_p =
            (p_know + self.calibration_bias + rand_normal(rng) * 0.13).clamp(0.0, 1.0);
        let conf = if perceived_p >= 0.65 {
            ConfidenceLevel::Sure
        } else if perceived_p >= 0.35 {
            ConfidenceLevel::Fifty
        } else {
            ConfidenceLevel::Guess
        };

        // Only MCQ carries negative marking; skip when EV is negative under learner's discipline.
        if !force_no_skip
            && q.q_type == QuestionType::Mcq
            && q.neg_marks < 0.0
            && perceived_p < self.skip_threshold
        {
            let elapsed_ms = ((q.expected_secs as f64) * 0.35 * 1000.0).max(5_000.0) as u64;
            return (UserResponse::Skipped, conf, elapsed_ms, false, perceived_p);
        }

        let knew = rand_f64(rng) < p_know;
        let guess_rate = match q.q_type {
            QuestionType::Mcq => 0.25,
            QuestionType::Msq => 0.067,
            QuestionType::Nat => 0.0,
        };
        let make_correct = knew || rand_f64(rng) < guess_rate;
        let resp = match (&q.answer, make_correct) {
            (AnswerSpec::Mcq { alternatives }, true) => UserResponse::Mcq {
                idx: alternatives[0],
            },
            (AnswerSpec::Mcq { alternatives }, false) => UserResponse::Mcq {
                idx: (0u8..4).find(|i| !alternatives.contains(i)).unwrap_or(4),
            },
            (AnswerSpec::Msq { alternatives }, true) => UserResponse::Msq {
                mask: alternatives[0],
            },
            (AnswerSpec::Msq { alternatives }, false) => UserResponse::Msq {
                mask: (1u8..16).find(|m| !alternatives.contains(m)).unwrap_or(0),
            },
            (AnswerSpec::Nat { ranges }, true) => UserResponse::Nat { value: ranges[0].0 },
            (AnswerSpec::Nat { ranges }, false) => {
                let hi = ranges
                    .iter()
                    .map(|(_, h)| *h)
                    .fold(f64::NEG_INFINITY, f64::max);
                UserResponse::Nat { value: hi + 42.0 }
            }
        };
        let speed_mult = (self.speed_skill * (0.75 + rand_f64(rng) * 0.65)).clamp(0.45, 2.0);
        let elapsed_ms = ((q.expected_secs as f64) * speed_mult * 1000.0) as u64;
        (resp, conf, elapsed_ms, knew, perceived_p)
    }

    fn learn(
        &mut self,
        q: &QuestionInfo,
        day: f64,
        is_correct: bool,
        is_skipped: bool,
        knew: bool,
        false_mastery: bool,
    ) {
        let tm = self.topic_mem.get_mut(&q.topic_id).expect("topic exists");
        let dt = (day - tm.last_day).max(0.0);
        let r_now = self.law.retained(dt, tm.tau_days);
        let cur = tm.current_theta(day, self.law);
        tm.ever_studied = true;

        // Scale mastery gain by problem depth/time-on-task (90s 1m vs 165s 2m)
        // so no strategy can Goodhart-hack learning by exclusively picking 90s items.
        let effort = (q.expected_secs as f64 / 130.0).clamp(0.5, 1.8);
        if is_skipped {
            // Brief worked-solution glance: tiny gain, no spacing-effect tau boost.
            tm.peak_theta = (cur + (1.0 - cur) * 0.015 * effort).clamp(0.08, 0.98);
            tm.last_day = day;
            return;
        }

        if is_correct && knew {
            // Desirable difficulty bonus peaks when recalling moderately decayed material.
            let dd = if dt < 0.5 {
                0.45
            } else if (0.35..=0.88).contains(&r_now) {
                1.35
            } else if r_now < 0.35 {
                1.15
            } else {
                0.85
            };
            tm.peak_theta = (cur + (1.0 - cur) * 0.11 * dd * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.55 * dd * effort)).min(365.0);
        } else if is_correct && !knew {
            // Lucky guess yields minimal true learning.
            tm.peak_theta = (cur + (1.0 - cur) * 0.015 * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.04 * effort)).min(365.0);
        } else {
            // Mistake + worked solution review (hypercorrection bump on SURE errors).
            let bump = if false_mastery { 0.095 } else { 0.068 };
            tm.peak_theta = (cur + (1.0 - cur) * bump * effort).clamp(0.08, 0.98);
            tm.tau_days = (tm.tau_days * (1.0 + 0.14 * effort)).min(365.0);
        }
        tm.last_day = day;

        let ep = self.episodic.entry(q.id.clone()).or_insert(EpisodicTrace {
            strength: 0.0,
            tau_days: 3.0,
            last_day: day,
        });
        let ep_dt = (day - ep.last_day).max(0.0);
        if is_correct && knew {
            ep.strength = (ep.strength + 0.40).min(1.0);
            if ep_dt >= 0.5 {
                ep.tau_days = (ep.tau_days * 1.8).min(180.0);
            }
        } else {
            ep.strength = (ep.strength + 0.25).min(0.85);
        }
        ep.last_day = day;

        match q.q_type {
            QuestionType::Msq => {
                self.msq_skill = (self.msq_skill + (1.0 - self.msq_skill) * 0.05).min(0.95);
            }
            QuestionType::Nat => {
                self.nat_calc_skill =
                    (self.nat_calc_skill + (1.0 - self.nat_calc_skill) * 0.05).min(0.95);
            }
            QuestionType::Mcq => {}
        }
    }

    /// Weighted latent mastery across the 100-mark syllabus (exam-morning recall proxy).
    fn weighted_recall(&self, topics: &BTreeMap<String, TopicInfo>, day: f64) -> f64 {
        let eff = self.eff_thetas(topics, day);
        let mut w_sum = 0.0;
        let mut score = 0.0;
        for (tid, t) in topics {
            if t.cs_weight <= 0.0 {
                continue;
            }
            w_sum += t.cs_weight;
            score += t.cs_weight * eff.get(tid).copied().unwrap_or(0.0);
        }
        if w_sum > 0.0 { score / w_sum } else { 0.0 }
    }
}

// ---------- Simulation telemetry & result ----------

#[derive(Clone, Default)]
struct ExamScore {
    net_marks: f64,
    no_skip_net_marks: f64,
    by_domain: BTreeMap<String, f64>,
    by_qtype: BTreeMap<&'static str, f64>,
}

#[derive(Clone, Default)]
struct SimMetrics {
    attempts: usize,
    unique_items: usize,
    syllabus_cov_pct: f64,
    weighted_exam_recall: f64,
    seen_topic_recall: f64,
    mock_score: f64,
    skip_ev_gain: f64,
    brier_score: f64,
    ece: f64,
    false_mastery_total: usize,
    lucky_guess_total: usize,
    // Grater-specific diagnostics:
    retentions_seen: Vec<f32>,
    detox_seen: Vec<DetoxPrescription>,
    detox_phase1: Option<DetoxPrescription>,
    detox_phase1_had_skip: bool,
    detox_phase2: Option<DetoxPrescription>,
    detox_phase3: Option<DetoxPrescription>,
    detox_qtype_mismatches: usize,
    detox_topic_aligned: usize,
    detox_total: usize,
    b1_slots: usize,
    b1_recovered_fm_slots: usize,
    b2_slots: usize,
    b3_slots: usize,
    b4_slots: usize,
    same_day_massed_slots: usize,
    repeat_item_slots: usize,
    detox_same_day_massed: usize,
    exhausted_2020_day: Option<i64>,
    overdue_days_15_30_45_60: [usize; 4],
    focus_roi_secs: u64,
    total_roi_secs: u64,
    prereq_1hop_hit_day: Option<i64>,
    prereq_2hop_hit_day: Option<i64>,
    bleed_phase1_7d: f64,
    bleed_phase2_7d: f64,
    bleed_phase1_14d: f64,
    bleed_phase2_14d: f64,
    exam_breakdown: ExamScore,
    plan_sig_final: Vec<(String, PlanBucket)>,
}

fn build_baseline_queue(
    strategy: Strategy,
    train_questions: &[QuestionInfo],
    seen_ids: &HashSet<String>,
    budget_mins: u32,
    rng: &mut XorShift64,
) -> Vec<String> {
    let budget_secs = budget_mins.max(10) * 60;
    let mut candidates: Vec<&QuestionInfo> = train_questions.iter().collect();
    match strategy {
        Strategy::Random => {
            // Prefer unseen, shuffle within each group deterministically.
            let mut unseen: Vec<&QuestionInfo> = candidates
                .iter()
                .copied()
                .filter(|q| !seen_ids.contains(&q.id))
                .collect();
            let mut seen: Vec<&QuestionInfo> = candidates
                .into_iter()
                .filter(|q| seen_ids.contains(&q.id))
                .collect();
            rng.shuffle(&mut unseen);
            rng.shuffle(&mut seen);
            unseen.extend(seen);
            candidates = unseen;
        }
        Strategy::NewestFifo => {
            candidates.sort_by(|a, b| {
                let sa = seen_ids.contains(&a.id);
                let sb = seen_ids.contains(&b.id);
                sa.cmp(&sb)
                    .then_with(|| b.year.cmp(&a.year))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        _ => unreachable!(),
    }
    let mut out = Vec::new();
    let mut used = 0u32;
    for q in candidates {
        if used + q.expected_secs > budget_secs && used > 0 {
            continue;
        }
        if used + q.expected_secs <= budget_secs || used == 0 {
            used += q.expected_secs;
            out.push(q.id.clone());
        }
        if used >= budget_secs {
            break;
        }
    }
    out
}

fn plan_sig(plan: &DailyPlan) -> Vec<(String, PlanBucket)> {
    plan.items
        .iter()
        .map(|i| (i.item_id.clone(), i.bucket))
        .collect()
}

fn compute_ece(pairs: &[(f64, bool)]) -> (f64, f64) {
    if pairs.is_empty() {
        return (0.0, 0.0);
    }
    let brier = pairs
        .iter()
        .map(|(p, ok)| {
            let y = if *ok { 1.0 } else { 0.0 };
            (p - y) * (p - y)
        })
        .sum::<f64>()
        / pairs.len() as f64;
    let mut bins = [(0usize, 0.0f64, 0.0f64); 10];
    for &(p, ok) in pairs {
        let idx = ((p * 10.0).floor() as usize).min(9);
        bins[idx].0 += 1;
        bins[idx].1 += p;
        if ok {
            bins[idx].2 += 1.0;
        }
    }
    let ece = bins
        .iter()
        .filter(|b| b.0 > 0)
        .map(|b| {
            let n = b.0 as f64;
            ((b.2 / n) - (b.1 / n)).abs() * (n / pairs.len() as f64)
        })
        .sum();
    (brier, ece)
}

fn take_mock_exam(
    learner: &Learner,
    split: &CorpusSplit,
    exam_day: f64,
    rng: &mut XorShift64,
) -> ExamScore {
    let eff = learner.eff_thetas(&split.topics, exam_day);
    let mut score = ExamScore::default();
    let mut no_skip_rng = XorShift64(rng.0 ^ 0x51C1_0000_BEEF);
    for q in &split.exam_questions {
        let (resp, _, _, _, _) = learner.answer_question(q, &eff, exam_day, false, false, rng);
        let (_, _, delta) = grade_response(&q.answer, &resp, q.marks, q.neg_marks);
        score.net_marks += delta;
        *score.by_domain.entry(q.domain.clone()).or_default() += delta;
        let qt = match q.q_type {
            QuestionType::Mcq => "MCQ",
            QuestionType::Msq => "MSQ",
            QuestionType::Nat => "NAT",
        };
        *score.by_qtype.entry(qt).or_default() += delta;

        // Counterfactual with no skipping to quantify Skip EV marks saved.
        let (ns_resp, _, _, _, _) =
            learner.answer_question(q, &eff, exam_day, false, true, &mut no_skip_rng);
        let (_, _, ns_delta) = grade_response(&q.answer, &ns_resp, q.marks, q.neg_marks);
        score.no_skip_net_marks += ns_delta;
    }
    score
}

/// Rao-Blackwellized expected mock exam score E[score | theta_exam].
/// Analytically integrates out answer Bernoulli noise and Gaussian skip-decision noise
/// (strictly lower variance and unbiased by the Law of Total Variance).
fn take_mock_exam_expected(learner: &Learner, split: &CorpusSplit, exam_day: f64) -> ExamScore {
    let eff = learner.eff_thetas(&split.topics, exam_day);
    let mut score = ExamScore::default();
    for q in &split.exam_questions {
        let topic_eff = eff.get(&q.topic_id).copied().unwrap_or(0.25);
        let type_skill = match q.q_type {
            QuestionType::Mcq => 1.0,
            QuestionType::Msq => learner.msq_skill,
            QuestionType::Nat => learner.nat_calc_skill,
        };
        let diff_factor = match q.difficulty {
            1 | 2 => 1.08,
            3 => 1.0,
            _ => 0.90,
        };
        let p_know = (topic_eff * type_skill * diff_factor).clamp(0.02, 0.95);
        let guess_rate = match q.q_type {
            QuestionType::Mcq => 0.25,
            QuestionType::Msq => 0.067,
            QuestionType::Nat => 0.0,
        };
        let p_correct = p_know + (1.0 - p_know) * guess_rate;
        let expected_if_attempted =
            f64::from(q.marks) * p_correct + q.neg_marks * (1.0 - p_correct);
        let p_skip = if q.q_type == QuestionType::Mcq
            && q.neg_marks < 0.0
            && learner.skip_threshold > 0.0
        {
            std_normal_cdf((learner.skip_threshold - (p_know + learner.calibration_bias)) / 0.13)
        } else {
            0.0
        };
        let exp_mark = (1.0 - p_skip) * expected_if_attempted;
        score.net_marks += exp_mark;
        score.no_skip_net_marks += expected_if_attempted;
        *score.by_domain.entry(q.domain.clone()).or_default() += exp_mark;
        let qt = match q.q_type {
            QuestionType::Mcq => "MCQ",
            QuestionType::Msq => "MSQ",
            QuestionType::Nat => "NAT",
        };
        *score.by_qtype.entry(qt).or_default() += exp_mark;
    }
    score
}

fn run_single_sim(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    focus_domains: &[&str],
    verify_replay: bool,
) -> SimMetrics {
    run_single_sim_cfg(
        split,
        archetype,
        strategy,
        budget_mins,
        seed,
        focus_domains,
        verify_replay,
        &SchedulerConfig::DEFAULT,
        ForgettingLaw::WixtedPowerLaw,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_single_sim_cfg(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    focus_domains: &[&str],
    verify_replay: bool,
    cfg: &SchedulerConfig,
    law: ForgettingLaw,
) -> SimMetrics {
    let dir = TempDirGuard::new("sim_run");
    let user_path = dir.path().join("user_state.db");
    let mut eng = StorageEngine::open(&user_path, &split.train_db_path, "exam_sim".into()).unwrap();
    if !verify_replay {
        // Scratch simulation DB: avoid 100k+ fsyncs per sweep while keeping replay test durable.
        eng.conn.execute_batch("PRAGMA synchronous = OFF;").unwrap();
    }
    let fsrs = FSRS::default();
    let mut rng_init = XorShift64(seed ^ 0x1111_0001);
    let mut rng_baseline = XorShift64(seed ^ 0xB45E_0001);
    let mut learner = Learner::new(archetype, law, &split.topics, &mut rng_init);

    if !focus_domains.is_empty() {
        let json = serde_json::to_string(focus_domains).unwrap();
        eng.record_event(
            1_766_000_000_000,
            &SyncEventPayload::PrefUpdated {
                key: "focus_subjects".into(),
                val_json: json,
            },
        )
        .unwrap();
    }

    let q_by_id: HashMap<&str, &QuestionInfo> = split
        .train_questions
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();
    let seen_2020_total = split
        .train_questions
        .iter()
        .filter(|q| q.year >= 2020)
        .count();

    let total_days = archetype.days();
    let base_ms = 1_766_000_000_000i64;
    let exam_ms = base_ms + total_days * MS_PER_DAY_MS;
    let mut metrics = SimMetrics::default();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_2020_ids: HashSet<String> = HashSet::new();
    let mut seen_topics: HashSet<String> = HashSet::new();
    let mut calibration_pairs: Vec<(f64, bool)> = Vec::new();
    let mut recent_fm_recovered: HashMap<String, usize> = HashMap::new(); // consecutive Correct+SURE after FM
    let mut fm_flagged_items: HashSet<String> = HashSet::new();
    let mut error_topics_7d: Vec<(i64, String)> = Vec::new();
    let mut first_gap_day: Option<(i64, String)> = None;

    for day in 0..total_days {
        let now_ms = base_ms + day * MS_PER_DAY_MS;
        let days_left = total_days - day;

        // Archetype phase transitions (adaptive coaching / skill phases).
        match (archetype, day) {
            (Archetype::RecklessGuesser, 20) => {
                // Learner responds to SkipDiscipline coaching by adopting skip threshold.
                learner.skip_threshold = 0.30;
            }
            (Archetype::MsqWeakCalcSloppy, 21) => {
                // Phase 2: MSQ stabilized, learner hits NAT calculation slips.
                learner.msq_skill = 0.90;
                learner.nat_calc_skill = 0.25;
            }
            (Archetype::MsqWeakCalcSloppy, 41) => {
                // Phase 3: disciplined recovery.
                learner.nat_calc_skill = 0.92;
            }
            _ => {}
        }

        // Crammer misses 2 deterministic days per week.
        if matches!(archetype, Archetype::Crammer30mLate) && (day % 7 == 2 || day % 7 == 5) {
            continue;
        }

        // Use real production scheduler for Grater & ablations (via distant exam_ms for NoRatchetNoClamp).
        let eff_exam_ms = if matches!(strategy, Strategy::GraterNoRatchetNoClamp) {
            now_ms + 365 * MS_PER_DAY_MS
        } else {
            exam_ms
        };

        let mut day_queue: Vec<(String, Option<PlanBucket>)> = Vec::new();
        let mut active_detox: Option<DetoxPrescription> = None;

        match strategy {
            Strategy::Grater | Strategy::GraterNoRatchetNoClamp | Strategy::GraterNaiveGuess => {
                let plan = build_daily_plan_with_config(
                    &eng.conn,
                    &fsrs,
                    budget_mins,
                    now_ms,
                    eff_exam_ms,
                    cfg,
                )
                .expect("daily plan");
                if day == 0 && matches!(strategy, Strategy::Grater) {
                    let repeat = build_daily_plan_with_config(
                        &eng.conn,
                        &fsrs,
                        budget_mins,
                        now_ms,
                        eff_exam_ms,
                        cfg,
                    )
                    .unwrap();
                    assert_eq!(plan_sig(&plan), plan_sig(&repeat), "non-deterministic plan");
                }
                if matches!(strategy, Strategy::Grater) {
                    assert_eq!(
                        plan.target_retention,
                        cfg.retention_policy.target(days_left)
                    );
                    if metrics.retentions_seen.last() != Some(&plan.target_retention) {
                        metrics.retentions_seen.push(plan.target_retention);
                    }
                }
                let est_sum: u32 = plan.items.iter().map(|i| i.est_secs).sum();
                assert!(
                    est_sum <= budget_mins.max(10) * 60,
                    "budget overflow on day {day}: {est_sum}s"
                );
                let uniq: HashSet<&str> = plan.items.iter().map(|i| i.item_id.as_str()).collect();
                assert_eq!(uniq.len(), plan.items.len(), "duplicate item in plan");

                let dash = build_dashboard(&eng.conn, now_ms, 14).unwrap();
                active_detox = Some(dash.recommended_detox);
                if !metrics.detox_seen.contains(&dash.recommended_detox) {
                    metrics.detox_seen.push(dash.recommended_detox);
                }
                if day <= 19 && dash.recommended_detox == DetoxPrescription::SkipDiscipline {
                    metrics.detox_phase1_had_skip = true;
                }
                if day == 19 {
                    metrics.detox_phase1 = Some(dash.recommended_detox);
                    metrics.bleed_phase1_14d = dash.bleed.iter().map(|b| b.marks_bled).sum();
                    metrics.bleed_phase1_7d = eng
                        .conn
                        .query_row(
                            gate_domain::DETOX_METRICS_SQL,
                            params![now_ms - 7 * MS_PER_DAY_MS],
                            |r| r.get::<_, f64>(0),
                        )
                        .unwrap();
                } else if day == 34 {
                    metrics.detox_phase2 = Some(dash.recommended_detox);
                    metrics.bleed_phase2_14d = dash.bleed.iter().map(|b| b.marks_bled).sum();
                    metrics.bleed_phase2_7d = eng
                        .conn
                        .query_row(
                            gate_domain::DETOX_METRICS_SQL,
                            params![now_ms - 7 * MS_PER_DAY_MS],
                            |r| r.get::<_, f64>(0),
                        )
                        .unwrap();
                } else if day == total_days - 1 {
                    metrics.detox_phase3 = Some(dash.recommended_detox);
                    metrics.plan_sig_final = plan_sig(&plan);
                }

                // Track overdue backlog at days 15, 30, 45, 60 (or end).
                let overdue_now: usize = eng
                    .conn
                    .query_row(
                        "SELECT COUNT(*) FROM fsrs_states WHERE due_at_ms <= ?1",
                        params![now_ms],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap() as usize;
                for (slot, target_day) in [15i64, 30, 45, 59].into_iter().enumerate() {
                    if day == target_day || (total_days == 30 && target_day == 59 && day == 29) {
                        metrics.overdue_days_15_30_45_60[slot] = overdue_now;
                    }
                }

                // Inspect Bucket 1/3/4 telemetry.
                error_topics_7d.retain(|(d, _)| day - *d <= 7);
                let recent_err_topics: HashSet<&str> =
                    error_topics_7d.iter().map(|(_, t)| t.as_str()).collect();
                let wanted_qt = dash.recommended_detox.target_q_type();
                let mut day_topics_seen: HashSet<&str> = HashSet::new();
                for item in &plan.items {
                    let q = q_by_id
                        .get(item.item_id.as_str())
                        .expect("only clean training items may ever be planned");
                    let massed = !day_topics_seen.insert(q.topic_id.as_str());
                    if massed {
                        metrics.same_day_massed_slots += 1;
                    }
                    if seen_ids.contains(&item.item_id) {
                        metrics.repeat_item_slots += 1;
                    }
                    match item.bucket {
                        PlanBucket::DecayRescue => {
                            metrics.b1_slots += 1;
                            if item.rationale.contains("False-mastery")
                                && fm_flagged_items.contains(&item.item_id)
                                && recent_fm_recovered.get(&item.item_id).copied().unwrap_or(0) >= 2
                            {
                                metrics.b1_recovered_fm_slots += 1;
                            }
                        }
                        PlanBucket::RoiFrontier => {
                            metrics.b3_slots += 1;
                            metrics.total_roi_secs += u64::from(item.est_secs);
                            if focus_domains.contains(&q.domain.as_str()) {
                                metrics.focus_roi_secs += u64::from(item.est_secs);
                            }
                        }
                        PlanBucket::Detox => {
                            metrics.b4_slots += 1;
                            metrics.detox_total += 1;
                            if massed {
                                metrics.detox_same_day_massed += 1;
                            }
                            let actual_qt = match q.q_type {
                                QuestionType::Mcq => "MCQ",
                                QuestionType::Msq => "MSQ",
                                QuestionType::Nat => "NAT",
                            };
                            if actual_qt != wanted_qt {
                                metrics.detox_qtype_mismatches += 1;
                            }
                            if recent_err_topics.contains(q.topic_id.as_str()) {
                                metrics.detox_topic_aligned += 1;
                            }
                        }
                        PlanBucket::PrereqRemediation => {
                            metrics.b2_slots += 1;
                        }
                    }
                    day_queue.push((item.item_id.clone(), Some(item.bucket)));
                }
            }
            Strategy::Random | Strategy::NewestFifo => {
                let mut day_topics_seen: HashSet<&str> = HashSet::new();
                for id in build_baseline_queue(
                    strategy,
                    &split.train_questions,
                    &seen_ids,
                    budget_mins,
                    &mut rng_baseline,
                ) {
                    if let Some(q) = q_by_id.get(id.as_str())
                        && !day_topics_seen.insert(q.topic_id.as_str())
                    {
                        metrics.same_day_massed_slots += 1;
                    }
                    if seen_ids.contains(&id) {
                        metrics.repeat_item_slots += 1;
                    }
                    day_queue.push((id, None));
                }
            }
        }

        let eff_thetas = learner.eff_thetas(&split.topics, day as f64);
        for (idx, (qid, _bucket)) in day_queue.into_iter().enumerate() {
            let q = q_by_id[qid.as_str()];
            let ts = now_ms + idx as i64 * 1000;
            let mut rng_ans = crn_answer_rng(seed, day, &q.id);
            let (resp, conf, elapsed_ms, knew, perceived_p) =
                learner.answer_question(q, &eff_thetas, day as f64, true, false, &mut rng_ans);

            let (mut verdict, mut payload) = evaluate_and_schedule_with_policy(
                &eng.conn,
                &fsrs,
                &AttemptRequest {
                    session_id: Some(format!("day_{day:02}")),
                    item_id: &q.id,
                    response: &resp,
                    confidence: conf,
                    elapsed_ms,
                    now_ms: ts,
                    exam_ms: eff_exam_ms,
                },
                cfg.retention_policy,
            )
            .unwrap();

            // NaiveGuess ablation: reward lucky guesses as rating 3 instead of rating 1.
            if matches!(strategy, Strategy::GraterNaiveGuess)
                && verdict.is_correct
                && conf == ConfidenceLevel::Guess
                && let SyncEventPayload::Attempt {
                    ref mut fsrs_rating,
                    ref mut new_stability,
                    ref mut new_stability_fast,
                    ref mut new_difficulty,
                    ref mut next_due_ms,
                    ref prev_state,
                    elapsed_days_f32,
                    ..
                } = payload
            {
                let mem_prev = prev_state.as_ref().map(|s| fsrs::MemoryState {
                    stability: s.stability,
                    stability_fast: s.stability_fast,
                    difficulty: s.difficulty,
                });
                let next = fsrs
                    .next_states_with_elapsed_days(
                        mem_prev,
                        cfg.retention_policy.target(days_left),
                        elapsed_days_f32,
                    )
                    .unwrap()
                    .good;
                *fsrs_rating = 3;
                *new_stability = next.memory.stability;
                *new_stability_fast = next.memory.stability_fast;
                *new_difficulty = next.memory.difficulty;
                let iv = next.interval.max(0.5);
                *next_due_ms = ts + (f64::from(iv) * MS_PER_DAY_MS as f64).round() as i64;
                verdict.fsrs_rating = 3;
                verdict.next_interval_days = iv;
                verdict.next_due_ms = *next_due_ms;
            }

            // Hard exam-clamping assertion for Grater inside 30 days.
            if matches!(strategy, Strategy::Grater) && days_left <= 30 && verdict.fsrs_rating <= 2 {
                let cap = ((days_left as f32) * 0.4).floor().max(1.0);
                assert!(
                    verdict.next_interval_days <= cap + 1e-5,
                    "exam clamp violated on days_left={days_left}: {}",
                    verdict.next_interval_days
                );
            }

            eng.record_event(ts, &payload).unwrap();

            // Error tagging mirrors real user post-mistake behavior.
            if !verdict.is_correct && !verdict.is_skipped {
                let tag = match archetype {
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Nat => {
                        ErrorCategory::SillyCalc
                    }
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Msq => {
                        ErrorCategory::MsqPartial
                    }
                    _ if q.q_type == QuestionType::Nat && rng_ans.gen_range(2) == 0 => {
                        ErrorCategory::SillyCalc
                    }
                    _ => ErrorCategory::ConceptGap,
                };
                eng.record_event(
                    ts + 500,
                    &SyncEventPayload::ErrorTag {
                        attempt_id: verdict.attempt_id.clone(),
                        tag,
                    },
                )
                .unwrap();
                error_topics_7d.push((day, q.topic_id.clone()));
                if tag == ErrorCategory::ConceptGap
                    && first_gap_day.is_none()
                    && let Some(tinfo) = split.topics.get(&q.topic_id)
                    && tinfo
                        .prereqs
                        .iter()
                        .any(|p| split.topics.get(p).is_some_and(|pi| !pi.prereqs.is_empty()))
                {
                    first_gap_day = Some((day, q.topic_id.clone()));
                }
            }

            // Track prereq 1-hop vs 2-hop latency after first 2-hop-capable CONCEPT_GAP.
            if let Some((gday, ref gtopic)) = first_gap_day
                && let Some(tinfo) = split.topics.get(gtopic)
            {
                if metrics.prereq_1hop_hit_day.is_none() && tinfo.prereqs.contains(&q.topic_id) {
                    metrics.prereq_1hop_hit_day = Some(day - gday);
                }
                if metrics.prereq_2hop_hit_day.is_none() {
                    let is_2hop = tinfo.prereqs.iter().any(|p| {
                        split
                            .topics
                            .get(p)
                            .is_some_and(|pi| pi.prereqs.contains(&q.topic_id))
                    });
                    if is_2hop {
                        metrics.prereq_2hop_hit_day = Some(day - gday);
                    }
                }
            }

            // Sticky false_mastery recovery tracking.
            if verdict.false_mastery {
                metrics.false_mastery_total += 1;
                fm_flagged_items.insert(q.id.clone());
                recent_fm_recovered.insert(q.id.clone(), 0);
            } else if fm_flagged_items.contains(&q.id) {
                if verdict.is_correct && conf == ConfidenceLevel::Sure {
                    *recent_fm_recovered.entry(q.id.clone()).or_default() += 1;
                } else {
                    recent_fm_recovered.insert(q.id.clone(), 0);
                }
            }

            if verdict.is_correct && conf == ConfidenceLevel::Guess {
                metrics.lucky_guess_total += 1;
            }
            if !verdict.is_skipped {
                calibration_pairs.push((perceived_p, verdict.is_correct));
            }

            metrics.attempts += 1;
            seen_ids.insert(q.id.clone());
            seen_topics.insert(q.topic_id.clone());
            if q.year >= 2020 {
                seen_2020_ids.insert(q.id.clone());
                if metrics.exhausted_2020_day.is_none()
                    && seen_2020_total > 0
                    && seen_2020_ids.len() >= seen_2020_total
                {
                    metrics.exhausted_2020_day = Some(day);
                }
            } else if metrics.exhausted_2020_day.is_none()
                && matches!(strategy, Strategy::Grater)
                && seen_2020_ids.len() < seen_2020_total
            {
                // Topic ran out of 2020-2026 clean items before global exhaustion.
            }

            learner.learn(
                q,
                day as f64,
                verdict.is_correct,
                verdict.is_skipped,
                knew,
                verdict.false_mastery,
            );
        }

        // Verify replay equivalence after an injected orphan session on mid-prep crash day.
        if verify_replay && day == total_days / 2 {
            eng.record_event(
                now_ms + 900_000,
                &SyncEventPayload::SessionStarted {
                    session_id: "orphan-crash".into(),
                    mode: "DAILY_SPRINT".into(),
                },
            )
            .unwrap();
            let dash_pre = build_dashboard(&eng.conn, now_ms + 950_000, 14).unwrap();
            let plan_pre = build_daily_plan_with_config(
                &eng.conn,
                &fsrs,
                budget_mins,
                now_ms + 950_000,
                eff_exam_ms,
                cfg,
            )
            .unwrap();
            // Reopen from disk + replay full event log.
            drop(eng);
            eng = StorageEngine::open(&user_path, &split.train_db_path, "exam_sim".into()).unwrap();
            eng.replay_all_events().unwrap();
            let dash_post = build_dashboard(&eng.conn, now_ms + 950_000, 14).unwrap();
            let plan_post = build_daily_plan_with_config(
                &eng.conn,
                &fsrs,
                budget_mins,
                now_ms + 950_000,
                eff_exam_ms,
                cfg,
            )
            .unwrap();
            assert_eq!(dash_pre, dash_post, "dashboard diverged after crash+replay");
            assert_eq!(plan_pre, plan_post, "plan diverged after crash+replay");
        }
        let _ = active_detox;
    }

    // Coverage & exam-morning recall evaluation (held-out unseen paper).
    metrics.unique_items = seen_ids.len();
    let total_w: f64 = split.topics.values().map(|t| t.cs_weight).sum();
    let covered_w: f64 = seen_topics
        .iter()
        .filter_map(|id| split.topics.get(id))
        .map(|t| t.cs_weight)
        .sum();
    metrics.syllabus_cov_pct = if total_w > 0.0 {
        100.0 * covered_w / total_w
    } else {
        0.0
    };
    metrics.weighted_exam_recall = learner.weighted_recall(&split.topics, total_days as f64);
    let eff_exam = learner.eff_thetas(&split.topics, total_days as f64);
    if !seen_topics.is_empty() {
        metrics.seen_topic_recall = seen_topics
            .iter()
            .map(|t| eff_exam.get(t).copied().unwrap_or(0.0))
            .sum::<f64>()
            / seen_topics.len() as f64;
    }

    let (brier, ece) = compute_ece(&calibration_pairs);
    metrics.brier_score = brier;
    metrics.ece = ece;

    let exam_score = take_mock_exam_expected(&learner, split, total_days as f64);
    metrics.mock_score = exam_score.net_marks;
    metrics.skip_ev_gain = exam_score.net_marks - exam_score.no_skip_net_marks;
    metrics.exam_breakdown = exam_score;
    metrics
}

/// Fast pure-Rust in-memory surrogate sharing the exact `score_and_select_plan`,
/// `advance_topic_memory`, and `delta_r_at_exam` core (zero SQLite overhead per tick).
fn run_surrogate_sim(
    split: &CorpusSplit,
    archetype: Archetype,
    strategy: Strategy,
    budget_mins: u32,
    seed: u64,
    cfg: &SchedulerConfig,
    law: ForgettingLaw,
) -> (
    f64, /*mock_score*/
    f64, /*cov_pct*/
    f64, /*massed_pct*/
) {
    struct SurrAttempt {
        ts: i64,
        topic_id: String,
        q_type: QuestionType,
        marks: u8,
        score_delta: f64,
        is_correct: bool,
        is_skipped: bool,
        confidence: ConfidenceLevel,
        error_tag: Option<ErrorCategory>,
        elapsed_ms: u64,
        expected_ms: u64,
    }

    let fsrs = FSRS::default();
    let mut rng_init = XorShift64(seed ^ 0x1111_0001);
    let mut rng_baseline = XorShift64(seed ^ 0xB45E_0001);
    let mut learner = Learner::new(archetype, law, &split.topics, &mut rng_init);
    let q_by_id: HashMap<&str, &QuestionInfo> = split
        .train_questions
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();

    let total_days = archetype.days();
    let base_ms = 1_766_000_000_000i64;
    let exam_ms = base_ms + total_days * MS_PER_DAY_MS;
    let mut item_states: HashMap<&str, (MemoryState, i64, bool, u8)> = HashMap::new(); // (mem, last_ms, fm_sticky, fm_ok_streak)
    let mut topic_states: HashMap<&str, TopicFsrsState> = HashMap::new();
    let mut attempts: Vec<SurrAttempt> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_topics: HashSet<&str> = HashSet::new();
    let mut total_slots = 0usize;
    let mut massed_slots = 0usize;

    for day in 0..total_days {
        let now_ms = base_ms + day * MS_PER_DAY_MS;
        let days_left = total_days - day;
        match (archetype, day) {
            (Archetype::RecklessGuesser, 20) => learner.skip_threshold = 0.30,
            (Archetype::MsqWeakCalcSloppy, 21) => {
                learner.msq_skill = 0.90;
                learner.nat_calc_skill = 0.25;
            }
            (Archetype::MsqWeakCalcSloppy, 41) => learner.nat_calc_skill = 0.92,
            _ => {}
        }
        if matches!(archetype, Archetype::Crammer30mLate) && (day % 7 == 2 || day % 7 == 5) {
            continue;
        }
        let since_7d = now_ms - 7 * MS_PER_DAY_MS;
        attempts.retain(|a| a.ts >= since_7d);

        let queue: Vec<String> = match strategy {
            Strategy::Grater => {
                let desired_r = cfg.retention_policy.target(days_left);
                let mut topic_inputs: HashMap<String, TopicPlanInput> =
                    HashMap::with_capacity(split.topics.len());
                for (tid, info) in &split.topics {
                    if info.cs_weight <= 0.0 {
                        continue;
                    }
                    let (r_now, delta_r_exam) = topic_delta_r_at_exam(
                        &fsrs,
                        topic_states.get(tid.as_str()).copied(),
                        now_ms,
                        days_left,
                    );
                    topic_inputs.insert(
                        tid.clone(),
                        TopicPlanInput {
                            domain: info.domain.clone(),
                            cs_weight: info.cs_weight,
                            est_study_mins: info.est_study_mins,
                            focus_boosted: false,
                            prereq_boost: 0.0,
                            prereq_for: None,
                            prereq_label: "Foundation drill",
                            r_now,
                            delta_r_exam,
                        },
                    );
                }
                let mut gaps: HashSet<&str> = HashSet::new();
                for a in &attempts {
                    if a.error_tag == Some(ErrorCategory::ConceptGap) {
                        gaps.insert(a.topic_id.as_str());
                    }
                }
                for g in gaps {
                    if let Some(info) = split.topics.get(g) {
                        for p1 in &info.prereqs {
                            let p1_r = topic_inputs.get(p1).map_or(0.0, |t| t.r_now);
                            if p1_r >= 0.75 {
                                continue;
                            }
                            if let Some(p1_info) = split.topics.get(p1) {
                                for p2 in &p1_info.prereqs {
                                    if p2 != g
                                        && topic_inputs.get(p2).is_some_and(|t| t.r_now < 0.50)
                                        && let Some(ti) = topic_inputs.get_mut(p2)
                                        && cfg.prereq_2hop_boost > ti.prereq_boost
                                    {
                                        ti.prereq_boost = cfg.prereq_2hop_boost;
                                        ti.prereq_for = Some(g.to_string());
                                        ti.prereq_label = "Deep foundation drill";
                                    }
                                }
                            }
                            if let Some(ti) = topic_inputs.get_mut(p1)
                                && cfg.prereq_1hop_boost > ti.prereq_boost
                            {
                                ti.prereq_boost = cfg.prereq_1hop_boost;
                                ti.prereq_for = Some(g.to_string());
                                ti.prereq_label = "Foundation drill";
                            }
                        }
                    }
                }

                let mut dm = DetoxMetrics::default();
                let mut msq_ok = 0i64;
                for a in &attempts {
                    if a.is_skipped {
                        continue;
                    }
                    if a.score_delta < 0.0 {
                        dm.total_bleed += -a.score_delta;
                        if a.confidence == ConfidenceLevel::Guess {
                            dm.reckless_wrong += 1;
                        }
                    }
                    match a.q_type {
                        QuestionType::Mcq => {
                            dm.mcq_n += 1;
                            dm.mcq_marks_possible += f64::from(a.marks);
                        }
                        QuestionType::Msq => {
                            dm.msq_n += 1;
                            if a.is_correct {
                                msq_ok += 1;
                            }
                        }
                        QuestionType::Nat => {}
                    }
                    if !a.is_correct {
                        dm.wrong_n += 1;
                        if a.error_tag == Some(ErrorCategory::SillyCalc) {
                            dm.calc_errs += 1;
                        }
                    }
                }
                dm.msq_acc = if dm.msq_n > 0 {
                    msq_ok as f64 / dm.msq_n as f64
                } else {
                    1.0
                };
                let prescription = classify_detox(&dm);
                let target_q_type = match prescription {
                    DetoxPrescription::MsqDeconstructor => QuestionType::Msq,
                    DetoxPrescription::CalcSprint => QuestionType::Nat,
                    DetoxPrescription::SkipDiscipline | DetoxPrescription::SpeedLadder => {
                        QuestionType::Mcq
                    }
                };
                let mut cmap: HashMap<&str, f64> = HashMap::new();
                for a in &attempts {
                    if a.is_skipped {
                        continue;
                    }
                    let v = match prescription {
                        DetoxPrescription::SkipDiscipline if a.score_delta < 0.0 => -a.score_delta,
                        DetoxPrescription::MsqDeconstructor
                            if a.q_type == QuestionType::Msq && !a.is_correct =>
                        {
                            1.0
                        }
                        DetoxPrescription::CalcSprint
                            if a.error_tag == Some(ErrorCategory::SillyCalc) =>
                        {
                            1.0
                        }
                        DetoxPrescription::SpeedLadder
                            if a.expected_ms > 0 && a.elapsed_ms * 10 > a.expected_ms * 11 =>
                        {
                            1.0
                        }
                        _ => 0.0,
                    };
                    if v > 0.0 {
                        *cmap.entry(a.topic_id.as_str()).or_default() += v;
                    }
                }
                let mut culprits: Vec<(&str, f64)> = cmap.into_iter().collect();
                culprits.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));

                let mut candidates = Vec::with_capacity(split.train_questions.len());
                for q in &split.train_questions {
                    if !topic_inputs.contains_key(&q.topic_id) {
                        continue;
                    }
                    let (is_seen, elapsed, r_now, delta, active_fm) =
                        match item_states.get(q.id.as_str()) {
                            Some(&(ms, last_ms, fm_sticky, streak)) => {
                                let el = ((now_ms.saturating_sub(last_ms) as f32)
                                    / (MS_PER_DAY_MS as f32))
                                    .max(0.0);
                                let fm = fm_sticky && streak < 2;
                                let (rn, dl) = if fm || el >= 0.75 {
                                    delta_r_at_exam(&fsrs, ms, el, days_left, desired_r)
                                } else {
                                    (fsrs.current_retrievability(ms, el).clamp(0.0, 1.0), 0.0)
                                };
                                (true, el, rn, dl, fm)
                            }
                            None => (false, 0.0, 0.0, 0.0, false),
                        };
                    candidates.push(ItemPlanInput {
                        item_id: q.id.clone(),
                        topic_id: q.topic_id.clone(),
                        domain: q.domain.clone(),
                        q_type: q.q_type,
                        year: q.year,
                        est_secs: q.expected_secs,
                        is_seen,
                        item_elapsed_days: elapsed,
                        r_item_now: r_now,
                        delta_r_item_exam: delta,
                        active_fm,
                    });
                }
                let detox = DetoxPlanInput {
                    prescription,
                    target_q_type,
                    reason: String::new(),
                    culprit_topics: culprits.into_iter().map(|(t, _)| t.to_string()).collect(),
                };
                score_and_select_plan(
                    cfg,
                    budget_mins,
                    days_left,
                    desired_r,
                    &topic_inputs,
                    &candidates,
                    &detox,
                )
                .items
                .into_iter()
                .map(|i| i.item_id)
                .collect()
            }
            Strategy::Random | Strategy::NewestFifo => build_baseline_queue(
                strategy,
                &split.train_questions,
                &seen_ids,
                budget_mins,
                &mut rng_baseline,
            ),
            _ => unreachable!(),
        };

        let eff_thetas = learner.eff_thetas(&split.topics, day as f64);
        let mut day_topics: HashSet<&str> = HashSet::new();
        for (idx, qid) in queue.into_iter().enumerate() {
            let q = q_by_id[qid.as_str()];
            total_slots += 1;
            if !day_topics.insert(q.topic_id.as_str()) {
                massed_slots += 1;
            }
            let ts = now_ms + idx as i64 * 1000;
            let mut rng_ans = crn_answer_rng(seed, day, &q.id);
            let (resp, conf, elapsed_ms, knew, _) =
                learner.answer_question(q, &eff_thetas, day as f64, true, false, &mut rng_ans);
            let (is_correct, is_skipped, score_delta) =
                grade_response(&q.answer, &resp, q.marks, q.neg_marks);
            let expected_ms = u64::from(q.expected_secs) * 1000;
            let (fsrs_rating, false_mastery) = if is_skipped {
                (1, false)
            } else {
                auto_fsrs_rating(is_correct, conf, elapsed_ms, expected_ms)
            };
            let prev = item_states.get(q.id.as_str()).copied();
            let (prev_mem, el_days, fm_sticky, streak) = match prev {
                Some((ms, last_ms, fm, st)) => (
                    Some(ms),
                    ((ts.saturating_sub(last_ms) as f32) / (MS_PER_DAY_MS as f32)).max(0.0),
                    fm,
                    st,
                ),
                None => (None, 0.0, false, 0),
            };
            let desired_r = cfg.retention_policy.target(days_left);
            if let Ok(next) = fsrs.next_states_with_elapsed_days(prev_mem, desired_r, el_days) {
                let chosen = match fsrs_rating {
                    1 => next.again,
                    2 => next.hard,
                    3 => next.good,
                    _ => next.easy,
                };
                let next_fm = fm_sticky || false_mastery;
                let next_streak = if is_skipped {
                    streak
                } else if is_correct && conf == ConfidenceLevel::Sure {
                    streak.saturating_add(1)
                } else {
                    0
                };
                item_states.insert(q.id.as_str(), (chosen.memory, ts, next_fm, next_streak));
            }
            if !is_skipped {
                let next_t = advance_topic_memory(
                    &fsrs,
                    topic_states.get(q.topic_id.as_str()).copied(),
                    ts,
                    fsrs_rating,
                    is_correct,
                )
                .unwrap();
                topic_states.insert(q.topic_id.as_str(), next_t);
            }
            let error_tag = if !is_correct && !is_skipped {
                Some(match archetype {
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Nat => {
                        ErrorCategory::SillyCalc
                    }
                    Archetype::MsqWeakCalcSloppy if q.q_type == QuestionType::Msq => {
                        ErrorCategory::MsqPartial
                    }
                    _ if q.q_type == QuestionType::Nat && rng_ans.gen_range(2) == 0 => {
                        ErrorCategory::SillyCalc
                    }
                    _ => ErrorCategory::ConceptGap,
                })
            } else {
                None
            };
            attempts.push(SurrAttempt {
                ts,
                topic_id: q.topic_id.clone(),
                q_type: q.q_type,
                marks: q.marks,
                score_delta,
                is_correct,
                is_skipped,
                confidence: conf,
                error_tag,
                elapsed_ms,
                expected_ms,
            });
            seen_ids.insert(q.id.clone());
            seen_topics.insert(q.topic_id.as_str());
            learner.learn(q, day as f64, is_correct, is_skipped, knew, false_mastery);
        }
        let _ = exam_ms;
    }

    let total_w: f64 = split.topics.values().map(|t| t.cs_weight).sum();
    let covered_w: f64 = seen_topics
        .iter()
        .filter_map(|id| split.topics.get(*id))
        .map(|t| t.cs_weight)
        .sum();
    let cov = if total_w > 0.0 {
        100.0 * covered_w / total_w
    } else {
        0.0
    };
    let massed_pct = if total_slots > 0 {
        100.0 * massed_slots as f64 / total_slots as f64
    } else {
        0.0
    };
    let score = take_mock_exam_expected(&learner, split, total_days as f64).net_marks;
    (score, cov, massed_pct)
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

fn stddev(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean(xs);
    (xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / xs.len() as f64).sqrt()
}

// ---------- Parallel execution helper ----------

fn run_jobs_parallel<T: Send, F: Fn(usize) -> T + Sync>(count: usize, f: F) -> Vec<T> {
    let workers = std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .min(count.max(1));
    if workers <= 1 || count <= 1 {
        return (0..count).map(&f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<T>> = (0..count).map(|_| None).collect();
    let f_ref = &f;
    let next_ref = &next;
    let mut buckets: Vec<Vec<(usize, T)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if idx >= count {
                            break;
                        }
                        local.push((idx, f_ref(idx)));
                    }
                    local
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for local in buckets.drain(..) {
        for (idx, val) in local {
            out[idx] = Some(val);
        }
    }
    out.into_iter().map(Option::unwrap).collect()
}

// ---------- Default fast CI-safe suite ----------

#[test]
fn exam_prep_invariants_and_telemetry() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let seed = 0x1111_u64;
    let archetypes = [
        Archetype::BalancedDisciplined,
        Archetype::OverconfidentFalseMaster,
        Archetype::PrereqGapStudent,
        Archetype::Crammer30mLate,
    ];
    let strategies = [Strategy::Grater, Strategy::Random, Strategy::NewestFifo];
    let jobs: Vec<(Archetype, Strategy)> = archetypes
        .into_iter()
        .flat_map(|a| strategies.into_iter().map(move |s| (a, s)))
        .collect();
    let results = run_jobs_parallel(jobs.len(), |i| {
        let (archetype, strategy) = jobs[i];
        run_single_sim(
            &split,
            archetype,
            strategy,
            archetype.default_budget_mins(),
            seed.wrapping_add((archetype as u64) * 1009),
            &[],
            matches!(strategy, Strategy::Grater)
                && matches!(archetype, Archetype::BalancedDisciplined),
        )
    });

    println!(
        "\n=== Exam-Prep Outcome Telemetry ({}, {} exam Qs / 100m, {} train Qs) ===",
        split.source_label,
        split.exam_questions.len(),
        split.train_questions.len(),
    );
    println!(
        "{:<26} {:<20} {:>8} {:>9} {:>8} {:>7} {:>7} {:>7}",
        "archetype", "strategy", "mock/100", "recall", "cov%", "skipEV", "brier", "ece"
    );

    for ((archetype, strategy), m) in jobs.into_iter().zip(results) {
        println!(
            "{:<26} {:<20} {:>8.1} {:>8.1}% {:>7.1}% {:>+6.2} {:>7.3} {:>7.3}",
            archetype.name(),
            strategy.name(),
            m.mock_score,
            m.weighted_exam_recall * 100.0,
            m.syllabus_cov_pct,
            m.skip_ev_gain,
            m.brier_score,
            m.ece,
        );
        if matches!(strategy, Strategy::Grater) {
            let fm_drag = if m.b1_slots > 0 {
                100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64
            } else {
                0.0
            };
            let detox_overlap = if m.detox_total > 0 {
                100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64
            } else {
                0.0
            };
            println!(
                "  [telemetry] ret={:?} detox={:?} fm_drag={:.1}% ({}/{}) overlap={:.1}% buckets=[{},{},{},{}] massed={}/{} (detox={}/{}) repeats={} overdue={:?} 2020_exhaust={:?} 1hop={:?}d 2hop={:?}d",
                m.retentions_seen,
                m.detox_seen,
                fm_drag,
                m.b1_recovered_fm_slots,
                m.b1_slots,
                detox_overlap,
                m.b1_slots,
                m.b2_slots,
                m.b3_slots,
                m.b4_slots,
                m.same_day_massed_slots,
                m.attempts,
                m.detox_same_day_massed,
                m.detox_total,
                m.repeat_item_slots,
                m.overdue_days_15_30_45_60,
                m.exhausted_2020_day,
                m.prereq_1hop_hit_day,
                m.prereq_2hop_hit_day,
            );
            assert_eq!(m.detox_qtype_mismatches, 0, "detox q_type mismatch");
            assert!(
                !m.retentions_seen.is_empty(),
                "{}: missing retention telemetry",
                archetype.name()
            );
            assert!(
                fm_drag == 0.0,
                "{}: expected zero recovered FM override drag, got {fm_drag:.1}% ({}/{})",
                archetype.name(),
                m.b1_recovered_fm_slots,
                m.b1_slots
            );
            if matches!(archetype, Archetype::OverconfidentFalseMaster) {
                assert!(m.false_mastery_total > 0 && m.b1_slots > 0);
            }
        }
    }
}

#[test]
fn detox_bleed_drop_and_focus_boost_outcomes() {
    let split = prepare_corpus_split(0x2027_0207_9999_AAAA);

    // Run all 4 independent scenarios in parallel across CPU cores.
    let res = run_jobs_parallel(4, |i| match i {
        0 => run_single_sim(
            &split,
            Archetype::RecklessGuesser,
            Strategy::Grater,
            60,
            0x51C1_2027,
            &[],
            false,
        ),
        1 => run_single_sim(
            &split,
            Archetype::MsqWeakCalcSloppy,
            Strategy::Grater,
            60,
            0x4A5C_0A1C,
            &[],
            false,
        ),
        2 => run_single_sim(
            &split,
            Archetype::FocusBoostStudent,
            Strategy::Grater,
            60,
            0xF0C5_0001,
            &[],
            false,
        ),
        _ => run_single_sim(
            &split,
            Archetype::FocusBoostStudent,
            Strategy::Grater,
            60,
            0xF0C5_0001,
            &["os", "coa"],
            false,
        ),
    });
    let rg = &res[0];
    let mc = &res[1];
    let no_focus = &res[2];
    let with_focus = &res[3];

    println!(
        "[detox_feedback] reckless_guesser phase1={:?} (had_skip={}, 7d={:.2}, 14d={:.2}) phase2={:?} (7d={:.2}, 14d={:.2}) seen={:?} aligned={}/{} lucky_guesses={} skip_ev={:+.2}",
        rg.detox_phase1,
        rg.detox_phase1_had_skip,
        rg.bleed_phase1_7d,
        rg.bleed_phase1_14d,
        rg.detox_phase2,
        rg.bleed_phase2_7d,
        rg.bleed_phase2_14d,
        rg.detox_seen,
        rg.detox_topic_aligned,
        rg.detox_total,
        rg.lucky_guess_total,
        rg.skip_ev_gain,
    );
    assert!(
        rg.detox_phase1_had_skip,
        "expected SkipDiscipline during reckless phase 1 (days 0..=19), saw {:?}",
        rg.detox_seen
    );
    assert!(
        rg.bleed_phase2_7d < rg.bleed_phase1_7d,
        "expected 7d bleed drop after adopting skip discipline: {} -> {}",
        rg.bleed_phase1_7d,
        rg.bleed_phase2_7d
    );
    assert_eq!(rg.detox_qtype_mismatches, 0);

    println!(
        "[detox_feedback] msq_calc phase1={:?} (7d={:.2}) phase2={:?} (7d={:.2}) phase3={:?} (14d={:.2}) seen={:?} aligned={}/{}",
        mc.detox_phase1,
        mc.bleed_phase1_7d,
        mc.detox_phase2,
        mc.bleed_phase2_7d,
        mc.detox_phase3,
        mc.bleed_phase2_14d,
        mc.detox_seen,
        mc.detox_topic_aligned,
        mc.detox_total,
    );
    assert_eq!(mc.detox_qtype_mismatches, 0);

    let share_no = no_focus.focus_roi_secs as f64 / no_focus.total_roi_secs.max(1) as f64;
    let share_yes = with_focus.focus_roi_secs as f64 / with_focus.total_roi_secs.max(1) as f64;
    println!(
        "[focus_boost] os+coa ROI share: baseline={:.1}% vs focused={:.1}% (raw query_roi verified separately)",
        share_no * 100.0,
        share_yes * 100.0,
    );
    assert!(
        share_yes > share_no,
        "expected focus_subjects boost to raise os+coa ROI share: {share_yes:.3} <= {share_no:.3}"
    );

    // Verify anti-lucky-guess mastery exclusion & raw query_roi directly on a fresh DB.
    let check_dir = TempDirGuard::new("roi_raw_check");
    let mut eng = StorageEngine::open(
        &check_dir.path().join("u.db"),
        &split.train_db_path,
        "dev".into(),
    )
    .unwrap();
    let now = 1_766_000_000_000i64;
    let q0 = split.train_questions[0].clone();
    let correct_resp = match &q0.answer {
        AnswerSpec::Mcq { alternatives } => UserResponse::Mcq {
            idx: alternatives[0],
        },
        AnswerSpec::Msq { alternatives } => UserResponse::Msq {
            mask: alternatives[0],
        },
        AnswerSpec::Nat { ranges } => UserResponse::Nat { value: ranges[0].0 },
    };
    let (v, p) = evaluate_and_schedule(
        &eng.conn,
        &FSRS::default(),
        &AttemptRequest {
            session_id: None,
            item_id: &q0.id,
            response: &correct_resp,
            confidence: ConfidenceLevel::Guess,
            elapsed_ms: 20_000,
            now_ms: now,
            exam_ms: now + 45 * MS_PER_DAY_MS,
        },
    )
    .unwrap();
    assert_eq!(v.fsrs_rating, 1, "lucky guess must stay rating 1");
    eng.record_event(now, &p).unwrap();
    let roi = query_roi(&eng.conn, now, 60).unwrap();
    let row = roi.iter().find(|r| r.topic_id == q0.topic_id).unwrap();
    assert_eq!(
        row.mastery, 0.0,
        "lucky guess must not inflate topic mastery"
    );

    // Verify focus_subjects does NOT distort raw query_roi order.
    let raw_before: Vec<String> = roi.iter().map(|r| r.topic_id.clone()).collect();
    eng.record_event(
        now + 1000,
        &SyncEventPayload::PrefUpdated {
            key: "focus_subjects".into(),
            val_json: r#"["cd","dl"]"#.into(),
        },
    )
    .unwrap();
    let raw_after: Vec<String> = query_roi(&eng.conn, now, 60)
        .unwrap()
        .into_iter()
        .map(|r| r.topic_id)
        .collect();
    assert_eq!(raw_before, raw_after);
    let _ = split.is_real_corpus;
}

// ---------- Enforced exam-prep gap regression tests ----------

#[test]
fn gap_skip_discipline_shadowing_and_detox_exit() {
    let split = prepare_corpus_split(0x2027_0207_9999_AAAA);
    let rg = run_single_sim(
        &split,
        Archetype::RecklessGuesser,
        Strategy::Grater,
        60,
        0x51C1_2027,
        &[],
        false,
    );
    assert_ne!(
        rg.detox_phase2,
        Some(DetoxPrescription::SkipDiscipline),
        "bleed dropped {:.2} -> {:.2} (7d) yet SkipDiscipline stayed permanently stuck",
        rg.bleed_phase1_7d,
        rg.bleed_phase2_7d
    );
    let mc = run_single_sim(
        &split,
        Archetype::MsqWeakCalcSloppy,
        Strategy::Grater,
        60,
        0x4A5C_0A1C,
        &[],
        false,
    );
    assert!(
        mc.detox_seen.contains(&DetoxPrescription::MsqDeconstructor)
            && mc.detox_seen.contains(&DetoxPrescription::CalcSprint),
        "expected both MsqDeconstructor and CalcSprint, saw {:?}",
        mc.detox_seen
    );
}

#[test]
fn gap_crammer_30m_coverage_vs_fifo() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let g = run_single_sim(
        &split,
        Archetype::Crammer30mLate,
        Strategy::Grater,
        30,
        0xCAFE_3030,
        &[],
        false,
    );
    let f = run_single_sim(
        &split,
        Archetype::Crammer30mLate,
        Strategy::NewestFifo,
        30,
        0xCAFE_3030,
        &[],
        false,
    );
    assert!(
        g.syllabus_cov_pct > f.syllabus_cov_pct,
        "crammer_30m_late coverage: grater {:.1}% <= newest_fifo {:.1}% (overdue={:?})",
        g.syllabus_cov_pct,
        f.syllabus_cov_pct,
        g.overdue_days_15_30_45_60
    );
}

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
    let mistakes = get_mistakes(14, None, 50).unwrap();
    let tagged = get_mistakes(14, Some("CONCEPT_GAP".into()), 50).unwrap();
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

// ---------- Exhaustive 20-seed x 4-budget sweep (`make sim-exam`) ----------

#[test]
fn rao_blackwell_matches_monte_carlo_mock() {
    let split = prepare_corpus_split(0x2027_0207_1337_BEEF);
    let mut rng_init = XorShift64(0xABCD_1234);
    let learner = Learner::new(
        Archetype::OverconfidentFalseMaster,
        ForgettingLaw::WixtedPowerLaw,
        &split.topics,
        &mut rng_init,
    );
    let exact = take_mock_exam_expected(&learner, &split, 30.0);
    let mut samples = Vec::with_capacity(5000);
    for i in 0..5000u64 {
        let mut r = XorShift64(0x5555_0000 + i.wrapping_mul(7919));
        samples.push(take_mock_exam(&learner, &split, 30.0, &mut r).net_marks);
    }
    let mc_mean = mean(&samples);
    let mc_se = stddev(&samples) / (samples.len() as f64).sqrt();
    println!(
        "[rao_blackwell] exact={:.3} mc_mean={:.3} mc_std={:.2} mc_se={:.3} diff={:+.3}",
        exact.net_marks,
        mc_mean,
        stddev(&samples),
        mc_se,
        exact.net_marks - mc_mean
    );
    assert!(
        (exact.net_marks - mc_mean).abs() < 0.35,
        "Rao-Blackwell {:.3} diverged from MC {:.3}",
        exact.net_marks,
        mc_mean
    );
}

#[test]
#[ignore = "3-rung Multi-Fidelity Successive Halving optimizer with dual-learner ground-truth gate"]
fn exam_prep_successive_halving_search() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let archetypes = [
        Archetype::BalancedDisciplined,
        Archetype::RecklessGuesser,
        Archetype::OverconfidentFalseMaster,
        Archetype::MsqWeakCalcSloppy,
        Archetype::PrereqGapStudent,
        Archetype::Crammer30mLate,
    ];
    let policies: &[(&str, RetentionPolicy)] = &[
        (
            "const_0.90",
            RetentionPolicy::Ratchet([0.90, 0.90, 0.90, 0.90]),
        ),
        (
            "gentle_92",
            RetentionPolicy::Ratchet([0.88, 0.90, 0.90, 0.92]),
        ),
        (
            "ratchet_94",
            RetentionPolicy::Ratchet([0.88, 0.90, 0.92, 0.94]),
        ),
        (
            "exp_88_93",
            RetentionPolicy::Exponential {
                min: 0.88,
                max: 0.93,
                tau_days: 21.0,
            },
        ),
    ];

    let mut grid: Vec<(String, SchedulerConfig)> = Vec::new();
    for &repeat_tf in &[0.35, 0.65, 0.95] {
        for &(pname, rpol) in policies {
            for &detox_r in &[0.08, 0.12] {
                for &(p1, p2) in &[(0.50, 0.85), (0.90, 1.30)] {
                    grid.push((
                        format!(
                            "tf={repeat_tf:.2} ret={pname} dtx={detox_r:.2} pr={p1:.1}/{p2:.1}"
                        ),
                        SchedulerConfig {
                            repeat_transfer_factor: repeat_tf,
                            prereq_1hop_boost: p1,
                            prereq_2hop_boost: p2,
                            fm_boost: 2.0,
                            detox_budget_ratio: detox_r,
                            retention_policy: rpol,
                        },
                    ));
                }
            }
        }
    }

    let score_surrogate = |cfgs: &[(String, SchedulerConfig)],
                           seeds: &[u64],
                           budgets: &[u32]|
     -> Vec<(usize, f64, f64, f64)> {
        let base_jobs: Vec<(u32, Archetype, u64)> = budgets
            .iter()
            .flat_map(|&b| {
                archetypes
                    .iter()
                    .flat_map(move |&a| seeds.iter().map(move |&s| (b, a, s)))
            })
            .collect();
        let base_best: Vec<f64> = run_jobs_parallel(base_jobs.len(), |i| {
            let (b, a, s) = base_jobs[i];
            let ss = s.wrapping_add((a as u64) * 1009 + u64::from(b));
            let r = run_surrogate_sim(
                &split,
                a,
                Strategy::Random,
                b,
                ss,
                &SchedulerConfig::DEFAULT,
                ForgettingLaw::WixtedPowerLaw,
            )
            .0;
            let f = run_surrogate_sim(
                &split,
                a,
                Strategy::NewestFifo,
                b,
                ss,
                &SchedulerConfig::DEFAULT,
                ForgettingLaw::WixtedPowerLaw,
            )
            .0;
            r.max(f)
        });
        let mut ranked: Vec<(usize, f64, f64, f64)> = cfgs
            .iter()
            .enumerate()
            .map(|(ci, (_, cfg))| {
                let res = run_jobs_parallel(base_jobs.len(), |i| {
                    let (b, a, s) = base_jobs[i];
                    let ss = s.wrapping_add((a as u64) * 1009 + u64::from(b));
                    let (sc, cov, mass) = run_surrogate_sim(
                        &split,
                        a,
                        Strategy::Grater,
                        b,
                        ss,
                        cfg,
                        ForgettingLaw::WixtedPowerLaw,
                    );
                    (sc - base_best[i], cov, mass)
                });
                let mean_delta = mean(&res.iter().map(|x| x.0).collect::<Vec<_>>());
                let min_cov = res.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
                let mean_mass = mean(&res.iter().map(|x| x.2).collect::<Vec<_>>());
                (ci, mean_delta, min_cov, mean_mass)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked
    };

    // Rung 1: 48 configs x 3 seeds x [30, 60, 90] (in-memory surrogate)
    let r1_t = Instant::now();
    let r1_seeds: Vec<u64> = (0..3u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let r1 = score_surrogate(&grid, &r1_seeds, &[30, 60, 90]);
    let r1_secs = r1_t.elapsed().as_secs_f64();
    println!(
        "\n=== Rung 1 ({} configs x 3 seeds x 3 budgets, surrogate) completed in {:.2}s ===",
        grid.len(),
        r1_secs
    );
    for row in r1.iter().take(6) {
        println!(
            "  #{:<2} {:<56} dBest={:+6.2} minCov={:5.1}% mass={:4.1}%",
            row.0, grid[row.0].0, row.1, row.2, row.3
        );
    }

    // Rung 2: top 12 x 10 seeds x [30, 60, 90, 120] (in-memory surrogate)
    let r2_t = Instant::now();
    let r2_cfgs: Vec<(String, SchedulerConfig)> = r1
        .iter()
        .take(12)
        .map(|&(ci, _, _, _)| grid[ci].clone())
        .collect();
    let r2_seeds: Vec<u64> = (0..10u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let r2 = score_surrogate(&r2_cfgs, &r2_seeds, &[30, 60, 90, 120]);
    let r2_secs = r2_t.elapsed().as_secs_f64();
    println!(
        "\n=== Rung 2 (12 configs x 10 seeds x 4 budgets, surrogate) completed in {:.2}s ===",
        r2_secs
    );
    for row in r2.iter().take(6) {
        println!(
            "  {:<56} dBest={:+6.2} minCov={:5.1}% mass={:4.1}%",
            r2_cfgs[row.0].0, row.1, row.2, row.3
        );
    }

    // Rung 3 (Ground-truth SQLite): top 3 finalists + worst from R2 (for Spearman check)
    // evaluated across 20 seeds x [30, 60, 90, 120] on WixtedPowerLaw, plus winner on Exponential.
    let r3_t = Instant::now();
    let mut r3_cfgs: Vec<(String, SchedulerConfig, f64)> = r2
        .iter()
        .take(3)
        .map(|&(ci, sd, _, _)| (r2_cfgs[ci].0.clone(), r2_cfgs[ci].1, sd))
        .collect();
    if let Some(&(ci, sd, _, _)) = r2.last() {
        r3_cfgs.push((r2_cfgs[ci].0.clone(), r2_cfgs[ci].1, sd));
    }
    let seeds20: Vec<u64> = (0..20u64).map(|i| 0xA000_0000 + i * 7919).collect();
    let budgets = [30u32, 60, 90, 120];
    let mut jobs: Vec<(u32, Archetype, u64)> = Vec::new();
    for &b in &budgets {
        for &a in &archetypes {
            for &s in &seeds20 {
                jobs.push((b, a, s));
            }
        }
    }

    let rand_scores: Vec<f64> = run_jobs_parallel(jobs.len(), |i| {
        let (b, a, s) = jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Random,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            &SchedulerConfig::DEFAULT,
            ForgettingLaw::WixtedPowerLaw,
        )
        .mock_score
    });
    let fifo_scores: Vec<f64> = run_jobs_parallel(jobs.len(), |i| {
        let (b, a, s) = jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::NewestFifo,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            &SchedulerConfig::DEFAULT,
            ForgettingLaw::WixtedPowerLaw,
        )
        .mock_score
    });

    let mut surr_xs = Vec::new();
    let mut sqlite_ys = Vec::new();
    let mut best_winner: Option<(usize, f64, Vec<SimMetrics>)> = None;
    for (ci, (label, cfg, surr_delta)) in r3_cfgs.iter().enumerate() {
        let ms: Vec<SimMetrics> = run_jobs_parallel(jobs.len(), |i| {
            let (b, a, s) = jobs[i];
            run_single_sim_cfg(
                &split,
                a,
                Strategy::Grater,
                b,
                s.wrapping_add((a as u64) * 1009 + u64::from(b)),
                &[],
                false,
                cfg,
                ForgettingLaw::WixtedPowerLaw,
            )
        });
        let gs: Vec<f64> = ms.iter().map(|m| m.mock_score).collect();
        let best_base: Vec<f64> = rand_scores
            .iter()
            .zip(&fifo_scores)
            .map(|(r, f)| r.max(*f))
            .collect();
        let (d_rand, _, ci_rand) = paired_diff_stats(&gs, &rand_scores);
        let (d_fifo, _, ci_fifo) = paired_diff_stats(&gs, &fifo_scores);
        let (d_best, _, ci_best) = paired_diff_stats(&gs, &best_base);
        let mean_mass = mean(
            &ms.iter()
                .map(|m| 100.0 * m.same_day_massed_slots as f64 / m.attempts.max(1) as f64)
                .collect::<Vec<_>>(),
        );
        let mean_dmass = mean(
            &ms.iter()
                .filter(|m| m.detox_total > 0)
                .map(|m| 100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64)
                .collect::<Vec<_>>(),
        );
        println!(
            "\n[Rung 3 SQLite] {label}\n  surr_dBest={surr_delta:+.2} sqlite_dBest={d_best:+.2}±{ci_best:.2} dRand={d_rand:+.2}±{ci_rand:.2} dFifo={d_fifo:+.2}±{ci_fifo:.2} mass={mean_mass:.1}% d_mass={mean_dmass:.1}%"
        );
        surr_xs.push(*surr_delta);
        sqlite_ys.push(d_best);
        if ci < 3 && best_winner.as_ref().is_none_or(|b| d_best > b.1) {
            best_winner = Some((ci, d_best, ms));
        }
    }
    let rho = spearman_rank_corr(&surr_xs, &sqlite_ys);
    let r3_secs = r3_t.elapsed().as_secs_f64();
    let (win_idx, _, win_ms) = best_winner.unwrap();
    let (win_label, win_cfg, _) = &r3_cfgs[win_idx];
    println!(
        "\n=== WINNER: {win_label} (Spearman surr<->SQLite rho={rho:.2}, R1={r1_secs:.1}s, R2={r2_secs:.1}s, R3={r3_secs:.1}s) ==="
    );
    println!(
        "{:<6} {:<26} {:>9} {:>8} {:>7} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "budg",
        "archetype",
        "E[mock]",
        "recall",
        "cov%",
        "dRand",
        "dFifo",
        "massed%",
        "d_mass%",
        "overdue"
    );
    for (bi, &b) in budgets.iter().enumerate() {
        for (ai, &a) in archetypes.iter().enumerate() {
            let start = (bi * archetypes.len() + ai) * seeds20.len();
            let end = start + seeds20.len();
            let g_slice = &win_ms[start..end];
            let gs: Vec<f64> = g_slice.iter().map(|m| m.mock_score).collect();
            let rs = &rand_scores[start..end];
            let fs = &fifo_scores[start..end];
            let (dr, _, _) = paired_diff_stats(&gs, rs);
            let (df, _, _) = paired_diff_stats(&gs, fs);
            let rec = mean(
                &g_slice
                    .iter()
                    .map(|m| m.weighted_exam_recall)
                    .collect::<Vec<_>>(),
            ) * 100.0;
            let cov = mean(
                &g_slice
                    .iter()
                    .map(|m| m.syllabus_cov_pct)
                    .collect::<Vec<_>>(),
            );
            let mass = mean(
                &g_slice
                    .iter()
                    .map(|m| 100.0 * m.same_day_massed_slots as f64 / m.attempts.max(1) as f64)
                    .collect::<Vec<_>>(),
            );
            let dm = mean(
                &g_slice
                    .iter()
                    .filter(|m| m.detox_total > 0)
                    .map(|m| 100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64)
                    .collect::<Vec<_>>(),
            );
            let ov = mean(
                &g_slice
                    .iter()
                    .map(|m| m.overdue_days_15_30_45_60[3] as f64)
                    .collect::<Vec<_>>(),
            );
            println!(
                "{:<4}m  {:<26} {:>9.2} {:>7.1}% {:>6.1}% {:>+7.2} {:>+7.2} {:>7.1}% {:>7.1}% {:>7.1}",
                b,
                a.name(),
                mean(&gs),
                rec,
                cov,
                dr,
                df,
                mass,
                dm,
                ov
            );
        }
    }

    // Dual-learner robustness check: winner vs Random / NewestFifo under EbbinghausExponential.
    let exp_seeds: Vec<u64> = (0..10u64).map(|i| 0xB000_0000 + i * 7919).collect();
    let mut exp_jobs: Vec<(u32, Archetype, u64)> = Vec::new();
    for b in [30u32, 60, 90] {
        for &a in &archetypes {
            for &s in &exp_seeds {
                exp_jobs.push((b, a, s));
            }
        }
    }
    let exp_g: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Grater,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let exp_r: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::Random,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let exp_f: Vec<f64> = run_jobs_parallel(exp_jobs.len(), |i| {
        let (b, a, s) = exp_jobs[i];
        run_single_sim_cfg(
            &split,
            a,
            Strategy::NewestFifo,
            b,
            s.wrapping_add((a as u64) * 1009 + u64::from(b)),
            &[],
            false,
            win_cfg,
            ForgettingLaw::EbbinghausExponential,
        )
        .mock_score
    });
    let (edr, _, ecir) = paired_diff_stats(&exp_g, &exp_r);
    let (edf, _, ecif) = paired_diff_stats(&exp_g, &exp_f);
    println!(
        "\n[Dual-Learner EbbinghausExponential, 10 seeds x 3 budgets x 6 arch] dRand={edr:+.2}±{ecir:.2} dFifo={edf:+.2}±{ecif:.2}"
    );
    println!(
        "Successive Halving search completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "targeted 5-seed x [30m, 60m, 90m] verification sweep"]
fn exam_prep_targeted_5seed_verification() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let budgets = [30u32, 60, 90];
    let seeds: Vec<u64> = (0..5u64).map(|i| 0xA000_0000 + i * 7919).collect();

    println!(
        "\n=== Targeted 5-Seed x [30m, 60m, 90m] Verification ({}, {} train Qs, {} exam Qs) ===",
        split.source_label,
        split.train_questions.len(),
        split.exam_questions.len(),
    );
    println!(
        "{:<6} {:<26} {:<13} {:>10} {:>8} {:>7} {:>7} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "budg",
        "archetype",
        "strategy",
        "mock/100",
        "recall",
        "cov%",
        "fm_drag",
        "overlap",
        "massed%",
        "d_mass%",
        "repeat%",
        "overdue"
    );

    for &budget in &budgets {
        for archetype in [
            Archetype::BalancedDisciplined,
            Archetype::RecklessGuesser,
            Archetype::OverconfidentFalseMaster,
            Archetype::MsqWeakCalcSloppy,
            Archetype::PrereqGapStudent,
            Archetype::Crammer30mLate,
        ] {
            for strategy in [Strategy::Grater, Strategy::Random, Strategy::NewestFifo] {
                let results = run_jobs_parallel(seeds.len(), |si| {
                    let seed = seeds[si];
                    run_single_sim(
                        &split,
                        archetype,
                        strategy,
                        budget,
                        seed.wrapping_add((archetype as u64) * 1009 + u64::from(budget)),
                        &[],
                        false,
                    )
                });
                let mut scores = Vec::new();
                let mut recalls = Vec::new();
                let mut covs = Vec::new();
                let mut fm_drags = Vec::new();
                let mut overlaps = Vec::new();
                let mut massed_pcts = Vec::new();
                let mut d_massed_pcts = Vec::new();
                let mut repeat_pcts = Vec::new();
                let mut overdue_end = Vec::new();
                for m in results {
                    scores.push(m.mock_score);
                    recalls.push(m.weighted_exam_recall);
                    covs.push(m.syllabus_cov_pct);
                    if m.b1_slots > 0 {
                        fm_drags.push(100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64);
                    }
                    if m.detox_total > 0 {
                        overlaps.push(100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64);
                        d_massed_pcts
                            .push(100.0 * m.detox_same_day_massed as f64 / m.detox_total as f64);
                    }
                    if m.attempts > 0 {
                        massed_pcts
                            .push(100.0 * m.same_day_massed_slots as f64 / m.attempts as f64);
                        repeat_pcts.push(100.0 * m.repeat_item_slots as f64 / m.attempts as f64);
                    }
                    overdue_end.push(m.overdue_days_15_30_45_60[3] as f64);
                }
                println!(
                    "{:<4}m  {:<26} {:<13} {:>5.1}±{:<4.1} {:>7.1}% {:>6.1}% {:>6.1}% {:>7.1}% {:>7.1}% {:>7.1}% {:>7.1}% {:>7.1}",
                    budget,
                    archetype.name(),
                    strategy.name(),
                    mean(&scores),
                    stddev(&scores),
                    mean(&recalls) * 100.0,
                    mean(&covs),
                    mean(&fm_drags),
                    mean(&overlaps),
                    mean(&massed_pcts),
                    mean(&d_massed_pcts),
                    mean(&repeat_pcts),
                    mean(&overdue_end),
                );
            }
        }
    }
    println!(
        "Targeted 5-seed sweep completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "exhaustive 20-seed x 4-budget sweep; invoke via `make sim-exam`"]
fn exam_prep_exhaustive_monte_carlo_sweep() {
    let t0 = Instant::now();
    let split = prepare_corpus_split(0x2027_0207_CAFE_FACE);
    let budgets = [30u32, 60, 90, 120];
    let seeds: Vec<u64> = (0..20u64).map(|i| 0xA000_0000 + i * 7919).collect();

    println!(
        "\n=== Exhaustive 20-Seed x 4-Budget Sweep ({}, {} train Qs, {} exam Qs / 100m) ===",
        split.source_label,
        split.train_questions.len(),
        split.exam_questions.len(),
    );
    println!(
        "{:<6} {:<26} {:<20} {:>10} {:>9} {:>8} {:>8} {:>7} {:>10}",
        "budg",
        "archetype",
        "strategy",
        "mock/100",
        "recall",
        "cov%",
        "fm_drag",
        "brier",
        "overdue"
    );

    for &budget in &budgets {
        for archetype in [
            Archetype::BalancedDisciplined,
            Archetype::RecklessGuesser,
            Archetype::OverconfidentFalseMaster,
            Archetype::MsqWeakCalcSloppy,
            Archetype::PrereqGapStudent,
            Archetype::Crammer30mLate,
        ] {
            for strategy in [
                Strategy::Grater,
                Strategy::Random,
                Strategy::NewestFifo,
                Strategy::GraterNoRatchetNoClamp,
                Strategy::GraterNaiveGuess,
            ] {
                let results = run_jobs_parallel(seeds.len(), |si| {
                    let seed = seeds[si];
                    run_single_sim(
                        &split,
                        archetype,
                        strategy,
                        budget,
                        seed.wrapping_add((archetype as u64) * 1009 + u64::from(budget)),
                        &[],
                        false,
                    )
                });
                let mut scores = Vec::new();
                let mut recalls = Vec::new();
                let mut covs = Vec::new();
                let mut fm_drags = Vec::new();
                let mut briers = Vec::new();
                let mut exhaust_days = Vec::new();
                let mut aligned_fracs = Vec::new();
                let mut overdue_end = Vec::new();
                for m in results {
                    scores.push(m.mock_score);
                    recalls.push(m.weighted_exam_recall);
                    covs.push(m.syllabus_cov_pct);
                    briers.push(m.brier_score);
                    if m.b1_slots > 0 {
                        fm_drags.push(100.0 * m.b1_recovered_fm_slots as f64 / m.b1_slots as f64);
                    }
                    if let Some(d) = m.exhausted_2020_day {
                        exhaust_days.push(d as f64);
                    }
                    if m.detox_total > 0 {
                        aligned_fracs
                            .push(100.0 * m.detox_topic_aligned as f64 / m.detox_total as f64);
                    }
                    overdue_end.push(m.overdue_days_15_30_45_60[3] as f64);
                }
                println!(
                    "{:<4}m  {:<26} {:<20} {:>5.1}±{:<4.1} {:>8.1}% {:>7.1}% {:>7.1}% {:>7.3} {:>6.1}",
                    budget,
                    archetype.name(),
                    strategy.name(),
                    mean(&scores),
                    stddev(&scores),
                    mean(&recalls) * 100.0,
                    mean(&covs),
                    mean(&fm_drags),
                    mean(&briers),
                    mean(&overdue_end),
                );
                if matches!(strategy, Strategy::Grater) && budget == 60 {
                    println!(
                        "       [60m detail] 2020-26_exhaust_day={:.1} (n={}/{}) detox_topic_overlap={:.1}%",
                        mean(&exhaust_days),
                        exhaust_days.len(),
                        seeds.len(),
                        mean(&aligned_fracs),
                    );
                }
            }
        }
    }
    println!(
        "Exhaustive sweep completed in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
}
