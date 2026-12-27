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
    assert_eq!(report.questions, 3406);
    assert_eq!(report.gradeable, 1505);
    assert_eq!(report.deprecated_2027, 165);
    assert_eq!(report.assets, 3871);
    assert_eq!(report.fts_rows, 3406);
}
