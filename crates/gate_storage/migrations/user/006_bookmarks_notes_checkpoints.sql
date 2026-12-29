-- Local-first question bookmarks, 1-line revision notes, and diagnostic checkpoints.
-- Also extends sync_events.event_type CHECK constraint to cover the 3 new event variants.
CREATE TABLE sync_events_new (
  event_id        TEXT PRIMARY KEY, -- ULID
  device_id       TEXT NOT NULL,
  event_type      TEXT NOT NULL CHECK (event_type IN (
                    'ATTEMPT','ERROR_TAG','PREF','SESSION_STARTED','SESSION_FINISHED',
                    'BOOKMARK_SET','QUESTION_NOTE_SET','CHECKPOINT_SAVED')),
  payload_json    TEXT NOT NULL,
  created_at_ms   INTEGER NOT NULL,
  pushed_batch    TEXT
);

INSERT INTO sync_events_new (event_id, device_id, event_type, payload_json, created_at_ms, pushed_batch)
SELECT event_id, device_id, event_type, payload_json, created_at_ms, pushed_batch
FROM sync_events;

DROP TABLE sync_events;
ALTER TABLE sync_events_new RENAME TO sync_events;

CREATE INDEX idx_events_unpushed ON sync_events(pushed_batch) WHERE pushed_batch IS NULL;
CREATE INDEX idx_events_replay   ON sync_events(created_at_ms, event_id);

CREATE TABLE question_bookmarks (
  item_id        TEXT PRIMARY KEY,
  is_bookmarked  INTEGER NOT NULL DEFAULT 0 CHECK (is_bookmarked IN (0, 1)),
  note_text      TEXT NOT NULL DEFAULT '',
  updated_at_ms  INTEGER NOT NULL
);

CREATE INDEX idx_bookmarks_active ON question_bookmarks(updated_at_ms DESC)
  WHERE is_bookmarked = 1 OR note_text != '';

CREATE TABLE diagnostic_checkpoints (
  checkpoint_id  TEXT PRIMARY KEY,
  label          TEXT NOT NULL,
  is_baseline    INTEGER NOT NULL DEFAULT 0 CHECK (is_baseline IN (0, 1)),
  created_at_ms  INTEGER NOT NULL,
  attempts_n     INTEGER NOT NULL,
  snapshot_json  TEXT NOT NULL
);

CREATE INDEX idx_checkpoints_time ON diagnostic_checkpoints(created_at_ms DESC);
