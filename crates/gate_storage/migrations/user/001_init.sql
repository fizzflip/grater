-- user_state.db: read-write projection built deterministically from sync_events.
-- All UTC timestamps are milliseconds to avoid mixed-unit bugs.
CREATE TABLE sync_events (
  event_id        TEXT PRIMARY KEY, -- ULID
  device_id       TEXT NOT NULL,
  event_type      TEXT NOT NULL,
  payload_json    TEXT NOT NULL,
  created_at_ms   INTEGER NOT NULL,
  pushed_batch    TEXT
);

CREATE TABLE applied_batches (
  batch_key       TEXT PRIMARY KEY,
  applied_at_ms   INTEGER NOT NULL
);

CREATE TABLE fsrs_states (
  item_id            TEXT PRIMARY KEY,
  item_scope         TEXT NOT NULL CHECK (item_scope IN ('QUESTION','CARD','GEN_TEMPLATE')),
  stability          REAL NOT NULL,
  stability_fast     REAL NOT NULL,
  difficulty         REAL NOT NULL,
  due_at_ms          INTEGER NOT NULL,
  last_review_ms     INTEGER NOT NULL,
  reps               INTEGER NOT NULL DEFAULT 0,
  lapses             INTEGER NOT NULL DEFAULT 0,
  false_mastery_flag INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE attempts (
  attempt_id      TEXT PRIMARY KEY,
  session_id      TEXT,
  item_id         TEXT NOT NULL,
  topic_id        TEXT NOT NULL,
  q_type          TEXT NOT NULL,
  marks           INTEGER NOT NULL,
  score_delta     REAL NOT NULL,
  is_correct      INTEGER NOT NULL,
  is_skipped      INTEGER NOT NULL DEFAULT 0,
  elapsed_ms      INTEGER NOT NULL,
  expected_ms     INTEGER NOT NULL,
  confidence      TEXT NOT NULL CHECK (confidence IN ('SURE','FIFTY','GUESS')),
  error_tag       TEXT CHECK (error_tag IN (
                    'CONCEPT_GAP','FORGOT_FORMULA','SILLY_CALC',
                    'MISREAD','MSQ_PARTIAL','TIME_PRESSURE', NULL)),
  fsrs_rating     INTEGER NOT NULL CHECK (fsrs_rating BETWEEN 1 AND 4),
  attempted_at_ms INTEGER NOT NULL
);

CREATE TABLE mock_sessions (
  session_id      TEXT PRIMARY KEY,
  mode            TEXT NOT NULL CHECK (mode IN ('DAILY_SPRINT','TOPIC_DRILL','FULL_CBT','DETOX')),
  started_at_ms   INTEGER NOT NULL,
  finished_at_ms  INTEGER,
  total_score     REAL,
  neg_bleed       REAL,
  state_json      TEXT
);

CREATE TABLE user_prefs (
  key             TEXT PRIMARY KEY,
  val_json        TEXT NOT NULL
);

CREATE INDEX idx_attempts_topic_time ON attempts(topic_id, attempted_at_ms DESC);
CREATE INDEX idx_attempts_error      ON attempts(error_tag, attempted_at_ms DESC);
CREATE INDEX idx_fsrs_due            ON fsrs_states(due_at_ms);
CREATE INDEX idx_events_unpushed     ON sync_events(pushed_batch) WHERE pushed_batch IS NULL;
CREATE INDEX idx_events_replay       ON sync_events(created_at_ms, event_id);
