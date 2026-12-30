use super::*;
use gate_domain::{
    AnswerTier, ErrorCategory, MS_PER_DAY_MS, MemoryStateSnapshot, QuestionType, SessionMode,
};
use gate_test_support::TempDirGuard;

fn temp_engine(name: &str, device_id: &str) -> (StorageEngine, TempDirGuard) {
    let dir = TempDirGuard::new(name);
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    StorageEngine::create_content_db(&content, "test_storage", "test", 0).unwrap();
    let engine = StorageEngine::open(&user, &content, device_id.to_string()).unwrap();
    (engine, dir)
}

fn insert_raw_event(
    engine: &mut StorageEngine,
    event_id: &str,
    device_id: &str,
    created_at_ms: i64,
    payload: &SyncEventPayload,
) {
    let event_type = payload.event_type();
    let payload_json = serde_json::to_string(payload).unwrap();
    let tx = engine.conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![event_id, device_id, event_type, payload_json, created_at_ms],
    )
    .unwrap();
    StorageEngine::project_event(&tx, created_at_ms, payload).unwrap();
    tx.commit().unwrap();
}

fn attempt_payload(
    attempt_id: &str,
    item_id: &str,
    confidence: ConfidenceLevel,
    is_correct: bool,
    fsrs_rating: u8,
    next_due_ms: i64,
) -> SyncEventPayload {
    SyncEventPayload::Attempt {
        attempt_id: attempt_id.into(),
        session_id: None,
        item_id: item_id.into(),
        topic_id: "coa.cache_mem".into(),
        q_type: QuestionType::Mcq,
        marks: 2,
        score_delta: if is_correct { 2.0 } else { -0.6667 },
        is_correct,
        is_skipped: false,
        elapsed_ms: 85_000,
        expected_ms: 165_000,
        confidence,
        fsrs_rating,
        prev_state: Some(MemoryStateSnapshot {
            stability: 3.0,
            stability_fast: 2.4,
            difficulty: 5.0,
        }),
        elapsed_days_f32: 0.5,
        new_stability: 4.0,
        new_stability_fast: 3.2,
        new_difficulty: 5.0,
        next_due_ms,
    }
}

fn dump_projection(engine: &StorageEngine) -> (Vec<String>, Vec<String>, Vec<String>) {
    let attempts: Vec<String> = engine
        .conn
        .prepare("SELECT attempt_id, item_id, score_delta, confidence, error_tag, attempted_at_ms FROM attempts ORDER BY attempt_id")
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{}|{}|{:?}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    let fsrs: Vec<String> = engine
        .conn
        .prepare("SELECT item_id, stability, stability_fast, difficulty, due_at_ms, last_review_ms, reps, lapses, false_mastery_flag FROM fsrs_states ORDER BY item_id")
        .unwrap()
        .query_map([], |r| {
            Ok(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}",
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    let prefs: Vec<String> = engine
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

#[test]
fn migrations_attach_and_readonly_content() {
    let (engine, _dir) = temp_engine("migrations", "dev_test");
    let user_tables: Vec<String> = engine
        .conn
        .prepare("SELECT name FROM main.sqlite_master WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    for expected in [
        "applied_batches",
        "attempts",
        "diagnostic_checkpoints",
        "fsrs_states",
        "mock_sessions",
        "question_bookmarks",
        "sync_events",
        "topic_fsrs_states",
        "user_prefs",
    ] {
        assert!(
            user_tables.iter().any(|t| t == expected),
            "missing user table {expected} in {user_tables:?}"
        );
    }

    let content_tables: Vec<String> = engine
        .conn
        .prepare("SELECT name FROM content.sqlite_master WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    for expected in [
        "assets",
        "concept_cards",
        "pack_meta",
        "questions",
        "search_fts",
        "topic_prereqs",
        "topics",
    ] {
        assert!(
            content_tables.iter().any(|t| t == expected),
            "missing content table {expected} in {content_tables:?}"
        );
    }

    let content_indexes: Vec<String> = engine
        .conn
        .prepare("SELECT name FROM content.sqlite_master WHERE type='index' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    for idx in [
        "idx_q_topic_gradeable",
        "idx_q_type_gradeable",
        "idx_cards_topic",
    ] {
        assert!(
            content_indexes.iter().any(|i| i == idx),
            "missing content index {idx} in {content_indexes:?}"
        );
    }

    let journal_mode: String = engine
        .conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
    let fk: i64 = engine
        .conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk, 1);

    assert!(
        engine
            .conn
            .execute(
                "INSERT INTO content.topics (id, domain, title) VALUES ('x','y','z')",
                []
            )
            .is_err()
    );
    assert_eq!(engine.device_id, "dev_test");
}

#[test]
fn content_db_schema_constraints_and_fts5() {
    let dir = TempDirGuard::new("content_constraints");
    let content = dir.path().join("content.db");
    let conn = StorageEngine::create_content_db(&content, "test_constraints", "test", 0).unwrap();

    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('os.scheduling', 'os', 'CPU Scheduling', 1.5, 40, 0)",
        [],
    )
    .unwrap();
    assert!(
        conn.execute(
            "INSERT INTO topic_prereqs (topic_id, prereq_id) VALUES ('os.scheduling', 'missing.node')",
            [],
        )
        .is_err()
    );
    // Legacy upstream types with NULL marks are retained for full-corpus D10,
    // but `gradeable` must be 0/1 and difficulty/source constraints are strict.
    assert!(
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast
             ) VALUES ('bad1', 'os.scheduling', 'DESCRIPTIVE', NULL, 0.0, 60, 2, 2, 'S', 2025, 0, 'DERIVED', '[]', NULL, '[]')",
            [],
        )
        .is_err()
    );
    conn.execute(
        "INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast,
            answer_json, solution_ast
         ) VALUES ('legacy1', 'os.scheduling', 'DESCRIPTIVE', NULL, 0.0, 60, 2, 0, 'S', 2025, 0, 'DERIVED', '[]', NULL, '[]')",
        [],
    )
    .unwrap();
    // Reject positive neg_marks and invalid gradeable=1 rows.
    for bad_sql in [
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('neg_pos', 'os.scheduling', 'MCQ', 1, 0.3333, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_der', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 0, 'DERIVED', '[]', '{}', '[]')",
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_dep', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 1, 'OFFICIAL', '[]', '{}', '[]')",
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_m3', 'os.scheduling', 'MCQ', 3, 0.0, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_desc', 'os.scheduling', 'DESCRIPTIVE', 1, 0.0, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
        "INSERT INTO questions (id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty, gradeable, source_label, year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast) VALUES ('g_null', 'os.scheduling', 'MCQ', 1, -0.3333, 90, 3, 1, 'S', 2025, 0, 'OFFICIAL', '[]', NULL, '[]')",
    ] {
        assert!(
            conn.execute(bad_sql, []).is_err(),
            "expected CHECK rejection for: {bad_sql}"
        );
    }
    assert!(
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast
             ) VALUES ('bad3', 'os.scheduling', 'MCQ', 2, -0.66, 60, 9, 'S', 2025, 0, 'OFFICIAL', '[]', '{}', '[]')",
            [],
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                source_label, year, deprecated_2027, answer_source, prompt_ast,
                answer_json, solution_ast
             ) VALUES ('bad4', 'os.scheduling', 'MCQ', 2, -0.66, 60, 2, 'S', 2025, 0, 'GUESSED', '[]', '{}', '[]')",
            [],
        )
        .is_err()
    );

    conn.execute(
        "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
         VALUES ('question', 'CS-2025-Q1', 'os.scheduling', 'Round Robin', 'Processes are scheduled preemptively')",
        [],
    )
    .unwrap();
    let hit: String = conn
        .query_row(
            "SELECT entity_id FROM search_fts WHERE search_fts MATCH 'scheduling'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hit, "CS-2025-Q1");
}

