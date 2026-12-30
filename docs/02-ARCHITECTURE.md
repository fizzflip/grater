# 02 — Architecture

Single rule: **Flutter renders and captures input; Rust owns all state, math, SQLite, scheduling, and grading.** The entire brain is testable via `cargo test` without an emulator.

## Crates

| Crate | Owns |
|---|---|
| `gate_domain` | Pure types + `now_ms()` UTC millisecond helper: syllabus DAG, AST blocks, `AnswerSpec`, `ConfidenceLevel`, `ErrorCategory`, `SyncEventPayload`, answer tiers. |
| `gate_storage` | Both SQLite DBs, migrations, FTS5, event-log append (strict monotonic ULID) + deterministic projection; `verify_content_schema_version` requires `pack_meta`. |
| `gate_pack` | Desktop CLI + library (`lib.rs` + `main.rs`) compiling `content_repo/` (including `cards/*.yaml` with typed `Callout`/`Table` AST blocks + LaTeX-stripped FTS text and optional `ocr_fts_tokens.json` FTS-only OCR overlay derived from `gate-pyq` crops) into split read-only `out/content.db` (schema v4) + `out/assets.bin` + `pack_manifest.json` (hybrid full-res 6-level gray lossless `VP8L` + color allowlist, streaming SHA-256). |
| `gate_scheduler` | `fsrs` v7.0.0 topic-level memory + auto-rating (`AttemptRequest`), constant `0.90` target retention, exam clamping, fractional elapsed days, unified MEMS matroid + domain-interleaving daily planner (`petgraph`-free). |
| `gate_analytics` | Indexed SQL (checked integer conversions) for bleed, calibration, quadrants, live FSRS-7 ROI (`build_dashboard_with_recalls`), single-pass dashboard counts (excluding skipped attempts), detox prescription. |
| `gate_ffi` | Coarse synchronous `flutter_rust_bridge` v2 API surface (`cdylib`) split into cohesive sibling modules (`runtime`, `sessions`, `checkpoints`, `syllabus`, `annotations`, `mistakes`, `content_queries`) behind thin `api.rs` delegators; runs on FRB's worker pool with dedicated read-only `content.db` and WAL `user_ro` connections plus lock-free positional `read_exact_at` (`pread` on Unix, `seek_read` on Windows) over `assets.bin` / APK. |
| `gate_test_support` | Internal dev-only test helpers (`TempDirGuard`, `XorShift64`, `repo_root`, `compiled_content_db`, `compiled_assets_bin`). |

## Databases

- **`content.db` (schema v4) + `assets.bin`** (read-only split pack, built atomically via temp file + rename): `pack_meta`, `topics`, `topic_prereqs`, `concept_cards` (`23` original authored cards across the top 10 highest-weight CS topics; redundant `code_c` column dropped in v4), `questions` (`search_title`, `idx_q_topic`, `repeat_of` FK + self-check + partial index across the `36` repeat pairs; dropped `search_text`), `assets` (`encoding` `'raw'|'zstd'`, `byte_offset`, `byte_len` into `assets.bin`), `search_fts` (`UNINDEXED` metadata columns; `QUESTION` + `CARD` rows with TeX stripped). `StorageEngine::open` strictly requires a `pack_meta` row matching `CONTENT_SCHEMA_VERSION`.
- **`user_state.db`** (read-write, WAL, `busy_timeout = 5000ms`): `sync_events` (monotonic per-device ULID generator; migration `006` adds `BOOKMARK_SET`, `QUESTION_NOTE_SET`, `CHECKPOINT_SAVED`; migration `007` adds per-field LWW timestamps on `question_bookmarks`, `attempts_n >= 0`, `idx_checkpoints_time`, and a single-baseline partial unique index), `applied_batches`, `fsrs_states` (conditional LWW upsert preserving monotonic `reps`/`lapses`/`false_mastery_flag`), `topic_fsrs_states`, `attempts` (indexed by `session_id` and partial error-tag index), `mock_sessions` (timestamp order CHECK), `user_prefs`, `question_bookmarks`, `diagnostic_checkpoints`. **All UTC timestamps are milliseconds** to avoid unit bugs. `questions` (content DB) carries `answer_source`, `discrepancy_ids`, and `repeat_of`.
- **Causal replay order:** `sync_events` are replayed by `(created_at_ms ASC, event_id ASC)`, not raw ULID — a later-generated ULID on another device can carry an earlier creation time, which would apply `ErrorTag` before its `Attempt`.

