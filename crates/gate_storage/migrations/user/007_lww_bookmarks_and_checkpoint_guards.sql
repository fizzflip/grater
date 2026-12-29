-- Per-field LWW timestamps for question_bookmarks and integrity guards for diagnostic_checkpoints.
CREATE TABLE question_bookmarks_new (
  item_id                TEXT PRIMARY KEY,
  is_bookmarked          INTEGER NOT NULL DEFAULT 0 CHECK (is_bookmarked IN (0, 1)),
  bookmark_updated_at_ms INTEGER NOT NULL DEFAULT 0,
  note_text              TEXT NOT NULL DEFAULT '',
  note_updated_at_ms     INTEGER NOT NULL DEFAULT 0
);

INSERT INTO question_bookmarks_new (
  item_id, is_bookmarked, bookmark_updated_at_ms, note_text, note_updated_at_ms
)
SELECT
  item_id,
  is_bookmarked,
  CASE WHEN is_bookmarked != 0 THEN updated_at_ms ELSE 0 END,
  note_text,
  CASE WHEN note_text != '' THEN updated_at_ms ELSE 0 END
FROM question_bookmarks;

DROP TABLE question_bookmarks;
ALTER TABLE question_bookmarks_new RENAME TO question_bookmarks;

CREATE INDEX idx_bookmarks_active ON question_bookmarks(
  MAX(bookmark_updated_at_ms, note_updated_at_ms) DESC
) WHERE is_bookmarked = 1 OR note_text != '';

CREATE TABLE diagnostic_checkpoints_new (
  checkpoint_id  TEXT PRIMARY KEY,
  label          TEXT NOT NULL,
  is_baseline    INTEGER NOT NULL DEFAULT 0 CHECK (is_baseline IN (0, 1)),
  created_at_ms  INTEGER NOT NULL,
  attempts_n     INTEGER NOT NULL CHECK (attempts_n >= 0),
  snapshot_json  TEXT NOT NULL
);

-- Keep at most one baseline row (the earliest by created_at_ms, checkpoint_id) if pre-existing data duplicated it.
INSERT INTO diagnostic_checkpoints_new (
  checkpoint_id, label, is_baseline, created_at_ms, attempts_n, snapshot_json
)
SELECT
  checkpoint_id,
  label,
  CASE
    WHEN is_baseline = 1 AND checkpoint_id = (
      SELECT checkpoint_id FROM diagnostic_checkpoints
      WHERE is_baseline = 1
      ORDER BY created_at_ms ASC, checkpoint_id ASC
      LIMIT 1
    ) THEN 1
    ELSE 0
  END,
  created_at_ms,
  attempts_n,
  snapshot_json
FROM diagnostic_checkpoints;

DROP TABLE diagnostic_checkpoints;
ALTER TABLE diagnostic_checkpoints_new RENAME TO diagnostic_checkpoints;

CREATE INDEX idx_checkpoints_time ON diagnostic_checkpoints(created_at_ms DESC, checkpoint_id DESC);
CREATE UNIQUE INDEX idx_checkpoints_single_baseline ON diagnostic_checkpoints(is_baseline)
  WHERE is_baseline = 1;