#[test]
fn record_event_projects_attempt_error_tag_and_pref() {
    let (mut engine, _dir) = temp_engine("projection", "dev_a");
    let ts = 1_766_000_000_000;
    let payload = attempt_payload(
        "a1",
        "q1",
        ConfidenceLevel::Sure,
        false,
        1,
        ts + MS_PER_DAY_MS,
    );
    engine.record_event(ts, &payload).unwrap();
    engine
        .record_event(
            ts + 1000,
            &SyncEventPayload::ErrorTag {
                attempt_id: "a1".into(),
                tag: ErrorCategory::ConceptGap,
            },
        )
        .unwrap();
    engine
        .record_event(
            ts + 2000,
            &SyncEventPayload::PrefUpdated {
                key: "exam_date".into(),
                val_json: "\"2027-02-07\"".into(),
            },
        )
        .unwrap();

    let tag: Option<String> = engine
        .conn
        .query_row(
            "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tag.as_deref(), Some("CONCEPT_GAP"));
    let fm: i64 = engine
        .conn
        .query_row(
            "SELECT false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fm, 1);
    let pref: String = engine
        .conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key='exam_date'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pref, "\"2027-02-07\"");
    assert_eq!(AnswerTier::Official.as_str(), "OFFICIAL");
}

#[test]
fn false_mastery_flag_is_sticky_across_replay() {
    let (mut engine, _dir) = temp_engine("sticky", "dev_a");
    let ts = 1_766_000_000_000;
    engine
        .record_event(
            ts,
            &attempt_payload("a1", "q1", ConfidenceLevel::Sure, false, 1, ts + 1000),
        )
        .unwrap();
    engine
        .record_event(
            ts + 10_000,
            &attempt_payload("a2", "q1", ConfidenceLevel::Sure, true, 3, ts + 200_000),
        )
        .unwrap();
    assert_eq!(engine.replay_all_events().unwrap(), 2);
    let fm: i64 = engine
        .conn
        .query_row(
            "SELECT false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        fm, 1,
        "a later correct answer must not clear a misconception flag"
    );
    let reps: i64 = engine
        .conn
        .query_row("SELECT reps FROM fsrs_states WHERE item_id='q1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(reps, 2);
}

#[test]
fn replay_converges_attempts_and_fsrs_states_regardless_of_insert_order() {
    let (mut dev_a, _dir_a) = temp_engine("conv_a", "dev_a");
    let (mut dev_b, _dir_b) = temp_engine("conv_b", "dev_b");
    let ts = 1_766_000_000_000;

    let e1 = attempt_payload("a1", "q1", ConfidenceLevel::Sure, true, 3, ts + 100_000_000);
    let e2 = attempt_payload(
        "a2",
        "q2",
        ConfidenceLevel::Guess,
        false,
        1,
        ts + 200_000_000,
    );
    let e3 = SyncEventPayload::ErrorTag {
        attempt_id: "a2".into(),
        tag: ErrorCategory::Misread,
    };
    let e4 = SyncEventPayload::PrefUpdated {
        key: "exam_date".into(),
        val_json: "\"2027-02-07\"".into(),
    };

    dev_a.record_event(ts, &e1).unwrap();
    dev_a.record_event(ts + 1000, &e2).unwrap();
    dev_a.record_event(ts + 2000, &e3).unwrap();
    dev_a.record_event(ts + 3000, &e4).unwrap();

    // Insert the same events in reverse order (with ULIDs generated in reverse)
    // into dev_b, then replay both from ULID order.
    dev_b.record_event(ts + 3000, &e4).unwrap();
    dev_b.record_event(ts + 2000, &e3).unwrap();
    dev_b.record_event(ts + 1000, &e2).unwrap();
    dev_b.record_event(ts, &e1).unwrap();

    assert_eq!(dev_a.replay_all_events().unwrap(), 4);
    assert_eq!(dev_b.replay_all_events().unwrap(), 4);
    assert_eq!(dump_projection(&dev_a), dump_projection(&dev_b));
}

#[test]
fn record_event_rolls_back_atomically_on_constraint_error() {
    let (mut engine, _dir) = temp_engine("rollback", "dev_a");
    let ts = 1_766_000_000_000;

    for bad_rating in [0u8, 5u8] {
        let bad = attempt_payload(
            "a_bad",
            "q1",
            ConfidenceLevel::Sure,
            true,
            bad_rating,
            ts + 1000,
        );
        assert!(
            engine.record_event(ts, &bad).is_err(),
            "expected CHECK failure for fsrs_rating={bad_rating}"
        );
    }
    let bad_marks = SyncEventPayload::Attempt {
        attempt_id: "a_bad_marks".into(),
        session_id: None,
        item_id: "q1".into(),
        topic_id: "coa.cache_mem".into(),
        q_type: QuestionType::Mcq,
        marks: 5,
        score_delta: 5.0,
        is_correct: true,
        is_skipped: false,
        elapsed_ms: 10_000,
        expected_ms: 60_000,
        confidence: ConfidenceLevel::Sure,
        fsrs_rating: 3,
        prev_state: None,
        elapsed_days_f32: 0.0,
        new_stability: 1.0,
        new_stability_fast: 1.0,
        new_difficulty: 5.0,
        next_due_ms: ts + 1000,
    };
    assert!(engine.record_event(ts, &bad_marks).is_err());

    for table in ["sync_events", "attempts", "fsrs_states"] {
        let cnt: i64 = engine
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(cnt, 0, "expected {table} empty after rollback");
    }
}

#[test]
fn duplicate_attempt_id_does_not_double_count_reps_or_lapses() {
    let (mut engine, _dir) = temp_engine("dup_attempt", "dev_a");
    let ts = 1_766_000_000_000;
    let payload = attempt_payload("a_dup", "q1", ConfidenceLevel::Sure, false, 1, ts + 1000);
    engine.record_event(ts, &payload).unwrap();
    engine.record_event(ts + 500, &payload).unwrap();

    let attempts: i64 = engine
        .conn
        .query_row("SELECT COUNT(*) FROM attempts", [], |r| r.get(0))
        .unwrap();
    let (reps, lapses, fm): (i64, i64, i64) = engine
        .conn
        .query_row(
            "SELECT reps, lapses, false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(attempts, 1);
    assert_eq!((reps, lapses, fm), (1, 1, 1));

    assert_eq!(engine.replay_all_events().unwrap(), 2);
    let (reps_r, lapses_r, fm_r): (i64, i64, i64) = engine
        .conn
        .query_row(
            "SELECT reps, lapses, false_mastery_flag FROM fsrs_states WHERE item_id='q1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((reps_r, lapses_r, fm_r), (1, 1, 1));
}

#[test]
fn same_item_out_of_order_and_error_tag_before_attempt_converge() {
    let (mut dev_a, _dir_a) = temp_engine("same_item_a", "dev_a");
    let (mut dev_b, _dir_b) = temp_engine("same_item_b", "dev_b");
    let ts = 1_766_000_000_000;

    let e1 = attempt_payload("a1", "q1", ConfidenceLevel::Sure, false, 1, ts + 10_000);
    let e2 = SyncEventPayload::Attempt {
        attempt_id: "a2".into(),
        session_id: None,
        item_id: "q1".into(),
        topic_id: "coa.cache_mem".into(),
        q_type: QuestionType::Mcq,
        marks: 2,
        score_delta: 2.0,
        is_correct: true,
        is_skipped: false,
        elapsed_ms: 85_000,
        expected_ms: 165_000,
        confidence: ConfidenceLevel::Sure,
        fsrs_rating: 4,
        prev_state: Some(MemoryStateSnapshot {
            stability: 4.0,
            stability_fast: 3.2,
            difficulty: 5.0,
        }),
        elapsed_days_f32: 0.5,
        new_stability: 9.5,
        new_stability_fast: 7.2,
        new_difficulty: 4.1,
        next_due_ms: ts + 500_000,
    };
    let e3 = SyncEventPayload::ErrorTag {
        attempt_id: "a1".into(),
        tag: ErrorCategory::ForgotFormula,
    };
    let e4 = SyncEventPayload::ErrorTag {
        attempt_id: "a1".into(),
        tag: ErrorCategory::ConceptGap,
    };
    let e5 = SyncEventPayload::PrefUpdated {
        key: "exam_date".into(),
        val_json: "\"2027-02-07\"".into(),
    };
    let e6 = SyncEventPayload::PrefUpdated {
        key: "exam_date".into(),
        val_json: "\"2027-02-14\"".into(),
    };

    let events = [
        ("01ARZ3NDEKTSV4RRFFQ69G5FA1", "dev_a", ts, &e1),
        ("01ARZ3NDEKTSV4RRFFQ69G5FA2", "dev_b", ts + 1000, &e2),
        ("01ARZ3NDEKTSV4RRFFQ69G5FA3", "dev_b", ts + 2000, &e3),
        ("01ARZ3NDEKTSV4RRFFQ69G5FA4", "dev_a", ts + 3000, &e4),
        ("01ARZ3NDEKTSV4RRFFQ69G5FA5", "dev_a", ts + 4000, &e5),
        ("01ARZ3NDEKTSV4RRFFQ69G5FA6", "dev_b", ts + 5000, &e6),
    ];

    for (id, dev, t, p) in events {
        insert_raw_event(&mut dev_a, id, dev, t, p);
    }
    // Reverse arrival order: ErrorTag and PrefUpdated arrive before Attempt a1.
    for (id, dev, t, p) in events.into_iter().rev() {
        insert_raw_event(&mut dev_b, id, dev, t, p);
    }

    // Before replay, dev_b missed e3/e4 because a1 wasn't present yet.
    let pre_tag: Option<String> = dev_b
        .conn
        .query_row(
            "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pre_tag, None);

    assert_eq!(dev_a.replay_all_events().unwrap(), 6);
    assert_eq!(dev_b.replay_all_events().unwrap(), 6);
    assert_eq!(dump_projection(&dev_a), dump_projection(&dev_b));

    let final_tag: Option<String> = dev_b
        .conn
        .query_row(
            "SELECT error_tag FROM attempts WHERE attempt_id='a1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(final_tag.as_deref(), Some("CONCEPT_GAP"));
    let (stab, fm, reps, lapses): (f64, i64, i64, i64) = dev_b
        .conn
        .query_row(
            "SELECT stability, false_mastery_flag, reps, lapses FROM fsrs_states WHERE item_id='q1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert!((stab - 9.5).abs() < 1e-5);
    assert_eq!((fm, reps, lapses), (1, 2, 1));
    let pref: String = dev_b
        .conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key='exam_date'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pref, "\"2027-02-14\"");
}

#[test]
fn reopen_migration_empty_replay_double_replay_and_gen_scope() {
    let dir = TempDirGuard::new("reopen");
    let content = dir.path().join("content.db");
    let user = dir.path().join("user.db");
    StorageEngine::create_content_db(&content, "test_reopen", "test", 0).unwrap();

    let (snapshot, ts) = {
        let mut engine = StorageEngine::open(&user, &content, "dev_a".into()).unwrap();
        assert_eq!(engine.replay_all_events().unwrap(), 0);
        let ts = 1_766_000_000_000;
        engine
            .record_event(
                ts,
                &attempt_payload(
                    "a_gen",
                    "gen:cache_01",
                    ConfidenceLevel::Fifty,
                    true,
                    3,
                    ts + 5000,
                ),
            )
            .unwrap();
        (dump_projection(&engine), ts)
    };

    let mut reopened = StorageEngine::open(&user, &content, "dev_a".into()).unwrap();
    assert_eq!(dump_projection(&reopened), snapshot);
    let scope: String = reopened
        .conn
        .query_row(
            "SELECT item_scope FROM fsrs_states WHERE item_id='gen:cache_01'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(scope, "GEN_TEMPLATE");
    assert_eq!(reopened.replay_all_events().unwrap(), 1);
    assert_eq!(reopened.replay_all_events().unwrap(), 1);
    assert_eq!(dump_projection(&reopened), snapshot);
    let due: i64 = reopened
        .conn
        .query_row(
            "SELECT due_at_ms FROM fsrs_states WHERE item_id='gen:cache_01'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(due, ts + 5000);
}

#[test]
fn content_path_with_uri_special_chars_and_spaces() {
    let dir = TempDirGuard::new("uri_chars");
    let tricky = dir.path().join("pack 100% #1?ro");
    std::fs::create_dir_all(&tricky).unwrap();
    let content = tricky.join("content db#?.sqlite");
    let user = dir.path().join("user.db");
    StorageEngine::create_content_db(&content, "test_uri", "test", 0).unwrap();
    let engine = StorageEngine::open(&user, &content, "dev_uri".into()).unwrap();
    let count: i64 = engine
        .conn
        .query_row("SELECT COUNT(*) FROM content.topics", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn schema_version_check_atomic_finalize_and_asset_encoding() {
    let dir = TempDirGuard::new("schema_atomic");
    let tmp = dir.path().join("content.db.tmp");
    let final_db = dir.path().join("out/content.db");
    let user = dir.path().join("user.db");

    {
        let conn = StorageEngine::create_uninitialized_content_db(&tmp).unwrap();
        conn.execute(
            "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms)
             VALUES ('p1', 999, '2027.1', 1766000000000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
             VALUES ('sha_raw', 'image/webp', 'raw', 0, 4)",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                 VALUES ('sha_bad', 'image/webp', 'gzip', 0, 1)",
                [],
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len)
                 VALUES ('sha_zero', 'image/webp', 'raw', 0, 0)",
                [],
            )
            .is_err()
        );
    }
    StorageEngine::finalize_content_db_atomic(&tmp, &final_db).unwrap();
    assert!(!tmp.exists());
    assert!(final_db.exists());
    assert!(StorageEngine::open(&user, &final_db, "dev".into()).is_err());

    let conn = rusqlite::Connection::open(&final_db).unwrap();
    conn.execute(
        "UPDATE pack_meta SET schema_ver = ?1",
        params![CONTENT_SCHEMA_VERSION],
    )
    .unwrap();
    drop(conn);

    let mut eng = StorageEngine::open(&user, &final_db, "dev".into()).unwrap();
    let timeout: i64 = eng
        .conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert!(timeout >= 5_000);
    assert!(
        eng.conn
            .execute(
                "INSERT INTO mock_sessions (session_id, mode, started_at_ms, finished_at_ms)
                 VALUES ('s_bad', 'DAILY_SPRINT', 2000, 1000)",
                [],
            )
            .is_err()
    );
    let id1 = eng
        .record_event(
            1_766_000_000_000,
            &SyncEventPayload::PrefUpdated {
                key: "k".into(),
                val_json: "1".into(),
            },
        )
        .unwrap();
    let id2 = eng
        .record_event(
            1_766_000_000_000,
            &SyncEventPayload::PrefUpdated {
                key: "k".into(),
                val_json: "2".into(),
            },
        )
        .unwrap();
    assert!(id1 < id2, "expected monotonic ULID ordering: {id1} < {id2}");
}

#[test]
fn enum_strings_match_sql_migration_files() {
    let content_sql = include_str!("../migrations/content/001_init.sql");
    let user_sql = include_str!("../migrations/user/001_init.sql");

    // content.questions retains all upstream types (D10), so only user_state.attempts
    // constrains q_type to the three gradeable types.
    for qt in [QuestionType::Mcq, QuestionType::Msq, QuestionType::Nat] {
        let needle = format!("'{}'", qt.as_str());
        assert!(user_sql.contains(&needle), "user sql missing {needle}");
    }
    for c in [
        ConfidenceLevel::Sure,
        ConfidenceLevel::Fifty,
        ConfidenceLevel::Guess,
    ] {
        let needle = format!("'{}'", c.as_str());
        assert!(user_sql.contains(&needle), "user sql missing {needle}");
    }
    for e in [
        ErrorCategory::ConceptGap,
        ErrorCategory::ForgotFormula,
        ErrorCategory::SillyCalc,
        ErrorCategory::Misread,
        ErrorCategory::MsqPartial,
        ErrorCategory::TimePressure,
    ] {
        let needle = format!("'{}'", e.as_str());
        assert!(user_sql.contains(&needle), "user sql missing {needle}");
    }
    for t in [
        AnswerTier::Official,
        AnswerTier::Derived,
        AnswerTier::Discrepancy,
        AnswerTier::Excluded,
    ] {
        let needle = format!("'{}'", t.as_str());
        assert!(
            content_sql.contains(&needle),
            "content sql missing {needle}"
        );
    }
    for m in [
        SessionMode::DailySprint,
        SessionMode::TopicDrill,
        SessionMode::FullCbt,
        SessionMode::Detox,
    ] {
        let needle = format!("'{}'", m.as_str());
        assert!(user_sql.contains(&needle), "user sql missing {needle}");
    }
}

#[test]
fn skipped_sure_attempt_does_not_set_false_mastery_flag() {
    let (mut engine, _dir) = temp_engine("skip_fm", "dev_a");
    let ts = 1_766_000_000_000;
    let payload = SyncEventPayload::Attempt {
        attempt_id: "skip_1".into(),
        session_id: None,
        item_id: "q_skip".into(),
        topic_id: "os.scheduling".into(),
        q_type: QuestionType::Mcq,
        marks: 2,
        score_delta: 0.0,
        is_correct: false,
        is_skipped: true,
        elapsed_ms: 5_000,
        expected_ms: 165_000,
        confidence: ConfidenceLevel::Sure,
        fsrs_rating: 1,
        prev_state: None,
        elapsed_days_f32: 0.0,
        new_stability: 1.0,
        new_stability_fast: 0.8,
        new_difficulty: 5.0,
        next_due_ms: ts + MS_PER_DAY_MS,
    };
    engine.record_event(ts, &payload).unwrap();
    let fm: i64 = engine
        .conn
        .query_row(
            "SELECT false_mastery_flag FROM fsrs_states WHERE item_id = 'q_skip'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fm, 0, "skipped attempt must not trigger false_mastery_flag");
}

#[test]
fn bookmarks_notes_and_checkpoints_replay_deterministically() {
    let (mut dev_a, _da) = temp_engine("ann_a", "dev_a");
    let (mut dev_b, _db) = temp_engine("ann_b", "dev_b");
    let ts = 1_766_000_000_000;
    let events = [
        (
            "01ARZ3NDEKTSV4RRFFQ69G5FB1",
            ts,
            SyncEventPayload::BookmarkSet {
                item_id: "q1".into(),
                bookmarked: true,
            },
        ),
        (
            "01ARZ3NDEKTSV4RRFFQ69G5FB2",
            ts + 1000,
            SyncEventPayload::QuestionNoteSet {
                item_id: "q1".into(),
                note_text: "Watch tag bits!".into(),
            },
        ),
        (
            "01ARZ3NDEKTSV4RRFFQ69G5FB3",
            ts + 2000,
            SyncEventPayload::BookmarkSet {
                item_id: "q1".into(),
                bookmarked: false,
            },
        ),
        (
            "01ARZ3NDEKTSV4RRFFQ69G5FB4",
            ts + 3000,
            SyncEventPayload::CheckpointSaved {
                checkpoint_id: "cp1".into(),
                label: "Baseline".into(),
                is_baseline: true,
                attempts_n: 10,
                snapshot_json: "{}".into(),
            },
        ),
    ];
    for (id, t, p) in &events {
        insert_raw_event(&mut dev_a, id, "dev_a", *t, p);
    }
    for (id, t, p) in events.iter().rev() {
        insert_raw_event(&mut dev_b, id, "dev_b", *t, p);
    }
    assert_eq!(dev_a.replay_all_events().unwrap(), 4);
    assert_eq!(dev_b.replay_all_events().unwrap(), 4);

    let read_state = |e: &StorageEngine| {
        let bm: (i64, String) = e
            .conn
            .query_row(
                "SELECT is_bookmarked, note_text FROM question_bookmarks WHERE item_id = 'q1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let cp: (String, i64, i64) = e
            .conn
            .query_row(
                "SELECT label, is_baseline, attempts_n FROM diagnostic_checkpoints WHERE checkpoint_id = 'cp1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        (bm, cp)
    };
    assert_eq!(
        read_state(&dev_a),
        ((0, "Watch tag bits!".into()), ("Baseline".into(), 1, 10))
    );
    assert_eq!(read_state(&dev_a), read_state(&dev_b));
}

#[test]
fn lww_bookmark_note_and_fsrs_out_of_order_and_single_baseline_guards() {
    let (mut dev_a, _da) = temp_engine("lww_a", "dev_a");
    let (mut dev_b, _db) = temp_engine("lww_b", "dev_b");
    let ts = 1_766_000_000_000;

    // Independent fields on question_bookmarks must not clobber each other when arriving out of order.
    let bm_old = SyncEventPayload::BookmarkSet {
        item_id: "q1".into(),
        bookmarked: true,
    };
    let bm_new = SyncEventPayload::BookmarkSet {
        item_id: "q1".into(),
        bookmarked: false,
    };
    let note_mid = SyncEventPayload::QuestionNoteSet {
        item_id: "q1".into(),
        note_text: "Keep me".into(),
    };
    insert_raw_event(
        &mut dev_a,
        "01ARZ3NDEKTSV4RRFFQ69G5FC1",
        "dev_a",
        ts,
        &bm_old,
    );
    insert_raw_event(
        &mut dev_a,
        "01ARZ3NDEKTSV4RRFFQ69G5FC2",
        "dev_a",
        ts + 1000,
        &note_mid,
    );
    insert_raw_event(
        &mut dev_a,
        "01ARZ3NDEKTSV4RRFFQ69G5FC3",
        "dev_a",
        ts + 2000,
        &bm_new,
    );

    // Reverse arrival order without replay: LWW guards must keep newer bookmark=0 and note="Keep me".
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC3",
        "dev_b",
        ts + 2000,
        &bm_new,
    );
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC2",
        "dev_b",
        ts + 1000,
        &note_mid,
    );
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC1",
        "dev_b",
        ts,
        &bm_old,
    );

    let read_bm = |e: &StorageEngine| {
        e.conn
            .query_row(
                "SELECT is_bookmarked, bookmark_updated_at_ms, note_text, note_updated_at_ms FROM question_bookmarks WHERE item_id = 'q1'",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)),
            )
            .unwrap()
    };
    assert_eq!(read_bm(&dev_a), (0, ts + 2000, "Keep me".into(), ts + 1000));
    assert_eq!(read_bm(&dev_a), read_bm(&dev_b));

    // Out-of-order attempt projection preserves newer fsrs_states review timestamp while accumulating reps/lapses/fm.
    let newer = SyncEventPayload::Attempt {
        attempt_id: "a_new".into(),
        session_id: None,
        item_id: "q_ooo".into(),
        topic_id: "coa.cache_mem".into(),
        q_type: QuestionType::Mcq,
        marks: 2,
        score_delta: 2.0,
        is_correct: true,
        is_skipped: false,
        elapsed_ms: 40_000,
        expected_ms: 165_000,
        confidence: ConfidenceLevel::Sure,
        fsrs_rating: 4,
        prev_state: None,
        elapsed_days_f32: 1.0,
        new_stability: 12.0,
        new_stability_fast: 9.0,
        new_difficulty: 4.0,
        next_due_ms: ts + 900_000,
    };
    let older = attempt_payload(
        "a_old",
        "q_ooo",
        ConfidenceLevel::Sure,
        false,
        1,
        ts + 10_000,
    );
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC5",
        "dev_b",
        ts + 5000,
        &newer,
    );
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC4",
        "dev_b",
        ts,
        &older,
    );
    let (stab, due, last_ms, reps, lapses, fm): (f64, i64, i64, i64, i64, i64) = dev_b
        .conn
        .query_row(
            "SELECT stability, due_at_ms, last_review_ms, reps, lapses, false_mastery_flag FROM fsrs_states WHERE item_id = 'q_ooo'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    assert!((stab - 12.0).abs() < 1e-6);
    assert_eq!(
        (due, last_ms, reps, lapses, fm),
        (ts + 900_000, ts + 5000, 2, 1, 1)
    );

    // Partial unique index enforces at most one baseline checkpoint (ON CONFLICT DO NOTHING).
    let cp1 = SyncEventPayload::CheckpointSaved {
        checkpoint_id: "cp_b1".into(),
        label: "Baseline 1".into(),
        is_baseline: true,
        attempts_n: 10,
        snapshot_json: "{}".into(),
    };
    let cp2 = SyncEventPayload::CheckpointSaved {
        checkpoint_id: "cp_b2".into(),
        label: "Baseline 2".into(),
        is_baseline: true,
        attempts_n: 12,
        snapshot_json: "{}".into(),
    };
    insert_raw_event(&mut dev_b, "01ARZ3NDEKTSV4RRFFQ69G5FC6", "dev_b", ts, &cp1);
    insert_raw_event(
        &mut dev_b,
        "01ARZ3NDEKTSV4RRFFQ69G5FC7",
        "dev_b",
        ts + 1000,
        &cp2,
    );
    let (total_cps, baselines): (i64, i64) = dev_b
        .conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(is_baseline), 0) FROM diagnostic_checkpoints",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    // Both devices' checkpoint snapshots are preserved; the later one is demoted to is_baseline = 0.
    assert_eq!((total_cps, baselines), (2, 1));

    // Negative attempts_n rejected by CHECK constraint.
    assert!(
        dev_b
            .conn
            .execute(
                "INSERT INTO diagnostic_checkpoints (checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snapshot_json)
                 VALUES ('cp_neg', 'Bad', 0, 1, -1, '{}')",
                [],
            )
            .is_err()
    );
}

#[test]
fn repeat_of_constraints_enforced_in_content_schema_v4() {
    let dir = TempDirGuard::new("repeat_of_v4");
    let content = dir.path().join("content.db");
    let conn = StorageEngine::create_content_db(&content, "rep", "v4", 0).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem', 'coa', 'Cache', 3.0, 60, 0)",
        [],
    )
    .unwrap();
    // Self-reference rejected.
    assert!(
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                gradeable, source_label, search_title, year, deprecated_2027, repeat_of,
                answer_source, prompt_ast, answer_json, solution_ast
             ) VALUES ('q_self', 'coa.cache_mem', 'MCQ', 1, 0.0, 60, 2, 0, 'S', 'T', 2024, 0, 'q_self', 'DERIVED', '[]', NULL, '[]')",
            [],
        )
        .is_err()
    );
    // Dangling FK rejected on commit.
    assert!(
        conn.execute(
            "INSERT INTO questions (
                id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
                gradeable, source_label, search_title, year, deprecated_2027, repeat_of,
                answer_source, prompt_ast, answer_json, solution_ast
             ) VALUES ('q_dang', 'coa.cache_mem', 'MCQ', 1, 0.0, 60, 2, 0, 'S', 'T', 2024, 0, 'missing', 'DERIVED', '[]', NULL, '[]')",
            [],
        )
        .is_err()
    );
}

#[test]
fn upgrades_populated_v010_user_db_to_latest() {
    let dir = TempDirGuard::new("upgrade_v010_to_v020");
    let content_path = dir.path().join("content.db");
    let _ = StorageEngine::create_content_db(&content_path, "mig", "v4", 0).unwrap();
    let user_path = dir.path().join("user.db");

    // Seed a realistic v0.1.0 database (migrations 001..005, user_version = 5).
    {
        let mut conn = Connection::open(&user_path).unwrap();
        let v010_migrations = rusqlite_migration::Migrations::new(vec![
            rusqlite_migration::M::up(include_str!("../migrations/user/001_init.sql")),
            rusqlite_migration::M::up(include_str!("../migrations/user/002_session_events.sql")),
            rusqlite_migration::M::up(include_str!("../migrations/user/003_perf_indexes.sql")),
            rusqlite_migration::M::up(include_str!(
                "../migrations/user/004_item_attempt_index.sql"
            )),
            rusqlite_migration::M::up(include_str!("../migrations/user/005_topic_fsrs_states.sql")),
        ]);
        v010_migrations.to_latest(&mut conn).unwrap();
        let ver: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 5);

        let ts = 1_760_000_000_000i64;
        let events = [
            (
                "01ARZ3NDEKTSV4RRFFQ69G5GA1",
                ts,
                SyncEventPayload::PrefUpdated {
                    key: "exam_date_iso".into(),
                    val_json: "\"2027-02-07\"".into(),
                },
            ),
            (
                "01ARZ3NDEKTSV4RRFFQ69G5GA2",
                ts + 1000,
                SyncEventPayload::SessionStarted {
                    session_id: "s_v010".into(),
                    mode: "DAILY_SPRINT".into(),
                },
            ),
            (
                "01ARZ3NDEKTSV4RRFFQ69G5GA3",
                ts + 2000,
                attempt_payload(
                    "a_v010",
                    "q_v010",
                    ConfidenceLevel::Sure,
                    false,
                    1,
                    ts + 86_400_000,
                ),
            ),
            (
                "01ARZ3NDEKTSV4RRFFQ69G5GA4",
                ts + 3000,
                SyncEventPayload::ErrorTag {
                    attempt_id: "a_v010".into(),
                    tag: ErrorCategory::ConceptGap,
                },
            ),
            (
                "01ARZ3NDEKTSV4RRFFQ69G5GA5",
                ts + 4000,
                SyncEventPayload::SessionFinished {
                    session_id: "s_v010".into(),
                    total_score: -0.66,
                    neg_bleed: 0.66,
                },
            ),
        ];
        let tx = conn.transaction().unwrap();
        for (eid, ev_ts, payload) in &events {
            let json = serde_json::to_string(payload).unwrap();
            tx.execute(
                "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
                 VALUES (?1, 'dev_v010', ?2, ?3, ?4)",
                params![eid, payload.event_type(), json, ev_ts],
            )
            .unwrap();
            StorageEngine::project_event(&tx, *ev_ts, payload).unwrap();
        }
        tx.execute(
            "INSERT INTO topic_fsrs_states (
                topic_id, stability, stability_fast, difficulty,
                last_review_ms, last_attempt_id, reps, lapses, real_correct_n
             ) VALUES ('coa.cache_mem', 1.5, 1.5, 5.0, ?1, 'a_v010', 1, 1, 0)",
            params![ts + 2000],
        )
        .unwrap();
        tx.commit().unwrap();
    }

    // Open with production StorageEngine::open (runs 006 + 007 + 008 automatically).
    let mut engine = StorageEngine::open(&user_path, &content_path, "dev_v020".into()).unwrap();
    let ver: i64 = engine
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver, 8);
    for (tbl, expected) in [
        ("sync_events", 5i64),
        ("attempts", 1),
        ("fsrs_states", 1),
        ("mock_sessions", 1),
        ("user_prefs", 1),
        ("topic_fsrs_states", 1),
    ] {
        let got: i64 = engine
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {tbl}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(got, expected, "table {tbl}");
    }

    // New event types write cleanly into widened CHECK constraint and replay deterministically.
    let ts_new = 1_760_100_000_000i64;
    engine
        .record_event(
            ts_new,
            &SyncEventPayload::BookmarkSet {
                item_id: "q_v010".into(),
                bookmarked: true,
            },
        )
        .unwrap();
    engine
        .record_event(
            ts_new + 10,
            &SyncEventPayload::QuestionNoteSet {
                item_id: "q_v010".into(),
                note_text: "Review cache split".into(),
            },
        )
        .unwrap();
    engine
        .record_event(
            ts_new + 20,
            &SyncEventPayload::CheckpointSaved {
                checkpoint_id: "cp_after_upgrade".into(),
                label: "Post-upgrade".into(),
                is_baseline: true,
                attempts_n: 1,
                snapshot_json: "{}".into(),
            },
        )
        .unwrap();
    let before = dump_projection(&engine);
    assert_eq!(engine.replay_all_events().unwrap(), 8);
    assert_eq!(before, dump_projection(&engine));
    drop(engine);

    // Re-opening is an idempotent no-op.
    let reopened = StorageEngine::open(&user_path, &content_path, "dev_v020".into()).unwrap();
    let ver2: i64 = reopened
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(ver2, 8);
    let bookmarks: i64 = reopened
        .conn
        .query_row("SELECT COUNT(*) FROM question_bookmarks", [], |r| r.get(0))
        .unwrap();
    let checkpoints: i64 = reopened
        .conn
        .query_row("SELECT COUNT(*) FROM diagnostic_checkpoints", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!((bookmarks, checkpoints), (1, 1));
}