## Review fixes baked into T1 (from the design review)

1. `AnswerSpec::Nat { ranges: Vec<(f64, f64)> }` — official keys have multiple accepted ranges.
2. `AnswerSpec::Msq { alternatives: Vec<u8> }` — official keys list "A, C, D or C, D".
3. `fsrs::current_retrievability` takes `f32` elapsed days; use `next_states_with_elapsed_days` / fractional days so same-day reviews are not treated as `elapsed = 0`.
4. `false_mastery_flag` is sticky: `MAX(existing, excluded)` on replay.
5. Drop unused `attempts.scratchpad_zst` column (scratchpad deferred).
6. Deterministic daily plan (no `ORDER BY RANDOM()`), detox bucket appended in queue order.
7. Sync replay tests assert `fsrs_states` convergence, not just `attempts`.

## FFI surface (35 coarse commands)

`init_engine`, `set_exam_date`, `get_exam_date`, `get_daily_plan`, `get_question_detail`, `get_question_answer`, `get_asset_bytes`, `submit_attempt`, `tag_attempt_error`, `get_diagnostics`, `get_topic_question_ids`, `get_topic_titles`, `search_offline`, `get_mistakes` (with `due_only` and optional `topic_id`), `get_sprint_history`, `get_user_prefs`, `set_user_pref`, `export_user_data` (format v4 incl. `sync_events`), `import_user_data` (atomic Merge/Replace replay), `export_user_data_to_file`, `import_user_data_from_file` (streaming file-path backups avoiding 64 MiB bridge strings), `reset_progress`, `start_sprint_session`, `finish_sprint_session`, `get_similar_questions`, `save_checkpoint`, `get_checkpoints`, `get_syllabus_progress`, `get_topic_questions`, `get_checkpoint_drill_ids`, `set_question_bookmark`, `set_question_note`, `get_question_annotation`, `get_saved_questions` (optional `topic_id`), `get_topic_cards` (35 synchronous commands exposed as `Future<...>` in Dart, plus `init_app`). Serialized AST JSON crosses the bridge; Flutter decodes typed blocks (rendering `concept_cards` LaTeX via `flutter_math_fork`). `QuestionDetailDto.marks` and `year` are `Option<i64>` (`None` for legacy questions without marks). `get_question_answer` is used only by the read-only Search/Mistakes/Syllabus viewer so Sprint never leaks answers pre-submit.

## Lazy loading

`content.db` is queried via a dedicated read-only SQLite connection (`open_content_readonly`), and all pure user-state reads/exports (including `get_diagnostics`, `get_syllabus_progress`, and `get_checkpoint_drill_ids` via `topic_retrievabilities_readonly`) use a separate read-only WAL connection (`open_user_readonly` / `user_ro`), not serialized behind writes. `topic_fsrs_states` is materialized eagerly on `init_engine` and non-skipped `submit_attempt` while `topic_retrievabilities_readonly` folds any unmaterialized deltas in memory. `get_question_detail(id)` fetches one question's AST; `get_asset_bytes(id)` looks up `(byte_offset, byte_len)` and reads one WebP blob on demand via lock-free `read_exact_at` from `assets.bin` (or the `STORED` APK entry directly on Android; raw WebP bytes when `encoding = 'raw'`, zstd-decompressed when `encoding = 'zstd'`). `search_offline` orders FTS5 matches by BM25 `rank` (`ORDER BY rank, entity_id ASC`) and constructs UTF-8-safe snippets in Rust. `get_topic_questions` and `get_similar_questions` use `questions.search_title` and `idx_q_topic` with zero `search_fts` scans.
