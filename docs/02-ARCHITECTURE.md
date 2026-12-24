# 02 — Architecture

Single rule: **Flutter renders and captures input; Rust owns all state, math, SQLite, scheduling, and grading.** The entire brain is testable via `cargo test` without an emulator.

## Crates

| Crate | Owns |
|---|---|
| `gate_domain` | Pure types: syllabus DAG, AST blocks, `AnswerSpec`, `ConfidenceLevel`, `ErrorCategory`, `SyncEventPayload`, answer tiers. |
| `gate_storage` | Both SQLite DBs, migrations, FTS5, event-log append + deterministic projection. |
| `gate_pack` | Desktop CLI + library (`lib.rs` + `main.rs`) compiling `content_repo/` into read-only `out/content.db` + `pack_manifest.json`. |
| `gate_scheduler` | `fsrs` v7.0.0 auto-rating, retention ratchet, exam clamping, time-boxed daily planner. |
| `gate_analytics` | Indexed SQL for bleed, calibration, ROI, detox prescription. |
| `gate_ffi` | Coarse async `flutter_rust_bridge` v2 API surface (`cdylib`/`staticlib`). |
| `gate_test_support` | Internal dev-only test helpers (`TempDirGuard`, `XorShift64`, `repo_root`). |

## Databases

- **`content.db`** (read-only, attached as `content`, built atomically via temp file + rename): `pack_meta`, `topics`, `topic_prereqs`, `concept_cards`, `questions`, `assets` (`encoding` `'raw'|'zstd'` + `data`), `search_fts`. `StorageEngine::open` verifies `pack_meta.schema_ver` when present.
- **`user_state.db`** (read-write, WAL, `busy_timeout = 5000ms`): `sync_events` (monotonic per-device ULID generator), `applied_batches`, `fsrs_states`, `attempts` (indexed by `session_id` too), `mock_sessions` (timestamp order CHECK), `user_prefs`. **All UTC timestamps are milliseconds** to avoid unit bugs. `questions` (content DB) carries `answer_source` and `discrepancy_ids`.
- **Causal replay order:** `sync_events` are replayed by `(created_at_ms ASC, event_id ASC)`, not raw ULID — a later-generated ULID on another device can carry an earlier creation time, which would apply `ErrorTag` before its `Attempt`.

## Review fixes baked into T1 (from the design review)

1. `AnswerSpec::Nat { ranges: Vec<(f64, f64)> }` — official keys have multiple accepted ranges.
2. `AnswerSpec::Msq { alternatives: Vec<u8> }` — official keys list "A, C, D or C, D".
3. `fsrs::current_retrievability` takes `f32` elapsed days; use `next_states_with_elapsed_days` / fractional days so same-day reviews are not treated as `elapsed = 0`.
4. `false_mastery_flag` is sticky: `MAX(existing, excluded)` on replay.
5. Drop unused `attempts.scratchpad_zst` column (scratchpad deferred).
6. Deterministic daily plan (no `ORDER BY RANDOM()`), detox bucket appended in queue order.
7. Sync replay tests assert `fsrs_states` convergence, not just `attempts`.

## FFI surface (coarse commands)

`init_engine`, `set_exam_date`, `get_exam_date`, `get_daily_plan`, `get_question_detail`, `get_asset_bytes`, `submit_attempt`, `tag_attempt_error`, `get_diagnostics`, `get_topic_question_ids`, `get_topic_titles`, `search_offline` (12 commands). Serialized AST JSON crosses the bridge; Flutter decodes typed blocks without fighting recursive FFI codegen. `QuestionDetailDto.marks` is `Option<i64>` (`None` for the 450 legacy questions without marks; gradeable rows are always `Some(1 | 2)`).

## Lazy loading

`content.db` is a local SQLite file, not loaded into RAM. `get_question_detail(id)` fetches one question's AST; `get_asset_bytes(id)` fetches one asset blob on demand (raw WebP bytes when `encoding = 'raw'`, zstd-decompressed when `encoding = 'zstd'`). FTS5 queries hit the index.
