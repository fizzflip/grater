-- Partial index for per-item recent non-skipped attempts (used by Bucket 1
-- false-mastery recovery graduation).
CREATE INDEX idx_attempts_item_time
  ON attempts(item_id, attempted_at_ms DESC, attempt_id DESC)
  WHERE is_skipped = 0;
