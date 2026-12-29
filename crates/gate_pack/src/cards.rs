//! Compiler for authored `content_repo/cards/*.yaml` -> `concept_cards` + `search_fts`.
//!
//! Emits explicitly typed `AstBlock::Callout` (`formula`, `trap`, `intuition`) and
//! `AstBlock::Table` (2-column look-alike comparison) blocks — zero regex heuristics.

use anyhow::{Context, Result, bail};
use gate_domain::{AstBlock, InlineNode};
use rusqlite::{Transaction, params};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct CardFile {
    topic_id: String,
    cards: Vec<CardDef>,
}

#[derive(Debug, Deserialize)]
struct CompareRow {
    label: String,
    detail: String,
}

#[derive(Debug, Deserialize)]
struct CardDef {
    id: String,
    category: String,
    title: String,
    #[serde(default)]
    recognition_cue: Option<String>,
    #[serde(default)]
    formula: Option<String>,
    #[serde(default)]
    when_to_use: Option<String>,
    #[serde(default)]
    trap: Option<String>,
    #[serde(default)]
    students_think: Option<String>,
    #[serde(default)]
    actually: Option<String>,
    #[serde(default)]
    compare: Vec<CompareRow>,
    #[serde(default)]
    mini_example: Option<String>,
    #[serde(default)]
    exam_checklist: Vec<String>,
    #[serde(default)]
    code_c: Option<String>,
}

fn text_para(text: &str) -> AstBlock {
    AstBlock::Paragraph {
        inlines: vec![InlineNode::Text {
            v: text.trim().to_string(),
        }],
    }
}

/// Strips LaTeX command wrappers and layout tokens for clean FTS5 indexing,
/// leaving raw TeX untouched inside `ast_json` for `flutter_math_fork`.
pub(crate) fn strip_tex_for_fts(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len());
    let chars: Vec<char> = tex.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' {
            i += 1;
            if i < chars.len() && !chars[i].is_ascii_alphabetic() {
                // Spacing escapes like \, \; \! or escaped symbols like \#
                if chars[i] == '#' {
                    out.push('#');
                } else {
                    out.push(' ');
                }
                i += 1;
                continue;
            }
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let cmd: String = chars[start..i].iter().collect();
            match cmd.as_str() {
                "text" | "operatorname" | "frac" | "binom" | "bigl" | "bigr" | "left" | "right"
                | "quad" | "qquad" | "cdot" | "times" | "lfloor" | "rfloor" | "lceil" | "rceil"
                | "sum" | "prod" | "mid" | "cap" | "cup" | "subseteq" | "subsetneq" | "iff"
                | "Rightarrow" | "to" | "emptyset" | "varepsilon" | "lambda" | "equiv" | "land"
                | "le" | "ge" | "in" => {
                    out.push(' ');
                }
                _ => {
                    out.push(' ');
                    out.push_str(&cmd);
                    out.push(' ');
                }
            }
            continue;
        }
        if matches!(ch, '{' | '}' | '$' | '^' | '_') {
            out.push(' ');
        } else {
            out.push(ch);
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_card_yaml_paths(repo: &Path) -> Result<Vec<PathBuf>> {
    let cards_dir = repo.join("cards");
    if !cards_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in
        std::fs::read_dir(&cards_dir).with_context(|| format!("reading {}", cards_dir.display()))?
    {
        let path = entry
            .with_context(|| format!("reading entry in {}", cards_dir.display()))?
            .path();
        if path.is_file()
            && matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("yaml" | "yml")
            )
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

/// Deterministic SHA-256 over all sorted `repo/cards/*.yaml` files (None when absent).
pub(crate) fn cards_source_sha256(repo: &Path) -> Result<Option<String>> {
    let paths = collect_card_yaml_paths(repo)?;
    if paths.is_empty() {
        return Ok(None);
    }
    let mut hasher = Sha256::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(
            std::fs::read(&path).with_context(|| format!("hashing card {}", path.display()))?,
        );
        hasher.update(b"\0");
    }
    Ok(Some(hex::encode(hasher.finalize())))
}

fn build_card_ast_and_search(card: &CardDef) -> (Vec<AstBlock>, String) {
    let mut blocks = Vec::new();
    let mut search_parts = Vec::new();

    if let Some(cue) = card.recognition_cue.as_deref()
        && !cue.trim().is_empty()
    {
        blocks.push(text_para(&format!("Recognition cue: {cue}")));
        search_parts.push(cue.to_string());
    }
    if let Some(formula) = card.formula.as_deref()
        && !formula.trim().is_empty()
    {
        let mut inner = vec![AstBlock::DisplayMath {
            tex: formula.trim().to_string(),
            fallback_asset_id: None,
        }];
        if let Some(when) = card.when_to_use.as_deref()
            && !when.trim().is_empty()
        {
            inner.push(text_para(when));
            search_parts.push(when.to_string());
        }
        blocks.push(AstBlock::Callout {
            style: "formula".into(),
            blocks: inner,
        });
        let clean_formula = strip_tex_for_fts(formula);
        if !clean_formula.is_empty() {
            search_parts.push(clean_formula);
        }
    } else if let Some(when) = card.when_to_use.as_deref()
        && !when.trim().is_empty()
    {
        blocks.push(text_para(when));
        search_parts.push(when.to_string());
    }

    if let Some(trap) = card.trap.as_deref()
        && !trap.trim().is_empty()
    {
        blocks.push(AstBlock::Callout {
            style: "trap".into(),
            blocks: vec![text_para(trap)],
        });
        search_parts.push(trap.to_string());
    }

    if card.students_think.is_some() || card.actually.is_some() {
        let mut inner = Vec::new();
        if let Some(st) = card.students_think.as_deref()
            && !st.trim().is_empty()
        {
            inner.push(AstBlock::Paragraph {
                inlines: vec![
                    InlineNode::Strong {
                        children: vec![InlineNode::Text {
                            v: "Intuition trap: ".into(),
                        }],
                    },
                    InlineNode::Text {
                        v: st.trim().to_string(),
                    },
                ],
            });
            search_parts.push(st.to_string());
        }
        if let Some(ac) = card.actually.as_deref()
            && !ac.trim().is_empty()
        {
            inner.push(AstBlock::Paragraph {
                inlines: vec![
                    InlineNode::Strong {
                        children: vec![InlineNode::Text {
                            v: "Actually: ".into(),
                        }],
                    },
                    InlineNode::Text {
                        v: ac.trim().to_string(),
                    },
                ],
            });
            search_parts.push(ac.to_string());
        }
        if !inner.is_empty() {
            blocks.push(AstBlock::Callout {
                style: "intuition".into(),
                blocks: inner,
            });
        }
    }

    if !card.compare.is_empty() {
        let headers = vec![
            vec![InlineNode::Text {
                v: "Concept".into(),
            }],
            vec![InlineNode::Text {
                v: "Key difference".into(),
            }],
        ];
        let mut rows = Vec::with_capacity(card.compare.len());
        for row in &card.compare {
            rows.push(vec![
                vec![InlineNode::Text {
                    v: row.label.trim().to_string(),
                }],
                vec![InlineNode::Text {
                    v: row.detail.trim().to_string(),
                }],
            ]);
            search_parts.push(format!("{}: {}", row.label, row.detail));
        }
        blocks.push(AstBlock::Table { headers, rows });
    }

    if let Some(ex) = card.mini_example.as_deref()
        && !ex.trim().is_empty()
    {
        blocks.push(AstBlock::Paragraph {
            inlines: vec![
                InlineNode::Strong {
                    children: vec![InlineNode::Text {
                        v: "Mini-example: ".into(),
                    }],
                },
                InlineNode::Text {
                    v: ex.trim().to_string(),
                },
            ],
        });
        search_parts.push(ex.to_string());
    }

    if !card.exam_checklist.is_empty() {
        let items = card
            .exam_checklist
            .iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                search_parts.push(s.to_string());
                vec![InlineNode::Text {
                    v: s.trim().to_string(),
                }]
            })
            .collect::<Vec<_>>();
        if !items.is_empty() {
            blocks.push(AstBlock::BulletList { items });
        }
    }

    if let Some(code) = card.code_c.as_deref()
        && !code.trim().is_empty()
    {
        blocks.push(AstBlock::CodeBlock {
            lang: "c".into(),
            code: code.trim_end().to_string(),
        });
        search_parts.push(code.to_string());
    }

    (blocks, search_parts.join("\n"))
}

