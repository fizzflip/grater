-- Pure derived projection of topic-level FSRS-7 memory state built
-- deterministically from ordered non-skipped rows in `attempts`.
-- Cleared on replay/reset and invalidated per-topic on out-of-order inserts.
CREATE TABLE topic_fsrs_states (
  topic_id        TEXT PRIMARY KEY,
  stability       REAL NOT NULL,
  stability_fast  REAL NOT NULL,
  difficulty      REAL NOT NULL,
  last_review_ms  INTEGER NOT NULL,
  last_attempt_id TEXT NOT NULL,
  reps            INTEGER NOT NULL DEFAULT 0,
  lapses          INTEGER NOT NULL DEFAULT 0,
  real_correct_n  INTEGER NOT NULL DEFAULT 0
);
