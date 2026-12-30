//! Engine lifecycle, lock handles (`rw`, `user_ro`, `ro`, `assets`), prefs, and atomic reset.

use anyhow::{Context, Result, bail};
use fsrs::FSRS;
use gate_domain::{SyncEventPayload, now_ms};
use gate_scheduler::ensure_topic_fsrs_states;
use gate_storage::StorageEngine;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::asset_store::AssetStore;
use crate::date::parse_exam_date_ms;
use crate::dto::{ImportSummaryDto, UserPrefDto};
use crate::export::{
    build_export_json, build_export_to_file, parse_and_validate_backup, read_backup_file,
};
use crate::sessions::finalize_orphaned_sessions;

pub(crate) const EXAM_DATE_PREF_KEY: &str = "exam_date_iso";
pub(crate) const FOCUS_SUBJECTS_PREF_KEY: &str = "focus_subjects";
pub(crate) const ONBOARDING_DONE_PREF_KEY: &str = "onboarding_done";

pub(crate) struct RwEngine {
    pub(crate) storage: StorageEngine,
    pub(crate) fsrs: FSRS,
    pub(crate) exam_ms: Option<i64>,
    pub(crate) baseline_ms: Option<i64>,
    pub(crate) last_checkpoint_ms: Option<i64>,
}

/// All live handles for an initialized engine generation.
///
/// `rw`, `user_ro`, `ro`, and `assets` are decoupled so content reads, WebP `pread`s,
/// and read-only user queries/exports never serialize behind writes.
pub(crate) struct EngineHandles {
    rw: Mutex<RwEngine>,
    user_ro: Mutex<Connection>,
    ro: Mutex<Connection>,
    fsrs: FSRS,
    pub(crate) assets: Arc<AssetStore>,
}

static ENGINE: OnceLock<RwLock<Option<Arc<EngineHandles>>>> = OnceLock::new();

fn engine_slot() -> &'static RwLock<Option<Arc<EngineHandles>>> {
    ENGINE.get_or_init(|| RwLock::new(None))
}

pub(crate) fn current_handles() -> Result<Arc<EngineHandles>> {
    let guard = engine_slot()
        .read()
        .map_err(|_| anyhow::anyhow!("engine rwlock poisoned"))?;
    guard.clone().context("engine not initialized")
}

pub(crate) fn with_rw<T>(f: impl FnOnce(&mut RwEngine) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let mut guard = handles
        .rw
        .lock()
        .map_err(|_| anyhow::anyhow!("engine runtime mutex poisoned"))?;
    f(&mut guard)
}

pub(crate) fn with_user_ro<T>(f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let guard = handles
        .user_ro
        .lock()
        .map_err(|_| anyhow::anyhow!("user reader mutex poisoned"))?;
    f(&guard)
}

pub(crate) fn with_user_ro_mut<T>(f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let mut guard = handles
        .user_ro
        .lock()
        .map_err(|_| anyhow::anyhow!("user reader mutex poisoned"))?;
    f(&mut guard)
}

pub(crate) fn with_user_ro_fsrs_mut<T>(
    f: impl FnOnce(&mut Connection, &FSRS) -> Result<T>,
) -> Result<T> {
    let handles = current_handles()?;
    let mut guard = handles
        .user_ro
        .lock()
        .map_err(|_| anyhow::anyhow!("user reader mutex poisoned"))?;
    f(&mut guard, &handles.fsrs)
}

pub(crate) fn with_ro<T>(f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let handles = current_handles()?;
    let guard = handles
        .ro
        .lock()
        .map_err(|_| anyhow::anyhow!("content reader mutex poisoned"))?;
    f(&guard)
}

pub(crate) fn read_exam_date_pref(conn: &Connection) -> Result<Option<String>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT val_json FROM user_prefs WHERE key = ?1",
            params![EXAM_DATE_PREF_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        Some(json) => Ok(Some(serde_json::from_str(&json)?)),
        None => Ok(None),
    }
}

