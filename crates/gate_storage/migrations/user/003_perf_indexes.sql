-- Performance indexes for rolling-window diagnostics, mistakes, and session lifecycle.
CREATE INDEX idx_attempts_time
  ON attempts(attempted_at_ms DESC, attempt_id DESC);

DROP INDEX IF EXISTS idx_attempts_error;
CREATE INDEX idx_attempts_error_partial
  ON attempts(error_tag, attempted_at_ms DESC, attempt_id DESC)
  WHERE error_tag IS NOT NULL;

CREATE INDEX idx_sessions_unfinished
  ON mock_sessions(started_at_ms ASC)
  WHERE finished_at_ms IS NULL;

CREATE INDEX idx_sessions_finished
  ON mock_sessions(started_at_ms DESC)
  WHERE finished_at_ms IS NOT NULL;
