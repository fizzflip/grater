//! Local-first question bookmarks and short revision notes (<= 500 UTF-8 chars).

use anyhow::{Result, bail};
use gate_domain::{MAX_QUESTION_NOTE_CHARS, SyncEventPayload, now_ms};
use rusqlite::{Connection, OptionalExtension, params};

use crate::dto::{QuestionAnnotationDto, SavedQuestionRowDto};
use crate::runtime::{with_rw, with_user_ro};

fn ensure_question_exists(conn: &Connection, item_id: &str) -> Result<()> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM content.questions WHERE id = ?1 LIMIT 1",
            params![item_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        bail!("question not found: {item_id}");
    }
    Ok(())
}

pub(crate) fn set_question_bookmark_inner(item_id: String, bookmarked: bool) -> Result<()> {
    with_rw(move |rt| {
        ensure_question_exists(&rt.storage.conn, &item_id)?;
        rt.storage.record_event(
            now_ms(),
            &SyncEventPayload::BookmarkSet {
                item_id,
                bookmarked,
            },
        )?;
        Ok(())
    })
}

pub(crate) fn set_question_note_inner(item_id: String, note_text: String) -> Result<()> {
    let cleaned = note_text.trim().to_string();
    if cleaned.chars().count() > MAX_QUESTION_NOTE_CHARS {
        bail!("note exceeds {MAX_QUESTION_NOTE_CHARS} characters");
    }
    with_rw(move |rt| {
        ensure_question_exists(&rt.storage.conn, &item_id)?;
        rt.storage.record_event(
            now_ms(),
            &SyncEventPayload::QuestionNoteSet {
                item_id,
                note_text: cleaned,
            },
        )?;
        Ok(())
    })
}

pub(crate) fn get_question_annotation_inner(item_id: String) -> Result<QuestionAnnotationDto> {
    with_user_ro(move |conn| {
        let row = conn
            .query_row(
                "SELECT is_bookmarked, note_text, MAX(bookmark_updated_at_ms, note_updated_at_ms)
                 FROM question_bookmarks WHERE item_id = ?1",
                params![item_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)? != 0,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(match row {
            Some((is_bookmarked, note_text, updated_at_ms)) => QuestionAnnotationDto {
                item_id,
                is_bookmarked,
                note_text,
                updated_at_ms,
            },
            None => QuestionAnnotationDto {
                item_id,
                is_bookmarked: false,
                note_text: String::new(),
                updated_at_ms: 0,
            },
        })
    })
}

pub(crate) fn get_saved_questions_inner(
    topic_id: Option<String>,
    limit: u32,
) -> Result<Vec<SavedQuestionRowDto>> {
    let cap = i64::from(limit.clamp(1, 500));
    with_user_ro(move |conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT b.item_id, COALESCE(q.topic_id, ''), COALESCE(t.title, q.topic_id, ''),
                    COALESCE(q.source_label, b.item_id), COALESCE(q.q_type, ''),
                    b.is_bookmarked, b.note_text,
                    MAX(b.bookmark_updated_at_ms, b.note_updated_at_ms) AS updated_at_ms
             FROM question_bookmarks b
             LEFT JOIN content.questions q ON q.id = b.item_id
             LEFT JOIN content.topics t ON t.id = q.topic_id
             WHERE (b.is_bookmarked = 1 OR b.note_text != '')
               AND (?1 IS NULL OR q.topic_id = ?1)
             ORDER BY updated_at_ms DESC, b.item_id ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![topic_id.as_deref(), cap], |r| {
                Ok(SavedQuestionRowDto {
                    item_id: r.get(0)?,
                    topic_id: r.get(1)?,
                    topic_title: r.get(2)?,
                    source_label: r.get(3)?,
                    q_type: r.get(4)?,
                    is_bookmarked: r.get::<_, i64>(5)? != 0,
                    note_text: r.get(6)?,
                    updated_at_ms: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}