fn load_checkpoint_cache(conn: &Connection) -> Result<(Option<i64>, Option<i64>)> {
    let baseline_ms: Option<i64> = conn
        .query_row(
            "SELECT MIN(created_at_ms) FROM diagnostic_checkpoints WHERE is_baseline = 1",
            [],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let last_checkpoint_ms: Option<i64> = conn
        .query_row(
            "SELECT MAX(created_at_ms) FROM diagnostic_checkpoints",
            [],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok((baseline_ms, last_checkpoint_ms))
}

pub(crate) fn init_engine_inner(
    user_db_path: String,
    content_db_path: String,
    assets_pack_path: String,
    assets_pack_offset: i64,
    assets_pack_len: i64,
    device_id: String,
    exam_date_iso: String,
) -> Result<String> {
    // Validate caller-supplied exam_date_iso strictly before opening or mutating user_state.db.
    let provided_exam_ms = if exam_date_iso.is_empty() {
        None
    } else {
        Some(parse_exam_date_ms(&exam_date_iso)?)
    };

    let user_path = Path::new(&user_db_path);
    let content_path = Path::new(&content_db_path);
    let mut storage = StorageEngine::open(user_path, content_path, device_id)?;
    let user_ro = StorageEngine::open_user_readonly(user_path, content_path)?;
    let ro_conn = StorageEngine::open_content_readonly(content_path)?;
    let asset_store = Arc::new(AssetStore::open(
        Path::new(&assets_pack_path),
        assets_pack_offset,
        assets_pack_len,
    )?);
    let init_ts = now_ms();
    finalize_orphaned_sessions(&mut storage, init_ts)?;

    let exam_ms = match provided_exam_ms {
        Some(ms) => {
            storage.record_event(
                init_ts,
                &SyncEventPayload::PrefUpdated {
                    key: EXAM_DATE_PREF_KEY.into(),
                    val_json: serde_json::to_string(&exam_date_iso)?,
                },
            )?;
            Some(ms)
        }
        None => match read_exam_date_pref(&storage.conn)? {
            Some(iso) => Some(parse_exam_date_ms(&iso)?),
            None => None,
        },
    };
    let (baseline_ms, last_checkpoint_ms) = load_checkpoint_cache(&storage.conn)?;
    let fsrs = FSRS::default();
    let _ = ensure_topic_fsrs_states(&mut storage.conn, &fsrs)?;

    let handles = Arc::new(EngineHandles {
        rw: Mutex::new(RwEngine {
            storage,
            fsrs: FSRS::default(),
            exam_ms,
            baseline_ms,
            last_checkpoint_ms,
        }),
        user_ro: Mutex::new(user_ro),
        ro: Mutex::new(ro_conn),
        fsrs,
        assets: asset_store,
    });
    let mut guard = engine_slot()
        .write()
        .map_err(|_| anyhow::anyhow!("engine rwlock poisoned"))?;
    *guard = Some(handles);
    Ok("ready".into())
}

pub(crate) fn set_exam_date_inner(exam_date_iso: String) -> Result<String> {
    let ms = parse_exam_date_ms(&exam_date_iso)?;
    with_rw(move |rt| {
        rt.storage.record_event(
            now_ms(),
            &SyncEventPayload::PrefUpdated {
                key: EXAM_DATE_PREF_KEY.into(),
                val_json: serde_json::to_string(&exam_date_iso)?,
            },
        )?;
        rt.exam_ms = Some(ms);
        Ok(exam_date_iso)
    })
}

pub(crate) fn get_exam_date_inner() -> Result<Option<String>> {
    with_user_ro(read_exam_date_pref)
}

pub(crate) fn get_user_prefs_inner() -> Result<Vec<UserPrefDto>> {
    with_user_ro(|conn| {
        let mut stmt =
            conn.prepare_cached("SELECT key, val_json FROM user_prefs ORDER BY key ASC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(UserPrefDto {
                    key: r.get(0)?,
                    val_json: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub(crate) fn set_user_pref_inner(key: String, val_json: String) -> Result<()> {
    if key.is_empty() || key.len() > 128 {
        bail!("invalid pref key");
    }
    let parsed: serde_json::Value =
        serde_json::from_str(&val_json).context("val_json must be valid JSON")?;
    let exam_ms_override = if key == EXAM_DATE_PREF_KEY {
        let iso = parsed
            .as_str()
            .context("exam_date_iso pref must be a JSON string")?;
        Some(parse_exam_date_ms(iso)?)
    } else if key == FOCUS_SUBJECTS_PREF_KEY {
        let _: Vec<String> = serde_json::from_value(parsed)
            .context("focus_subjects pref must be a JSON array of strings")?;
        None
    } else {
        None
    };
    with_rw(move |rt| {
        rt.storage
            .record_event(now_ms(), &SyncEventPayload::PrefUpdated { key, val_json })?;
        if let Some(ms) = exam_ms_override {
            rt.exam_ms = Some(ms);
        }
        Ok(())
    })
}

pub(crate) fn export_user_data_inner() -> Result<String> {
    with_user_ro_mut(build_export_json)
}

pub(crate) fn export_user_data_to_file_inner(dest_path: String) -> Result<()> {
    let trimmed = dest_path.trim();
    if trimmed.is_empty() {
        bail!("export path must not be empty");
    }
    let path = Path::new(trimmed).to_path_buf();
    with_user_ro_mut(move |conn| build_export_to_file(conn, &path))
}

pub(crate) fn import_user_data_inner(
    backup_json: String,
    replace_existing: bool,
) -> Result<ImportSummaryDto> {
    let events = parse_and_validate_backup(&backup_json)?;
    with_rw(move |rt| {
        let tx = rt.storage.conn.transaction()?;
        if replace_existing {
            tx.execute("DELETE FROM sync_events", [])?;
        }
        let mut imported_events = 0usize;
        let mut skipped_duplicates = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(event_id) DO NOTHING",
            )?;
            for ev in &events {
                let changed = stmt.execute(params![
                    ev.event_id,
                    ev.device_id,
                    ev.event_type,
                    ev.payload_json,
                    ev.created_at_ms
                ])?;
                if changed > 0 {
                    imported_events += 1;
                } else {
                    skipped_duplicates += 1;
                }
            }
        }
        let total_events = StorageEngine::replay_in_tx(&tx)?;
        let new_exam_ms = match read_exam_date_pref(&tx)? {
            Some(iso) => Some(parse_exam_date_ms(&iso)?),
            None => None,
        };
        let (baseline_ms, last_checkpoint_ms) = load_checkpoint_cache(&tx)?;
        tx.commit()?;

        rt.exam_ms = new_exam_ms;
        rt.baseline_ms = baseline_ms;
        rt.last_checkpoint_ms = last_checkpoint_ms;
        let _ = ensure_topic_fsrs_states(&mut rt.storage.conn, &rt.fsrs)?;

        Ok(ImportSummaryDto {
            imported_events: u32::try_from(imported_events).context("imported_events overflow")?,
            skipped_duplicates: u32::try_from(skipped_duplicates)
                .context("skipped_duplicates overflow")?,
            total_events: u32::try_from(total_events).context("total_events overflow")?,
            replaced_existing: replace_existing,
        })
    })
}

pub(crate) fn import_user_data_from_file_inner(
    src_path: String,
    replace_existing: bool,
) -> Result<ImportSummaryDto> {
    let _ = current_handles()?;
    let trimmed = src_path.trim();
    if trimmed.is_empty() {
        bail!("import path must not be empty");
    }
    let backup_json = read_backup_file(Path::new(trimmed))?;
    import_user_data_inner(backup_json, replace_existing)
}

pub(crate) fn reset_progress_inner() -> Result<()> {
    with_rw(|rt| {
        let exam_date = read_exam_date_pref(&rt.storage.conn)?;
        let onboarding_done: Option<String> = rt
            .storage
            .conn
            .query_row(
                "SELECT val_json FROM user_prefs WHERE key = ?1",
                params![ONBOARDING_DONE_PREF_KEY],
                |r| r.get(0),
            )
            .optional()?;
        let ts = now_ms();
        let device_id = rt.storage.device_id.clone();
        let mut preserved = Vec::new();
        for (key, val_json_opt) in [
            (
                EXAM_DATE_PREF_KEY,
                exam_date
                    .map(|iso| serde_json::to_string(&iso))
                    .transpose()?,
            ),
            (ONBOARDING_DONE_PREF_KEY, onboarding_done),
        ] {
            if let Some(val_json) = val_json_opt {
                let event_id = rt.storage.next_event_id()?;
                preserved.push((event_id, key, val_json));
            }
        }
        let tx = rt.storage.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM attempts;
             DELETE FROM fsrs_states;
             DELETE FROM topic_fsrs_states;
             DELETE FROM mock_sessions;
             DELETE FROM user_prefs;
             DELETE FROM question_bookmarks;
             DELETE FROM diagnostic_checkpoints;
             DELETE FROM sync_events;",
        )?;
        for (event_id, key, val_json) in preserved {
            let payload = SyncEventPayload::PrefUpdated {
                key: key.into(),
                val_json,
            };
            let payload_json = serde_json::to_string(&payload)?;
            tx.execute(
                "INSERT INTO sync_events (event_id, device_id, event_type, payload_json, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![event_id, device_id, payload.event_type(), payload_json, ts],
            )?;
            StorageEngine::project_event(&tx, ts, &payload)?;
        }
        tx.commit()?;
        rt.baseline_ms = None;
        rt.last_checkpoint_ms = None;
        Ok(())
    })
}