/// Compiles optional `repo/cards/*.yaml` files into `concept_cards` and `search_fts`.
/// Returns `(card_inserts, fts_inserts)`. Empty-tolerant when `repo/cards/` is absent.
pub(crate) fn compile_concept_cards(
    tx: &Transaction<'_>,
    repo: &Path,
    valid_topics: &HashSet<&str>,
) -> Result<(usize, usize)> {
    let paths = collect_card_yaml_paths(repo)?;
    if paths.is_empty() {
        return Ok((0, 0));
    }

    let mut seen_ids = HashSet::new();
    let mut card_inserts = 0usize;
    let mut fts_inserts = 0usize;
    for path in paths {
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("reading card file {}", path.display()))?;
        let file: CardFile = serde_saphyr::from_str(&raw)
            .with_context(|| format!("parsing card YAML {}", path.display()))?;
        if !valid_topics.contains(file.topic_id.as_str()) {
            bail!("{}: unknown topic_id '{}'", path.display(), file.topic_id);
        }
        for card in &file.cards {
            let id = card.id.trim();
            let title = card.title.trim();
            if !matches!(card.category.as_str(), "CONCEPT" | "FORMULA_CLOZE" | "TRAP") {
                bail!(
                    "{}: card '{}' has invalid category '{}'",
                    path.display(),
                    id,
                    card.category
                );
            }
            if id.is_empty() || title.is_empty() {
                bail!("{}: card missing id or title", path.display());
            }
            if !seen_ids.insert(id.to_string()) {
                bail!("{}: duplicate card id '{}'", path.display(), id);
            }
            for row in &card.compare {
                if row.label.trim().is_empty() || row.detail.trim().is_empty() {
                    bail!("{}: card '{}' has empty compare cell", path.display(), id);
                }
            }
            let (ast, search_text) = build_card_ast_and_search(card);
            if ast.is_empty() {
                bail!("{}: card '{}' produced empty AST", path.display(), id);
            }
            tx.execute(
                "INSERT INTO concept_cards (id, topic_id, card_category, title, ast_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    file.topic_id,
                    card.category,
                    title,
                    serde_json::to_string(&ast)?,
                ],
            )?;
            tx.execute(
                "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body)
                 VALUES ('CARD', ?1, ?2, ?3, ?4)",
                params![id, file.topic_id, title, search_text],
            )?;
            card_inserts += 1;
            fts_inserts += 1;
        }
    }
    Ok((card_inserts, fts_inserts))
}
