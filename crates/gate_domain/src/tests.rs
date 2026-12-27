use super::*;

#[test]
fn parse_mcq_and_reject_mta() {
    assert_eq!(
        parse_official_answer(QuestionType::Mcq, "B").unwrap(),
        AnswerSpec::Mcq {
            alternatives: vec![1]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Mcq, "C OR D").unwrap(),
        AnswerSpec::Mcq {
            alternatives: vec![2, 3]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Mcq, "c or d").unwrap(),
        AnswerSpec::Mcq {
            alternatives: vec![2, 3]
        }
    );
    assert!(parse_official_answer(QuestionType::Mcq, "MTA").is_err());
    assert!(parse_official_answer(QuestionType::Mcq, "Marks to All").is_err());
    assert!(parse_official_answer(QuestionType::Mcq, "").is_err());
    assert!(parse_official_answer(QuestionType::Mcq, "E").is_err());
    assert!(parse_official_answer(QuestionType::Mcq, "A, B").is_err());
    assert!(parse_official_answer(QuestionType::Mcq, "A/B").is_err());
}

#[test]
fn parse_msq_alternatives() {
    assert_eq!(
        parse_official_answer(QuestionType::Msq, "A;C").unwrap(),
        AnswerSpec::Msq {
            alternatives: vec![5]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Msq, "A; A").unwrap(),
        AnswerSpec::Msq {
            alternatives: vec![1]
        }
    );
    // "A, C, D or C, D" -> masks A|C|D = 13 and C|D = 12
    assert_eq!(
        parse_official_answer(QuestionType::Msq, "A, C, D or C, D").unwrap(),
        AnswerSpec::Msq {
            alternatives: vec![12, 13]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Msq, "B,C,D").unwrap(),
        AnswerSpec::Msq {
            alternatives: vec![14]
        }
    );
    for bad in [
        "AB", "A; E", "A; BOGUS", "APPLE", "", "MTA", "A, C OR ", "OR A", "A/B",
    ] {
        assert!(
            parse_official_answer(QuestionType::Msq, bad).is_err(),
            "expected MSQ error for {bad:?}"
        );
    }
}

#[test]
fn parse_nat_multiple_ranges() {
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "13.3 to 13.3 OR 13.5 to 13.5").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(13.3, 13.3), (13.5, 13.5)]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "7").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(7.0, 7.0)]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "-5 to -2").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(-5.0, -2.0)]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "1e-3 to 2e-3").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(1e-3, 2e-3)]
        }
    );
    // Upstream 2016 keys use colon ranges; CS-2019-Q28 prints "26 to26".
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "11.0 : 11.0").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(11.0, 11.0)]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "-11.0 : -11.0").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(-11.0, -11.0)]
        }
    );
    assert_eq!(
        parse_official_answer(QuestionType::Nat, "26 to26").unwrap(),
        AnswerSpec::Nat {
            ranges: vec![(26.0, 26.0)]
        }
    );
    for bad in [
        "9 to 2",
        "-2 to -5",
        "10 to 5 OR 1 to 2",
        "1 to 2 to 3",
        "NaN",
        "inf",
        "-inf to 0",
        "abc",
        "",
        "MTA",
    ] {
        assert!(
            parse_official_answer(QuestionType::Nat, bad).is_err(),
            "expected NAT error for {bad:?}"
        );
    }
}

