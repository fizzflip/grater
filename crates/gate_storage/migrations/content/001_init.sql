-- content.db: read-only compiled content pack. Never written by the app.
CREATE TABLE pack_meta (
  pack_id        TEXT PRIMARY KEY,
  schema_ver     INTEGER NOT NULL,
  content_ver    TEXT NOT NULL,
  built_at_ms    INTEGER NOT NULL
);

CREATE TABLE topics (
  id              TEXT PRIMARY KEY,
  domain          TEXT NOT NULL,
  title           TEXT NOT NULL,
  cs_weight       REAL NOT NULL DEFAULT 0.0,
  est_study_mins  INTEGER NOT NULL DEFAULT 45,
  deprecated_2027 INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE topic_prereqs (
  topic_id        TEXT NOT NULL REFERENCES topics(id),
  prereq_id       TEXT NOT NULL REFERENCES topics(id),
  strength        REAL NOT NULL DEFAULT 1.0,
  PRIMARY KEY (topic_id, prereq_id)
);

CREATE TABLE concept_cards (
  id              TEXT PRIMARY KEY,
  topic_id        TEXT NOT NULL REFERENCES topics(id),
  card_category   TEXT NOT NULL CHECK (card_category IN ('CONCEPT','FORMULA_CLOZE','TRAP')),
  title           TEXT NOT NULL,
  ast_json        TEXT NOT NULL,
  code_c          TEXT,
  search_text     TEXT NOT NULL
);

CREATE TABLE questions (
  id              TEXT PRIMARY KEY,
  topic_id        TEXT NOT NULL REFERENCES topics(id),
  q_type          TEXT NOT NULL, -- MCQ/MSQ/NAT (gradeable) plus legacy upstream types
  marks           INTEGER,       -- NULL on legacy questions without marks
  neg_marks       REAL NOT NULL DEFAULT 0.0 CHECK (neg_marks <= 0.0),
  expected_secs   INTEGER NOT NULL,
  difficulty      INTEGER NOT NULL CHECK (difficulty BETWEEN 1 AND 5),
  gradeable       INTEGER NOT NULL DEFAULT 0 CHECK (gradeable IN (0, 1)),
  source_label    TEXT NOT NULL,
  year            INTEGER,
  deprecated_2027 INTEGER NOT NULL DEFAULT 0,
  answer_source   TEXT NOT NULL CHECK (answer_source IN ('OFFICIAL','DERIVED','DISCREPANCY','EXCLUDED')),
  discrepancy_ids TEXT,
  prompt_ast      TEXT NOT NULL,
  options_json    TEXT,
  answer_json     TEXT,
  hints_ast       TEXT,
  solution_ast    TEXT NOT NULL,
  search_text     TEXT NOT NULL,
  CHECK (
    gradeable = 0 OR (
      q_type IN ('MCQ','MSQ','NAT')
      AND marks IN (1, 2)
      AND answer_json IS NOT NULL
      AND answer_source = 'OFFICIAL'
      AND deprecated_2027 = 0
    )
  )
);

CREATE TABLE assets (
  asset_id        TEXT PRIMARY KEY, -- sha256 hex
  mime_type       TEXT NOT NULL,
  encoding        TEXT NOT NULL CHECK (encoding IN ('raw','zstd')),
  data            BLOB NOT NULL
);

CREATE VIRTUAL TABLE search_fts USING fts5(
  entity_type, entity_id, topic_id, title, body,
  tokenize = 'porter unicode61'
);

CREATE INDEX idx_q_topic_active   ON questions(topic_id, deprecated_2027);
CREATE INDEX idx_q_type_active    ON questions(q_type, deprecated_2027);
CREATE INDEX idx_q_answer_source  ON questions(answer_source, deprecated_2027);
CREATE INDEX idx_cards_topic      ON concept_cards(topic_id);
