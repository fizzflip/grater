-- Allow deterministic session lifecycle events in sync_events so mock_sessions
-- is projected and replayed from the append-only log just like attempts and prefs.
CREATE TABLE sync_events_new (
  event_id        TEXT PRIMARY KEY, -- ULID
  device_id       TEXT NOT NULL,
  event_type      TEXT NOT NULL CHECK (event_type IN (
                    'ATTEMPT','ERROR_TAG','PREF','SESSION_STARTED','SESSION_FINISHED')),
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
