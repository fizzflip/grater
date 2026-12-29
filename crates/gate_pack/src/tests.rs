use super::*;
use crate::assets::load_keep_color_shas;
use crate::manifest::ManifestQuestion;
use crate::markdown_ast::compile_blocks;
use gate_domain::{AstBlock, InlineNode, split_question_md};
use gate_storage::CONTENT_SCHEMA_VERSION;
use std::path::PathBuf;

#[test]
fn split_question_md_extracts_prompt_and_solution() {
    let sample = "---\nid: CS-2025-Q1\n---\n\n### Prompt\n\nWhat is $2+2$?\n\n### Solution\n\n$4$ because arithmetic.\n";
    let (p, s) = split_question_md(sample).unwrap();
    assert_eq!(p, "What is $2+2$?");
    assert_eq!(s, "$4$ because arithmetic.");
}

#[test]
fn compile_blocks_handles_paragraph_code_and_list() {
    let blocks = compile_blocks("Intro text.\n\n```c\nint x = 1;\n```\n\n- one\n- two\n");
    assert!(matches!(blocks[0], AstBlock::Paragraph { .. }));
    assert!(
        matches!(&blocks[1], AstBlock::CodeBlock { lang, code } if lang == "c" && code.contains("int x"))
    );
    assert!(matches!(&blocks[2], AstBlock::BulletList { items } if items.len() == 2));
}

#[test]
fn compile_blocks_loose_nested_lists_and_coalesces_text() {
    let md = "1. First item k<n.\n\n2. Second item.\n   - Nested child.\n\n3. Third item.\n";
    let blocks = compile_blocks(md);
    assert_eq!(blocks.len(), 1);
    match &blocks[0] {
        AstBlock::BulletList { items } => {
            assert!(
                items.iter().all(|it| !it.is_empty()),
                "unexpected empty bullet_list item: {items:?}"
            );
            assert_eq!(items.len(), 4);
            assert!(matches!(
                &items[0][..],
                [InlineNode::Text { v }] if v == "First item k<n."
            ));
            assert!(matches!(
                &items[2][..],
                [InlineNode::Text { v }] if v == "Nested child."
            ));
        }
        other => panic!("expected BulletList, got {other:?}"),
    }
}

#[test]
fn compile_blocks_preserves_http_links_and_relational_algebra_notation() {
    let md = "See [RFC 9112](https://httpwg.org/specs/rfc9112.html) and [(A>10) OR (B=18)](r).";
    let blocks = compile_blocks(md);
    assert_eq!(blocks.len(), 1);
    match &blocks[0] {
        AstBlock::Paragraph { inlines } => match &inlines[..] {
            [InlineNode::Text { v }] => assert_eq!(
                v,
                "See RFC 9112 (https://httpwg.org/specs/rfc9112.html) and [(A>10) OR (B=18)](r)."
            ),
            other => panic!("unexpected inlines: {other:?}"),
        },
        other => panic!("expected Paragraph, got {other:?}"),
    }
}

#[test]
fn split_question_md_handles_solution_token_order() {
    let bad = "---\nid: x\n---\n\n### Solution\n\nS\n\n### Prompt\n\nP\n";
    assert!(split_question_md(bad).is_err());
}