#[test]
fn serde_roundtrip_for_persisted_json() {
    let spec = parse_official_answer(QuestionType::Nat, "13.3 to 13.3 OR 13.5 to 13.5").unwrap();
    let json = serde_json::to_string(&spec).unwrap();
    assert_eq!(serde_json::from_str::<AnswerSpec>(&json).unwrap(), spec);

    let event = SyncEventPayload::Attempt {
        attempt_id: "a1".into(),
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
        fsrs_rating: 3,
        prev_state: Some(MemoryStateSnapshot {
            stability: 3.0,
            stability_fast: 2.4,
            difficulty: 5.0,
        }),
        elapsed_days_f32: 0.5,
        new_stability: 4.0,
        new_stability_fast: 3.2,
        new_difficulty: 5.0,
        next_due_ms: 1_766_100_000_000,
    };
    let json = serde_json::to_string(&event).unwrap();
    let back: SyncEventPayload = serde_json::from_str(&json).unwrap();
    match back {
        SyncEventPayload::Attempt {
            elapsed_days_f32,
            prev_state,
            ..
        } => {
            assert_eq!(elapsed_days_f32, 0.5);
            assert_eq!(prev_state.unwrap().stability_fast, 2.4);
        }
        _ => panic!("wrong event variant"),
    }

    let err_tag = SyncEventPayload::ErrorTag {
        attempt_id: "a1".into(),
        tag: ErrorCategory::MsqPartial,
    };
    let err_json = serde_json::to_string(&err_tag).unwrap();
    assert!(matches!(
        serde_json::from_str::<SyncEventPayload>(&err_json).unwrap(),
        SyncEventPayload::ErrorTag {
            tag: ErrorCategory::MsqPartial,
            ..
        }
    ));

    let pref = SyncEventPayload::PrefUpdated {
        key: "exam_date".into(),
        val_json: "\"2027-02-07\"".into(),
    };
    let pref_json = serde_json::to_string(&pref).unwrap();
    assert!(matches!(
        serde_json::from_str::<SyncEventPayload>(&pref_json).unwrap(),
        SyncEventPayload::PrefUpdated { key, .. } if key == "exam_date"
    ));

    let inlines = vec![
        InlineNode::Text { v: "hello".into() },
        InlineNode::Strong {
            children: vec![InlineNode::InlineMath { tex: "x^2".into() }],
        },
        InlineNode::Emphasis {
            children: vec![InlineNode::InlineCode { v: "int*".into() }],
        },
        InlineNode::LineBreak,
    ];
    let blocks = vec![
        AstBlock::Heading {
            level: 2,
            inlines: inlines.clone(),
        },
        AstBlock::Paragraph {
            inlines: inlines.clone(),
        },
        AstBlock::DisplayMath {
            tex: "\\sum_{i=1}^n i".into(),
            fallback_asset_id: Some("deadbeef".into()),
        },
        AstBlock::CodeBlock {
            lang: "c".into(),
            code: "return 0;".into(),
        },
        AstBlock::BulletList {
            items: vec![inlines.clone()],
        },
        AstBlock::Callout {
            style: "trap".into(),
            blocks: vec![AstBlock::Paragraph {
                inlines: inlines.clone(),
            }],
        },
        AstBlock::Table {
            headers: vec![inlines.clone()],
            rows: vec![vec![inlines]],
        },
        AstBlock::AssetImage {
            asset_id: "abc123".into(),
            alt: "crop".into(),
        },
    ];
    let blocks_json = serde_json::to_string(&blocks).unwrap();
    let blocks_back: Vec<AstBlock> = serde_json::from_str(&blocks_json).unwrap();
    assert_eq!(blocks_back.len(), 8);

    let syl_json = r#"{
        "version": "2027.1",
        "paper": "CS",
        "topics": [
            {"id": "ga.quant", "domain": "ga", "weight": 5.5, "mins": 45},
            {"id": "coa.mag_disk", "domain": "coa", "title": "Disk", "weight": 0.0, "mins": 15, "prereqs": ["ga.quant"], "deprecated_2027": true}
        ]
    }"#;
    let syl: SyllabusFile = serde_json::from_str(syl_json).unwrap();
    assert_eq!(syl.topics.len(), 2);
    assert!(syl.topics[1].deprecated_2027);
    assert!(syl.topics[0].prereqs.is_empty());
    assert_eq!(syl.topics[1].title.as_deref(), Some("Disk"));
    let syl_round = serde_json::to_string(&syl).unwrap();
    assert_eq!(
        serde_json::from_str::<SyllabusFile>(&syl_round)
            .unwrap()
            .topics
            .len(),
        2
    );
}

