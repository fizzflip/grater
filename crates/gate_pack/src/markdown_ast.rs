//! Markdown-to-AST compiler for pre-rendered question solutions.

use gate_domain::{AstBlock, InlineNode};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Default)]
struct TableState {
    headers: Vec<Vec<InlineNode>>,
    rows: Vec<Vec<Vec<InlineNode>>>,
    current_row: Vec<Vec<InlineNode>>,
}

fn push_inline(target: &mut Vec<InlineNode>, node: InlineNode) {
    if let InlineNode::Text { v } = node {
        if let Some(InlineNode::Text { v: prev }) = target.last_mut() {
            prev.push_str(&v);
        } else {
            target.push(InlineNode::Text { v });
        }
    } else {
        target.push(node);
    }
}

/// pulldown-cmark -> gate_domain AST compiler for upstream text
/// (zero LaTeX, 12 fenced code blocks; handles nested/loose lists without empty items).
pub(crate) fn compile_blocks(md: &str) -> Vec<AstBlock> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);

    let mut blocks = Vec::new();
    let mut inlines: Vec<Vec<InlineNode>> = Vec::new();
    let mut list_stack: Vec<Vec<Vec<InlineNode>>> = Vec::new();
    let mut link_stack: Vec<String> = Vec::new();
    let mut code: Option<(String, String)> = None;
    let mut heading: Option<u8> = None;
    let mut table: Option<TableState> = None;

    for event in Parser::new_ext(md, opts) {
        match event {
            Event::Start(Tag::Paragraph)
            | Event::Start(Tag::Item)
            | Event::Start(Tag::TableCell) => {
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Paragraph) | Event::End(TagEnd::Item) => {
                if let Some(nodes) = inlines.pop()
                    && !nodes.is_empty()
                {
                    if let Some(list) = list_stack.last_mut() {
                        list.push(nodes);
                    } else {
                        blocks.push(AstBlock::Paragraph { inlines: nodes });
                    }
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let (Some(nodes), Some(t)) = (inlines.pop(), &mut table) {
                    t.current_row.push(nodes);
                }
            }
            Event::Start(Tag::List(_)) => {
                list_stack.push(Vec::new());
            }
            Event::End(TagEnd::List(_)) => {
                if let Some(items) = list_stack.pop()
                    && !items.is_empty()
                {
                    if let Some(outer) = list_stack.last_mut() {
                        outer.extend(items);
                    } else {
                        blocks.push(AstBlock::BulletList { items });
                    }
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                if list_stack.len() == 1
                    && let Some(list) = list_stack.last_mut()
                    && !list.is_empty()
                {
                    blocks.push(AstBlock::BulletList {
                        items: std::mem::take(list),
                    });
                }
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, text)) = code.take() {
                    blocks.push(AstBlock::CodeBlock { lang, code: text });
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Heading(_)) => {
                if let (Some(level), Some(nodes)) = (heading.take(), inlines.pop()) {
                    blocks.push(AstBlock::Heading {
                        level,
                        inlines: nodes,
                    });
                }
            }
            Event::Start(Tag::Table(_)) => {
                table = Some(TableState::default());
            }
            Event::End(TagEnd::Table) => {
                if let Some(t) = table.take() {
                    blocks.push(AstBlock::Table {
                        headers: t.headers,
                        rows: t.rows,
                    });
                }
            }
            Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                if let Some(t) = &mut table {
                    t.current_row.clear();
                }
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(t) = &mut table {
                    t.headers = std::mem::take(&mut t.current_row);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(t) = &mut table
                    && !t.current_row.is_empty()
                {
                    t.rows.push(std::mem::take(&mut t.current_row));
                }
            }
            Event::Start(Tag::Strong) | Event::Start(Tag::Emphasis) => {
                inlines.push(Vec::new());
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link_stack.push(dest_url.to_string());
                inlines.push(Vec::new());
            }
            Event::End(TagEnd::Link) => {
                if let (Some(dest), Some(children)) = (link_stack.pop(), inlines.pop())
                    && let Some(top) = inlines.last_mut()
                {
                    if dest.starts_with("http://") || dest.starts_with("https://") {
                        for node in children {
                            push_inline(top, node);
                        }
                        push_inline(
                            top,
                            InlineNode::Text {
                                v: format!(" ({dest})"),
                            },
                        );
                    } else {
                        // Preserve relational-algebra pseudo-links like [(A>10) OR (B=18)](r).
                        push_inline(top, InlineNode::Text { v: "[".into() });
                        for node in children {
                            push_inline(top, node);
                        }
                        push_inline(
                            top,
                            InlineNode::Text {
                                v: format!("]({dest})"),
                            },
                        );
                    }
                }
            }
            Event::End(TagEnd::Strong) => {
                if let Some(children) = inlines.pop()
                    && let Some(top) = inlines.last_mut()
                {
                    push_inline(top, InlineNode::Strong { children });
                }
            }
            Event::End(TagEnd::Emphasis) => {
                if let Some(children) = inlines.pop()
                    && let Some(top) = inlines.last_mut()
                {
                    push_inline(top, InlineNode::Emphasis { children });
                }
            }
            Event::Text(t) => {
                if let Some((_, ref mut buf)) = code {
                    buf.push_str(&t);
                } else if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::Text { v: t.to_string() });
                }
            }
            Event::Code(c) => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::InlineCode { v: c.to_string() });
                }
            }
            Event::InlineMath(tex) => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(
                        top,
                        InlineNode::InlineMath {
                            tex: tex.to_string(),
                        },
                    );
                }
            }
            Event::DisplayMath(tex) => {
                blocks.push(AstBlock::DisplayMath {
                    tex: tex.to_string(),
                    fallback_asset_id: None,
                });
            }
            Event::SoftBreak => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::Text { v: " ".into() });
                }
            }
            Event::HardBreak => {
                if let Some(top) = inlines.last_mut() {
                    push_inline(top, InlineNode::LineBreak);
                }
            }
            _ => {}
        }
    }
    blocks
}