#[test]
fn pack_options_profile_ids_and_keep_color_loader() {
    assert_eq!(PackOptions::default().profile_id(), "raw");
    let gray = PackOptions {
        asset_mode: AssetMode::GrayLossless,
        ..Default::default()
    };
    assert_eq!(gray.profile_id(), "gray_l15_86_p6_vp8l");
    let hybrid = PackOptions {
        keep_color_file: Some(PathBuf::from("keep.txt")),
        ..gray
    };
    assert_eq!(hybrid.profile_id(), "hybrid_gray_l15_86_p6_vp8l");

    let dir = gate_test_support::TempDirGuard::new("keep_color");
    let good_list = dir.path().join("good.txt");
    std::fs::write(&good_list, "# comment\n\nQ1  # pie chart\n").unwrap();
    let bad_list = dir.path().join("bad.txt");
    std::fs::write(&bad_list, "Q_MISSING\n").unwrap();
    let qs = vec![ManifestQuestion {
        id: "Q1".into(),
        topic_id: "ga.quant".into(),
        q_type: "MCQ".into(),
        marks: Some(1),
        neg_marks: 0.0,
        expected_secs: 90,
        difficulty: 2,
        gradeable: true,
        source_label: "GATE Q1".into(),
        year: 2024,
        deprecated_2027: false,
        answer_source: "OFFICIAL".into(),
        discrepancy_ids: vec![],
        repeat_of: None,
        answer_raw: Some("A".into()),
        answer: None,
        crops: vec!["sha_a".into(), "sha_b".into()],
        search_title: "t".into(),
        md_path: "q.md".into(),
    }];
    let resolved = load_keep_color_shas(Some(&good_list), &qs).unwrap();
    assert!(resolved.contains("sha_a") && resolved.contains("sha_b"));
    assert_eq!(resolved.len(), 2);
    assert!(load_keep_color_shas(Some(&bad_list), &qs).is_err());
}

#[test]
fn build_pack_compiles_full_corpus() {
    let root = gate_test_support::repo_root(env!("CARGO_MANIFEST_DIR"));
    let repo = root.join("content_repo");
    if !repo.join("manifest.json").is_file() || !root.join("gate-pyq").is_dir() {
        return;
    }
    let dir = gate_test_support::TempDirGuard::new("pack_unit");
    let out = dir.path().join("content.db");
    let report = build_pack(&repo, &out).unwrap();
    assert_eq!(report.schema_ver, CONTENT_SCHEMA_VERSION);
    assert_eq!(report.topics, 56);
    assert_eq!(report.concept_cards, 23);
    assert_eq!(report.questions, 3406);
    assert_eq!(report.gradeable, 1505);
    assert_eq!(report.deprecated_2027, 165);
    assert_eq!(report.assets, 3871);
    assert_eq!(report.fts_rows, 3406 + 23);
}

#[test]
fn compile_concept_cards_validates_and_emits_callout_table_and_fts() {
    use crate::cards::compile_concept_cards;
    use std::collections::HashSet;

    let dir = gate_test_support::TempDirGuard::new("cards_unit");
    let repo = dir.path().join("repo");
    let cards_dir = repo.join("cards");
    std::fs::create_dir_all(&cards_dir).unwrap();
    let db = dir.path().join("content.db");
    let mut conn = gate_storage::StorageEngine::create_content_db(&db, "p", "v", 0).unwrap();
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027)
         VALUES ('coa.cache_mem', 'coa', 'Cache', 3.0, 60, 0)",
        [],
    )
    .unwrap();
    let valid_topics: HashSet<&str> = ["coa.cache_mem"].into_iter().collect();

    std::fs::write(
        cards_dir.join("coa.cache_mem.yaml"),
        "topic_id: coa.cache_mem\ncards:\n  - id: c1\n    category: TRAP\n    title: \"Tag split?\"\n    formula: 'T=A-I-O'\n    trap: \"Shrink index\"\n    students_think: \"Constant\"\n    actually: \"Grows\"\n    compare:\n      - label: \"Direct\"\n        detail: \"k=1\"\n",
    )
    .unwrap();
    let tx = conn.transaction().unwrap();
    let (n, fts) = compile_concept_cards(&tx, &repo, &valid_topics).unwrap();
    assert_eq!((n, fts), (1, 1));
    let ast_json: String = tx
        .query_row(
            "SELECT ast_json FROM concept_cards WHERE id = 'c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(ast_json.contains("\"t\":\"callout\""));
    assert!(ast_json.contains("\"style\":\"formula\""));
    assert!(ast_json.contains("\"style\":\"trap\""));
    assert!(ast_json.contains("\"style\":\"intuition\""));
    assert!(ast_json.contains("\"t\":\"table\""));
    let fts_type: String = tx
        .query_row(
            "SELECT entity_type FROM search_fts WHERE entity_id = 'c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fts_type, "CARD");
    drop(tx);

    // Reject unknown category and unknown topic_id.
    std::fs::write(
        cards_dir.join("bad.yaml"),
        "topic_id: coa.cache_mem\ncards:\n  - id: c2\n    category: BOGUS\n    title: \"x\"\n",
    )
    .unwrap();
    let tx = conn.transaction().unwrap();
    assert!(compile_concept_cards(&tx, &repo, &valid_topics).is_err());
    drop(tx);

    std::fs::write(
        cards_dir.join("bad.yaml"),
        "topic_id: no.such\ncards:\n  - id: c2\n    category: CONCEPT\n    title: \"x\"\n",
    )
    .unwrap();
    let tx = conn.transaction().unwrap();
    assert!(compile_concept_cards(&tx, &repo, &valid_topics).is_err());
}

