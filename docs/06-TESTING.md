# 06 — Testing strategy

All logic lives in Rust; every core invariant is testable with `cargo test --workspace` without booting an emulator.

## Required test suites (implemented in T1–T6)

1. **`gate_domain`** — strict answer-spec parsing for MCQ, MSQ alternatives (`A, C, D or C, D` + malformed rejection like `AB`, `A; E`), multi-range/negative/scientific NAT (`13.3 to 13.3 OR 13.5 to 13.5`), MTA skip, serde round-trips for all AST/event/syllabus types, full 1,690-row upstream regression check.
2. **`gate_storage`** — migrations apply from empty DB (`main` + `content.sqlite_master`, WAL, `busy_timeout`, `foreign_keys`, `CHECK`s including `neg_marks <= 0.0` and `gradeable = 1` invariants, `assets` `raw`/`zstd` encoding, `schema_ver` check, atomic rename); atomic rollback on constraint violations; duplicate `attempt_id` idempotency; monotonic ULIDs; deterministic replay across out-of-order same-item attempts, `ErrorTag` before `Attempt`, `PrefUpdated` LWW, sticky `false_mastery`; `tests/t1_simulations.rs` (3 deterministic simulations); and `tests/t2_quality_gate.rs` (Rust↔Python parity on all 1,680 answers + full 3,406-Q / 3,871-WebP `content.db` & 200-attempt sprint simulation).
3. **`tools/test_import_nlplug.py`** — unit tests (`is_mta`, strict MSQ/NAT parser, `compute_deprecated`, `classify_tier`, numeric repeat sort + duplicate guard), committed `content_repo/` contract & frontmatter parity checks, plus corpus-coupled determinism, filtered stale-cleanup, non-destructive fault-injection, synthetic collision fixture, WebP magic/hash, and body parity tests.
4. **`gate_pack`** — `tests/gate_pack_tests.rs` compiles a synthetic fixture `content_repo` (MCQ, MSQ, NAT, deduped multi-crop WebP, `encoding='zstd'` round-trip, loose/nested lists, code block), asserts AST quality (zero empty `bullet_list` items, coalesced text), FTS5 hit, read-only attach, determinism; rejects cyclic DAG, duplicate/unknown/negative/deprecated weights, stale source hashes, bad WebP/SHA-256, unresolved crops, `AnswerSpec` parity drift (gradeable + non-gradeable), positive `neg_marks`, bad encoding, missing `### Solution` with zero leaked `.tmp` files; plus full-corpus `out/content.db` lazy-fetch & 100-attempt sprint simulation.
5. **`tools/test_check_content.py`** — tests `tools/check_content.py` against a valid fixture DB and 9 mutated failure cases (tampered asset, empty bullet item, stale SHA-256, count mismatch, wrong `deprecated_2027`, positive `neg_marks`, crop order mismatch, stray `*.tmp`, broken FTS5).
6. **`gate_scheduler`** — auto-rating matrix + boundaries (`0.699/0.7/1.4/1.401`), retention ratchet (`0.88/0.90/0.94/0.96`), exam clamping, fractional elapsed days, `gradeable`/`deprecated`/response-variant guardrails, lucky-guess mastery exclusion, total budget cap; plus `tests/t4_simulations.rs` (47-day exam-countdown simulation, FSRS-7 fractional curve check, all 4 buckets + NAT/MCQ detox switch on CI-safe fixtures).
7. **`gate_analytics`** — fixture DB with known bleed, quadrants, calibration, ROI (lucky-guess exclusion + zero-minute guard + raw-ROI ordering), rolling-window cutoffs, `is_skipped` exclusion, all 4 detox branches + priority chain/boundaries, serde round-trip; plus `tests/t5_simulations.rs` (T4↔T5 ROI parity, detox rolling-window transitions, 47-day multi-phase countdown + `replay_all_events()` equivalence, 5,000-attempt latency benchmark).
8. **`gate_ffi`** — pure helper unit tests (`parse_exam_date_ms`, `parse_confidence`, `parse_error_tag`, `sanitize_fts5_query`, char-boundary-safe `extract_snippet`); `tests/t6_uninit.rs` (all 10 post-init commands fail before `init_engine`); `tests/ffi_tests.rs` (validation/re-init, dynamic exam date with relative +45d assertion, error paths, `marks IS NULL` → `None`, dangling `attempt_id` rejection, `zstd` round-trip, full 3,406-question & 20-query UTF-8 corpus sweep); `tests/t6_simulations.rs` (full-loop sprint + app-restart persistence, 16-task concurrent access, Rust↔Dart FRB contract parity for all 11 commands); plus `app/test/bridge_smoke_test.dart`.
9. **Flutter** — `flutter test` covers `ast_renderer_test.dart` (all block/inline types, asset load/error/retry, corrupt image, malformed JSON), `ui_shell_test.dart` (390×844 vs 1280×800 responsive nav), `sprint_runner_test.dart` (`didUpdateWidget` queue switch, MCQ/MSQ/NAT validation, Skip, live timer, double-submit + stale-load guards, all 6 error tags, solution toggle), `today_analytics_test.dart` (dynamic exam date states, budget switching, drill launches, post-attempt invalidation, narrow-width overflow checks), `bridge_smoke_test.dart`, and `ffi_live_test.dart` (live Dart↔Rust grading, UTF-8 search, legacy `marks == null`, exam-date persistence).

## Content invariants (`tools/check_content.py`)

- `PRAGMA integrity_check == 'ok'`, zero `foreign_key_check` violations, `freelist_count == 0`, zero stray `*.tmp` files.
- 56 syllabus topics (54 active, weight sum 100.0 + 2 deprecated) and `pack_meta.schema_ver == 1`.
- Per-row parity against `content_repo/manifest.json` (3,406 questions, tiers, `gradeable`, `deprecated_2027`, `neg_marks <= 0.0`, crop order).
- `pack_manifest.json` SHA-256, `db_bytes`, and table counts match `content.db`.
- Every `prompt_ast` / `solution_ast` is non-empty with zero empty `bullet_list` items; every `OFFICIAL` gradeable question has a mode-matched `AnswerSpec`.
- Every `raw` asset passes WebP header + SHA-256 verification (and `zstd` assets pass magic-byte check).
- FTS5 index populated (3,406 rows) with hits across all 11 active domains.

## Full verification

`python3 tools/grater.py verify` (or `make verify`) runs check, docs-check, content compile, and all tests.