#[test]
fn all_upstream_official_answers_parse() {
    // Runs when the read-only gate-pyq fixture is present locally; skipped in CI.
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gate-pyq/data/questions.json");
    if !path.exists() {
        return;
    }
    let raw = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
    let (mut mcq, mut msq, mut nat, mut mta) = (0usize, 0usize, 0usize, 0usize);
    for row in rows {
        let Some(ans) = row.get("official_answer").and_then(|v| v.as_str()) else {
            continue;
        };
        if is_mta(ans) {
            mta += 1;
            continue;
        }
        let qt = match row.get("question_type").and_then(|v| v.as_str()) {
            Some("MCQ") => QuestionType::Mcq,
            Some("MSQ") => QuestionType::Msq,
            Some("NAT") => QuestionType::Nat,
            _ => continue, // legacy descriptive/fill-in types are outside MVRL
        };
        let spec = parse_official_answer(qt, ans)
            .unwrap_or_else(|e| panic!("{}: {:?} {:?}: {e}", row["question_id"], qt, ans));
        let json = serde_json::to_string(&spec).unwrap();
        assert_eq!(serde_json::from_str::<AnswerSpec>(&json).unwrap(), spec);
        match (&qt, &spec) {
            (QuestionType::Mcq, AnswerSpec::Mcq { alternatives }) => {
                assert!(!alternatives.is_empty());
                assert!(alternatives.iter().all(|&i| i <= 3));
                mcq += 1;
            }
            (QuestionType::Msq, AnswerSpec::Msq { alternatives }) => {
                assert!(!alternatives.is_empty());
                assert!(alternatives.iter().all(|&m| (1..=15).contains(&m)));
                msq += 1;
            }
            (QuestionType::Nat, AnswerSpec::Nat { ranges }) => {
                assert!(!ranges.is_empty());
                assert!(
                    ranges
                        .iter()
                        .all(|&(lo, hi)| lo.is_finite() && hi.is_finite() && lo <= hi)
                );
                nat += 1;
            }
            _ => panic!("mismatched AnswerSpec variant for {qt:?}"),
        }
    }
    assert_eq!(mta, 10, "expected 10 MTA official answers");
    assert_eq!(mcq, 1058, "expected 1058 gradeable MCQ official answers");
    assert_eq!(msq, 160, "expected 160 gradeable MSQ official answers");
    assert_eq!(nat, 462, "expected 462 gradeable NAT official answers");
    assert_eq!(
        mcq + msq + nat,
        1680,
        "expected all 1690 official answers minus 10 MTA"
    );
}

#[test]
fn enum_strings_match_serde_wire_format() {
    for (v, expected) in [
        (QuestionType::Mcq, "MCQ"),
        (QuestionType::Msq, "MSQ"),
        (QuestionType::Nat, "NAT"),
    ] {
        assert_eq!(v.as_str(), expected);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            format!("\"{expected}\"")
        );
    }
    for (v, expected) in [
        (ConfidenceLevel::Sure, "SURE"),
        (ConfidenceLevel::Fifty, "FIFTY"),
        (ConfidenceLevel::Guess, "GUESS"),
    ] {
        assert_eq!(v.as_str(), expected);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            format!("\"{expected}\"")
        );
    }
    for (v, expected) in [
        (ErrorCategory::ConceptGap, "CONCEPT_GAP"),
        (ErrorCategory::ForgotFormula, "FORGOT_FORMULA"),
        (ErrorCategory::SillyCalc, "SILLY_CALC"),
        (ErrorCategory::Misread, "MISREAD"),
        (ErrorCategory::MsqPartial, "MSQ_PARTIAL"),
        (ErrorCategory::TimePressure, "TIME_PRESSURE"),
    ] {
        assert_eq!(v.as_str(), expected);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            format!("\"{expected}\"")
        );
    }
    for (v, expected) in [
        (AnswerTier::Official, "OFFICIAL"),
        (AnswerTier::Derived, "DERIVED"),
        (AnswerTier::Discrepancy, "DISCREPANCY"),
        (AnswerTier::Excluded, "EXCLUDED"),
    ] {
        assert_eq!(v.as_str(), expected);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            format!("\"{expected}\"")
        );
    }
}