#[test]
fn strip_tex_for_fts_removes_layout_tokens_and_keeps_math_terms() {
    use crate::cards::strip_tex_for_fts;

    let stripped = strip_tex_for_fts(
        r"\text{AMAT} = \operatorname{HIT} + \frac{\bigl(1 - p\bigr)}{2} \quad \left\lfloor \log_2 n \right\rfloor",
    );
    assert!(stripped.contains("AMAT"), "got {stripped}");
    assert!(stripped.contains("HIT"), "got {stripped}");
    assert!(!stripped.contains("frac"), "got {stripped}");
    assert!(!stripped.contains("operatorname"), "got {stripped}");
    assert!(!stripped.contains("bigl"), "got {stripped}");
    assert!(!stripped.contains("quad"), "got {stripped}");
    assert!(!stripped.contains("left"), "got {stripped}");
}

#[test]
fn cards_source_sha256_changes_when_card_yaml_changes() {
    use crate::cards::cards_source_sha256;

    let dir = gate_test_support::TempDirGuard::new("cards_sha");
    let cards_dir = dir.path().join("cards");
    std::fs::create_dir_all(&cards_dir).unwrap();
    std::fs::write(cards_dir.join("a.yaml"), "topic_id: a\ncards: []\n").unwrap();
    let h1 = cards_source_sha256(dir.path()).unwrap();
    std::fs::write(
        cards_dir.join("a.yaml"),
        "topic_id: a\n# changed\ncards: []\n",
    )
    .unwrap();
    let h2 = cards_source_sha256(dir.path()).unwrap();
    assert_ne!(h1, h2);
}

#[test]
fn load_ocr_fts_tokens_validates_schema_and_unknown_qids() {
    use crate::compiler::load_ocr_fts_tokens;
    use std::collections::HashSet;

    let dir = gate_test_support::TempDirGuard::new("ocr_fts");
    let valid: HashSet<&str> = ["Q1"].into_iter().collect();
    let (empty, sha_none) = load_ocr_fts_tokens(dir.path(), &valid).unwrap();
    assert!(empty.is_empty() && sha_none.is_none());

    std::fs::write(
        dir.path().join("ocr_fts_tokens.json"),
        r#"{"schema_ver":1,"tokens_by_question":{"Q1":"context free subnet"}}"#,
    )
    .unwrap();
    let (map, sha) = load_ocr_fts_tokens(dir.path(), &valid).unwrap();
    assert_eq!(
        map.get("Q1").map(String::as_str),
        Some("context free subnet")
    );
    assert!(sha.is_some());

    // Reject unknown question id.
    std::fs::write(
        dir.path().join("ocr_fts_tokens.json"),
        r#"{"schema_ver":1,"tokens_by_question":{"Q_BAD":"foo"}}"#,
    )
    .unwrap();
    assert!(load_ocr_fts_tokens(dir.path(), &valid).is_err());

    // Reject unsupported schema_ver.
    std::fs::write(
        dir.path().join("ocr_fts_tokens.json"),
        r#"{"schema_ver":2,"tokens_by_question":{}}"#,
    )
    .unwrap();
    assert!(load_ocr_fts_tokens(dir.path(), &valid).is_err());
}
