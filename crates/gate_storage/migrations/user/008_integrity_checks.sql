-- Enforce positive FSRS stability and non-negative attempt durations at the DB layer
-- so corrupt imports or external edits cannot inject NaN/Inf into scheduling math.
CREATE TABLE fsrs_states_new (
  item_id            TEXT PRIMARY KEY,
  item_scope         TEXT NOT NULL CHECK (item_scope IN ('QUESTION','CARD','GEN_TEMPLATE')),
  stability          REAL NOT NULL CHECK (stability > 0),
  stability_fast     REAL NOT NULL CHECK (stability_fast > 0),
  difficulty         REAL NOT NULL,
  due_at_ms          INTEGER NOT NULL,
  last_review_ms     INTEGER NOT NULL,
  reps               INTEGER NOT NULL DEFAULT 0 CHECK (reps >= 0),
  lapses             INTEGER NOT NULL DEFAULT 0 CHECK (lapses >= 0),
  false_mastery_flag INTEGER NOT NULL DEFAULT 0 CHECK (false_mastery_flag IN (0, 1))
);

INSERT INTO fsrs_states_new (
  item_id, item_scope, stability, stability_fast, difficulty,
  due_at_ms, last_review_ms, reps, lapses, false_mastery_flag
)
SELECT
  item_id, item_scope, stability, stability_fast, difficulty,
  due_at_ms, last_review_ms, reps, lapses, false_mastery_flag
FROM fsrs_states;

DROP TABLE fsrs_states;
ALTER TABLE fsrs_states_new RENAME TO fsrs_states;
CREATE INDEX idx_fsrs_due ON fsrs_states(due_at_ms);

CREATE TABLE attempts_new (
  attempt_id      TEXT PRIMARY KEY,
  session_id      TEXT,
  item_id         TEXT NOT NULL,
  topic_id        TEXT NOT NULL,
  q_type          TEXT NOT NULL CHECK (q_type IN ('MCQ','MSQ','NAT')),
  marks           INTEGER NOT NULL CHECK (marks IN (1, 2)),
  score_delta     REAL NOT NULL,
  is_correct      INTEGER NOT NULL CHECK (is_correct IN (0, 1)),
  is_skipped      INTEGER NOT NULL DEFAULT 0 CHECK (is_skipped IN (0, 1)),
  elapsed_ms      INTEGER NOT NULL CHECK (elapsed_ms >= 0),
  expected_ms     INTEGER NOT NULL CHECK (expected_ms >= 0),
  confidence      TEXT NOT NULL CHECK (confidence IN ('SURE','FIFTY','GUESS')),
  error_tag       TEXT CHECK (error_tag IS NULL OR error_tag IN (
                    'CONCEPT_GAP','FORGOT_FORMULA','SILLY_CALC',
                    'MISREAD','MSQ_PARTIAL','TIME_PRESSURE')),
  fsrs_rating     INTEGER NOT NULL CHECK (fsrs_rating BETWEEN 1 AND 4),
  attempted_at_ms INTEGER NOT NULL
);

INSERT INTO attempts_new (
  attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
  is_correct, is_skipped, elapsed_ms, expected_ms, confidence, error_tag,
  fsrs_rating, attempted_at_ms
)
SELECT
  attempt_id, session_id, item_id, topic_id, q_type, marks, score_delta,
  is_correct, is_skipped, elapsed_ms, expected_ms, confidence, error_tag,
  fsrs_rating, attempted_at_ms
FROM attempts;

DROP TABLE attempts;
ALTER TABLE attempts_new RENAME TO attempts;

CREATE INDEX idx_attempts_topic_time ON attempts(topic_id, attempted_at_ms DESC);
CREATE INDEX idx_attempts_session    ON attempts(session_id) WHERE session_id IS NOT NULL;
CREATE INDEX idx_attempts_time       ON attempts(attempted_at_ms DESC, attempt_id DESC);
CREATE INDEX idx_attempts_error_partial
  ON attempts(error_tag, attempted_at_ms DESC, attempt_id DESC)
  WHERE error_tag IS NOT NULL;
CREATE INDEX idx_attempts_item_time
  ON attempts(item_id, attempted_at_ms DESC, attempt_id DESC)
  WHERE is_skipped = 0;
