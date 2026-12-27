//! UTF-8-safe snippet extraction and FTS5 query sanitization.

/// Builds a char-boundary-safe snippet around the first case-insensitive match.
/// Fast-paths pure ASCII inputs with zero intermediate char/lowercase buffers.
#[cfg(test)]
pub(crate) fn extract_snippet(body: &str, needle: &str) -> String {
    let needle_lower = if needle.is_ascii() {
        String::new()
    } else {
        needle.to_lowercase()
    };
    extract_snippet_with_lower(body, needle, &needle_lower)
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
    extract_snippet_unicode(body, needle_lower)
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
