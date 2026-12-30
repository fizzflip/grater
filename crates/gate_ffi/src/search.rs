//! UTF-8-safe snippet extraction and FTS5 query sanitization.

use gate_domain::{AstBlock, InlineNode};

/// Extracts readable text from serialized `AstBlock` JSON while skipping
/// `AssetImage` hashes, `alt` labels, and JSON field names.
pub(crate) fn extract_ast_plain_text(ast_json: &str) -> String {
    let Ok(blocks) = serde_json::from_str::<Vec<AstBlock>>(ast_json) else {
        return String::new();
    };
    let mut out = String::new();
    for block in &blocks {
        push_block_text(block, &mut out);
    }
    out
}

fn push_inlines_text(inlines: &[InlineNode], out: &mut String) {
    for node in inlines {
        match node {
            InlineNode::Text { v } | InlineNode::InlineCode { v } => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(v);
            }
            InlineNode::InlineMath { tex } => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(tex);
            }
            InlineNode::Strong { children } | InlineNode::Emphasis { children } => {
                push_inlines_text(children, out);
            }
            InlineNode::LineBreak => out.push(' '),
        }
    }
}

fn push_block_text(block: &AstBlock, out: &mut String) {
    match block {
        AstBlock::Heading { inlines, .. } | AstBlock::Paragraph { inlines } => {
            push_inlines_text(inlines, out);
        }
        AstBlock::DisplayMath { tex, .. } => {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(tex);
        }
        AstBlock::CodeBlock { code, .. } => {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(code);
        }
        AstBlock::BulletList { items } => {
            for item in items {
                push_inlines_text(item, out);
            }
        }
        AstBlock::Callout { blocks, .. } => {
            for inner in blocks {
                push_block_text(inner, out);
            }
        }
        AstBlock::Table { headers, rows } => {
            for h in headers {
                push_inlines_text(h, out);
            }
            for row in rows {
                for cell in row {
                    push_inlines_text(cell, out);
                }
            }
        }
        AstBlock::AssetImage { .. } => {}
    }
}

/// Builds a char-boundary-safe snippet around the first case-insensitive match.
/// Fast-paths pure ASCII inputs with zero intermediate char/lowercase buffers.
#[cfg(test)]
pub(crate) fn extract_snippet(body: &str, needle: &str) -> String {
    extract_snippet_with_lower(body, needle, "")
}

fn extract_snippet_unicode(body: &str, needle_lower: &str) -> String {
    let chars: Vec<(usize, char)> = body.char_indices().collect();
    if !needle_lower.is_empty() {
        let mut lower_buf = String::with_capacity(body.len());
        // Map every byte in lower_buf back to its originating char index in body
        // so 1->N lowercase expansions (e.g. Turkish 'İ') never skew the window.
        let mut orig_char_at_lower_byte: Vec<usize> = Vec::with_capacity(body.len());
        for (ci, &(_, ch)) in chars.iter().enumerate() {
            for lc in ch.to_lowercase() {
                let mut enc = [0u8; 4];
                let s = lc.encode_utf8(&mut enc);
                lower_buf.push_str(s);
                orig_char_at_lower_byte.extend(std::iter::repeat_n(ci, s.len()));
            }
        }
        if let Some(byte_pos) = lower_buf.find(needle_lower) {
            let char_pos = orig_char_at_lower_byte[byte_pos];
            let start_char = char_pos.saturating_sub(40);
            let end_char = (char_pos + 80).min(chars.len());
            let start_byte = chars.get(start_char).map_or(0, |(i, _)| *i);
            let end_byte = chars.get(end_char).map_or(body.len(), |(i, _)| *i);
            return format!(
                "{}{}{}",
                if start_char > 0 { "..." } else { "" },
                body[start_byte..end_byte].trim(),
                if end_char < chars.len() { "..." } else { "" }
            );
        }
    }
    let end_byte = chars.get(100).map_or(body.len(), |(i, _)| *i);
    body[..end_byte].to_string()
}

pub(crate) fn extract_snippet_with_lower(body: &str, needle: &str, needle_lower: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    if body.is_ascii() && needle.is_ascii() {
        if !needle.is_empty() {
            let nb = needle.as_bytes();
            if let Some(pos) = body
                .as_bytes()
                .windows(nb.len())
                .position(|w| w.eq_ignore_ascii_case(nb))
            {
                let start = pos.saturating_sub(40);
                let end = (pos + 80).min(body.len());
                return format!(
                    "{}{}{}",
                    if start > 0 { "..." } else { "" },
                    body[start..end].trim(),
                    if end < body.len() { "..." } else { "" }
                );
            }
        }
        return body[..100.min(body.len())].to_string();
    }
    if needle_lower.is_empty() && !needle.is_empty() {
        let computed = needle.to_lowercase();
        extract_snippet_unicode(body, &computed)
    } else {
        extract_snippet_unicode(body, needle_lower)
    }
}