#[test]
fn classify_detox_priority_and_target_q_type() {
    // High bleed rate (mark-ratio >= 0.10) triggers SkipDiscipline.
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 3.0,
            mcq_n: 9,
            mcq_marks_possible: 9.0,
            msq_n: 10,
            msq_acc: 0.0,
            wrong_n: 10,
            calc_errs: 10,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SkipDiscipline
    );
    assert_eq!(
        DetoxPrescription::SkipDiscipline.target_q_type(),
        QuestionType::Mcq
    );

    // High-volume disciplined student (100 MCQs, 80% acc, 10 marks bled on 150 marks = 6.7%)
    // MUST NOT trigger SkipDiscipline, allowing MSQ/Calc coaching through.
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 10.0,
            mcq_n: 100,
            mcq_marks_possible: 150.0,
            reckless_wrong: 0,
            msq_n: 6,
            msq_acc: 0.33,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::MsqDeconstructor
    );

    // 1m vs 2m mark-ratio invariance: 3.0 lost on 30.0 marks = 0.10 triggers;
    // 3.0 lost on 32.0 marks = 0.09375 stays below threshold.
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 3.0,
            mcq_n: 15,
            mcq_marks_possible: 30.0,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SkipDiscipline
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 3.0,
            mcq_n: 16,
            mcq_marks_possible: 32.0,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SpeedLadder
    );

    // Reckless pattern: 2 wild guesses do not fire, 3 wild guesses with >= 1.5 bleed do.
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 2.0,
            mcq_n: 10,
            mcq_marks_possible: 20.0,
            reckless_wrong: 2,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SpeedLadder
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 1.5,
            mcq_n: 3,
            mcq_marks_possible: 6.0,
            reckless_wrong: 3,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SkipDiscipline
    );

    assert_eq!(
        classify_detox(&DetoxMetrics {
            total_bleed: 2.99,
            mcq_n: 9,
            mcq_marks_possible: 9.0,
            msq_n: 4,
            msq_acc: 0.54,
            wrong_n: 10,
            calc_errs: 10,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::MsqDeconstructor
    );
    assert_eq!(
        DetoxPrescription::MsqDeconstructor.target_q_type(),
        QuestionType::Msq
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            msq_n: 3,
            msq_acc: 0.0,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SpeedLadder
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            msq_n: 4,
            msq_acc: 0.55,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SpeedLadder
    );

    assert_eq!(
        classify_detox(&DetoxMetrics {
            msq_n: 4,
            msq_acc: 0.55,
            wrong_n: 5,
            calc_errs: 2,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::CalcSprint
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            msq_acc: 1.0,
            wrong_n: 8,
            calc_errs: 2,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::CalcSprint
    );
    assert_eq!(
        classify_detox(&DetoxMetrics {
            msq_acc: 1.0,
            wrong_n: 9,
            calc_errs: 2,
            ..DetoxMetrics::default()
        }),
        DetoxPrescription::SpeedLadder
    );
    assert_eq!(
        DetoxPrescription::CalcSprint.target_q_type(),
        QuestionType::Nat
    );
    assert_eq!(
        DetoxPrescription::SpeedLadder.target_q_type(),
        QuestionType::Mcq
    );
}

#[test]
fn answer_spec_format_display_covers_all_variants() {
    assert_eq!(
        AnswerSpec::Mcq {
            alternatives: vec![1]
        }
        .format_display(),
        "Option B"
    );
    assert_eq!(
        AnswerSpec::Mcq {
            alternatives: vec![2, 3]
        }
        .format_display(),
        "Option C or D"
    );
    assert_eq!(
        AnswerSpec::Msq {
            alternatives: vec![1]
        }
        .format_display(),
        "Option A"
    );
    assert_eq!(
        AnswerSpec::Msq {
            alternatives: vec![5]
        }
        .format_display(),
        "Options A, C"
    );
    assert_eq!(
        AnswerSpec::Msq {
            alternatives: vec![12, 13]
        }
        .format_display(),
        "Options C, D or A, C, D"
    );
    assert_eq!(
        AnswerSpec::Nat {
            ranges: vec![(10.0, 10.0)]
        }
        .format_display(),
        "10"
    );
    assert_eq!(
        AnswerSpec::Nat {
            ranges: vec![(-0.0, -0.0)]
        }
        .format_display(),
        "0"
    );
    assert_eq!(
        AnswerSpec::Nat {
            ranges: vec![(10.0, 10.5)]
        }
        .format_display(),
        "10 to 10.5"
    );
    assert_eq!(
        AnswerSpec::Nat {
            ranges: vec![(13.3, 13.3), (13.5, 13.5)]
        }
        .format_display(),
        "13.3 or 13.5"
    );
}
