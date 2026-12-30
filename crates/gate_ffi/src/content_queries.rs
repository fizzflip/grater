//! Read-only content queries (`question_detail`, `answer`, `assets.bin` pread, FTS5 search & similarity).

use anyhow::{Context, Result, bail};
use rusqlite::params;

use crate::dto::{QuestionDetailDto, SearchHitDto};
use crate::runtime::{current_handles, with_ro};
use crate::search::{
    extract_ast_plain_text, extract_similarity_terms, extract_snippet_with_lower,
    sanitize_fts5_query,
};

pub(crate) fn get_question_detail_inner(question_id: String) -> Result<QuestionDetailDto> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT id, topic_id, q_type, marks, neg_marks, expected_secs,
                    source_label, year, answer_source, gradeable, deprecated_2027,
                    repeat_of, prompt_ast, options_json, solution_ast
             FROM questions WHERE id = ?1",
        )?;
        stmt.query_row(params![question_id], |r| {
            Ok(QuestionDetailDto {
                id: r.get(0)?,
                topic_id: r.get(1)?,
                q_type: r.get(2)?,
                marks: r.get(3)?,
                neg_marks: r.get(4)?,
                expected_secs: r.get(5)?,
                source_label: r.get(6)?,
                year: r.get(7)?,
                answer_source: r.get(8)?,
                gradeable: r.get::<_, i64>(9)? != 0,
                deprecated_2027: r.get::<_, i64>(10)? != 0,
                repeat_of: r.get(11)?,
                prompt_ast: r.get(12)?,
                options_json: r.get(13)?,
                solution_ast: r.get(14)?,
            })
        })
        .with_context(|| format!("question not found: {question_id}"))
    })
}

pub(crate) fn get_question_answer_inner(question_id: String) -> Result<Option<String>> {
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached("SELECT answer_json FROM questions WHERE id = ?1")?;
        let answer_json: Option<String> = stmt
            .query_row(params![question_id], |r| r.get(0))
            .with_context(|| format!("question not found: {question_id}"))?;
        let Some(raw) = answer_json else {
            return Ok(None);
        };
        let spec: gate_domain::AnswerSpec = serde_json::from_str(&raw)
            .with_context(|| format!("parsing answer_json for {question_id}"))?;
        Ok(Some(spec.format_display()))
    })
}

pub(crate) fn get_asset_bytes_inner(asset_id: String) -> Result<Vec<u8>> {
    let handles = current_handles()?;
    let (encoding, byte_offset, byte_len): (String, i64, i64) = with_ro(|conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT encoding, byte_offset, byte_len FROM assets WHERE asset_id = ?1",
        )?;
        stmt.query_row(params![asset_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .with_context(|| format!("asset not found: {asset_id}"))
    })?;
    let data = handles.assets.read_exact(byte_offset, byte_len)?;
    match encoding.as_str() {
        "raw" => Ok(data),
        #[cfg(feature = "zstd-assets")]
        "zstd" => zstd::decode_all(data.as_slice()).context("decompressing zstd asset"),
        other => bail!("unsupported asset encoding: {other}"),
    }
}

pub(crate) fn search_offline_inner(query: String, limit: u32) -> Result<Vec<SearchHitDto>> {
    let expr = sanitize_fts5_query(&query);
    if expr.is_empty() {
        return Ok(Vec::new());
    }
    let needle = query.split_whitespace().next().unwrap_or("");
    with_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT entity_type, entity_id, topic_id, title, body
             FROM search_fts
             WHERE search_fts MATCH ?1
             ORDER BY rank, entity_id ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![expr, i64::from(limit)], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .map(|(entity_type, entity_id, topic_id, title, body)| {
                let snippet = extract_snippet_with_lower(&body, needle, "");
                SearchHitDto {
                    entity_type,
                    entity_id,
                    topic_id,
                    title,
                    snippet,
                }
            })
            .collect())
    })
}

/// Finds up to `limit` gradeable non-deprecated sibling questions in the same topic via
/// PK lookup on `questions` (zero full `search_fts` scan) followed by FTS5 BM25 MATCH.
pub(crate) fn get_similar_questions_inner(
    question_id: String,
    limit: u32,
) -> Result<Vec<SearchHitDto>> {
    let cap = i64::from(limit.clamp(1, 20));
    with_ro(move |conn| {
        let (topic_id, title, prompt_ast, solution_ast): (String, String, String, String) = conn
            .query_row(
                "SELECT topic_id, search_title, prompt_ast, solution_ast
                 FROM questions WHERE id = ?1 LIMIT 1",
                params![question_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .with_context(|| format!("question not found: {question_id}"))?;
        let body = format!(
            "{} {}",
            extract_ast_plain_text(&prompt_ast),
            extract_ast_plain_text(&solution_ast)
        );
        let expr = extract_similarity_terms(&title, &body);
        if expr.is_empty() {
            return Ok(Vec::new());
        }
        let first_needle = expr
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(|c| c == '"' || c == '*')
            .to_lowercase();
        let mut stmt = conn.prepare_cached(
            "SELECT f.entity_type, f.entity_id, f.topic_id, f.title, f.body
             FROM search_fts f
             JOIN questions q ON q.id = f.entity_id
             WHERE search_fts MATCH ?1
               AND f.entity_type = 'QUESTION'
               AND f.topic_id = ?2
               AND f.entity_id != ?3
               AND q.gradeable = 1
               AND q.deprecated_2027 = 0
             ORDER BY bm25(search_fts), f.entity_id ASC
             LIMIT ?4",
        )?;
        let rows = stmt
            .query_map(params![expr, topic_id, question_id, cap], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .map(|(entity_type, entity_id, topic_id, title, body)| {
                let snippet = extract_snippet_with_lower(&body, &first_needle, &first_needle);
                SearchHitDto {
                    entity_type,
                    entity_id,
                    topic_id,
                    title,
                    snippet,
                }
            })
            .collect())
    })
}
