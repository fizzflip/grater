# 02 — Architecture

Single rule: **Flutter renders and captures input; Rust owns all state, math, SQLite, scheduling, and grading.** The entire brain is testable via `cargo test` without an emulator.

## Crates

| Crate | Owns |
|---|---|
| `gate_domain` | Pure types + `now_ms()` UTC millisecond helper: syllabus DAG, AST blocks, `AnswerSpec`, `ConfidenceLevel`, `ErrorCategory`, `SyncEventPayload`, answer tiers. |
| `gate_storage` | Both SQLite DBs, migrations, FTS5, event-log append (strict monotonic ULID) + deterministic projection; `verify_content_schema_version` requires `pack_meta`. |
| `gate_pack` | Desktop CLI + library (`lib.rs` + `main.rs`) compiling `content_repo/` into split read-only `out/content.db` (schema v2) + `out/assets.bin` + `pack_manifest.json` (hybrid full-res 6-level gray lossless `VP8L` + color allowlist, streaming SHA-256). |
| `gate_scheduler` | `fsrs` v7.0.0 topic-level memory + auto-rating (`AttemptRequest`), constant `0.90` target retention, exam clamping, fractional elapsed days, unified MEMS matroid + domain-interleaving daily planner (`petgraph`-free). |
| `gate_analytics` | Indexed SQL (checked integer conversions) for bleed, calibration, quadrants, live FSRS-7 ROI, single-pass dashboard counts, detox prescription. |
| `gate_ffi` | Coarse synchronous `flutter_rust_bridge` v2 API surface (`cdylib`), running on FRB's worker pool with a dedicated read-only `content.db` connection and lock-free positional `read_exact_at` (`pread` on Unix, `seek_read` on Windows) over `assets.bin` / APK. |
| `gate_test_support` | Internal dev-only test helpers (`TempDirGuard`, `XorShift64`, `repo_root`, `compiled_content_db`, `compiled_assets_bin`). |

## Databases

- **`content.db` (schema v2) + `assets.bin`** (read-only split pack, built atomically via temp file + rename): `pack_meta`, `topics`, `topic_prereqs`, `concept_cards`, `questions` (dropped `search_text`), `assets` (`encoding` `'raw'|'zstd'`, `byte_offset`, `byte_len` into `assets.bin`), `search_fts`. `StorageEngine::open` strictly requires a `pack_meta` row matching `CONTENT_SCHEMA_VERSION`.
- **`user_state.db`** (read-write, WAL, `busy_timeout = 5000ms`): `sync_events` (monotonic per-device ULID generator), `applied_batches`, `fsrs_states`, `topic_fsrs_states`, `attempts` (indexed by `session_id` and partial error-tag index), `mock_sessions` (timestamp order CHECK), `user_prefs`. **All UTC timestamps are milliseconds** to avoid unit bugs. `questions` (content DB) carries `answer_source` and `discrepancy_ids`.
- **Causal replay order:** `sync_events` are replayed by `(created_at_ms ASC, event_id ASC)`, not raw ULID — a later-generated ULID on another device can carry an earlier creation time, which would apply `ErrorTag` before its `Attempt`.

## Review fixes baked into T1 (from the design review)

1. `AnswerSpec::Nat { ranges: Vec<(f64, f64)> }` — official keys have multiple accepted ranges.
2. `AnswerSpec::Msq { alternatives: Vec<u8> }` — official keys list "A, C, D or C, D".
3. `fsrs::current_retrievability` takes `f32` elapsed days; use `next_states_with_elapsed_days` / fractional days so same-day reviews are not treated as `elapsed = 0`.
4. `false_mastery_flag` is sticky: `MAX(existing, excluded)` on replay.
5. Drop unused `attempts.scratchpad_zst` column (scratchpad deferred).
6. Deterministic daily plan (no `ORDER BY RANDOM()`), detox bucket appended in queue order.
7. Sync replay tests assert `fsrs_states` convergence, not just `attempts`.

## FFI surface (21 coarse commands)

`init_engine`, `set_exam_date`, `get_exam_date`, `get_daily_plan`, `get_question_detail`, `get_question_answer`, `get_asset_bytes`, `submit_attempt`, `tag_attempt_error`, `get_diagnostics`, `get_topic_question_ids`, `get_topic_titles`, `search_offline`, `get_mistakes`, `get_sprint_history`, `get_user_prefs`, `set_user_pref`, `export_user_data`, `reset_progress`, `start_sprint_session`, `finish_sprint_session` (21 synchronous commands exposed as `Future<...>` in Dart). Serialized AST JSON crosses the bridge; Flutter decodes typed blocks without fighting recursive FFI codegen. `QuestionDetailDto.marks` is `Option<i64>` (`None` for the 450 legacy questions without marks; gradeable rows are always `Some(1 | 2)`). `get_question_answer` is used only by the read-only Search/Mistakes viewer so Sprint never leaks answers pre-submit.

## Lazy loading

`content.db` is queried via a dedicated read-only SQLite connection (`open_content_readonly`), not loaded into RAM. `get_question_detail(id)` fetches one question's AST; `get_asset_bytes(id)` looks up `(byte_offset, byte_len)` and reads one WebP blob on demand via lock-free `read_exact_at` from `assets.bin` (or the `STORED` APK entry directly on Android; raw WebP bytes when `encoding = 'raw'`, zstd-decompressed when `encoding = 'zstd'`). `search_offline` orders FTS5 matches by BM25 `rank` (`ORDER BY rank, entity_id ASC`) and constructs UTF-8-safe snippets in Rust.