/// Sanitizes user text into a safe FTS5 prefix MATCH expression.
pub(crate) fn sanitize_fts5_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for tok in raw.split_whitespace() {
        let clean_start = out.len();
        if !out.is_empty() {
            out.push(' ');
        }
        out.push('"');
        let before = out.len();
        for ch in tok.chars() {
            if ch != '"' {
                out.push(ch);
            }
        }
        if out.len() == before {
            out.truncate(clean_start);
            continue;
        }
        out.push_str("\"*");
    }
    out
}

const SIMILARITY_STOPWORDS: &[&str] = &[
    "about",
    "also",
    "and",
    "are",
    "been",
    "being",
    "between",
    "but",
    "can",
    "change",
    "changes",
    "consider",
    "correct",
    "could",
    "does",
    "each",
    "false",
    "find",
    "following",
    "for",
    "from",
    "gate",
    "given",
    "has",
    "have",
    "how",
    "into",
    "mark",
    "marks",
    "not",
    "number",
    "only",
    "option",
    "options",
    "over",
    "question",
    "some",
    "statement",
    "statements",
    "such",
    "than",
    "that",
    "the",
    "then",
    "these",
    "this",
    "those",
    "true",
    "under",
    "using",
    "value",
    "values",
    "was",
    "were",
    "what",
    "when",
    "where",
    "which",
    "why",
    "will",
    "with",
    "would",
];

fn push_similarity_tokens(text: &str, seen: &mut Vec<String>, max_terms: usize) {
    for raw in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if seen.len() >= max_terms {
            return;
        }
        if raw.len() < 3 || raw.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        if SIMILARITY_STOPWORDS.binary_search(&lower.as_str()).is_ok() {
            continue;
        }
        if !seen.contains(&lower) {
            seen.push(lower);
        }
    }
}

/// Extracts up to 6 stopword-filtered terms from `title` (falling back to `body`
/// when `title` is generic like `GATE CS-...` or sparse) as an FTS5 BM25 OR query.
pub(crate) fn extract_similarity_terms(title: &str, body: &str) -> String {
    let mut terms = Vec::with_capacity(6);
    let trimmed = title.trim_start();
    let generic_title = trimmed
        .as_bytes()
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"GATE CS-"));
    if !generic_title {
        push_similarity_tokens(title, &mut terms, 6);
    }
    if terms.len() < 2 {
        push_similarity_tokens(body, &mut terms, 6);
    }
    terms
        .into_iter()
        .map(|t| format!("\"{t}\"*"))
        .collect::<Vec<_>>()
        .join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_fts5_query_handles_keywords_quotes_and_punctuation() {
        assert_eq!(sanitize_fts5_query(""), "");
        assert_eq!(sanitize_fts5_query("   \"\"  "), "");
        assert_eq!(
            sanitize_fts5_query("cache memory"),
            "\"cache\"* \"memory\"*"
        );
        assert_eq!(
            sanitize_fts5_query("OR \"C++\" a:b"),
            "\"OR\"* \"C++\"* \"a:b\"*"
        );
    }

    #[test]
    fn extract_snippet_never_panics_on_multibyte_utf8() {
        assert_eq!(extract_snippet("", "cache"), "");
        assert_eq!(
            extract_snippet("plain ascii text", "ascii"),
            "plain ascii text"
        );

        let prefix = "a".repeat(39) + "→";
        let suffix = "b".repeat(73) + "≥" + &"c".repeat(20);
        let body = format!("{prefix}cache{suffix}");
        let snip = extract_snippet(&body, "cache");
        assert!(snip.contains("cache"));
        assert!(snip.is_char_boundary(snip.len()));

        let turkish = format!("{}cache{}", "İ".repeat(60), "αβγ".repeat(50));
        let snip_tr = extract_snippet(&turkish, "cache");
        assert!(snip_tr.contains("cache"));

        let long_mb = "Σλ→".repeat(60);
        let fallback = extract_snippet(&long_mb, "notpresent");
        assert_eq!(fallback.chars().count(), 100);
    }

    #[test]
    fn extract_similarity_terms_handles_utf8_curly_apostrophe_and_generic_title() {
        // CS-1995-Q8 real production title: '’' (U+2019) spans bytes 6..9.
        let terms = extract_similarity_terms("Belady’s anomaly", "FIFO page replacement frames");
        assert!(terms.contains("\"belady\"*"), "got {terms}");
        assert!(terms.contains("\"anomaly\"*"), "got {terms}");

        let fallback =
            extract_similarity_terms("GATE CS-2026-S1 Q1", "cache associativity tag bits");
        assert!(fallback.contains("\"cache\"*"), "got {fallback}");
        assert!(!fallback.contains("\"gate\"*"), "got {fallback}");
    }
}
