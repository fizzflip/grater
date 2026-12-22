# 06 — Testing strategy

All logic lives in Rust; every core invariant is testable with `cargo test --workspace` without booting an emulator.

## Required test suites (implemented in T1–T6)

1. **`gate_domain`** — answer-spec parsing for multi-range NAT (`13.3 to 13.3 OR 13.5 to 13.5`), MSQ alternatives (`A, C, D or C, D`), MTA skip.
2. **`gate_storage`** — migrations apply from empty DB; event append + projection; deterministic replay produces identical `attempts`, `fsrs_states`, `user_prefs`, including sticky `false_mastery`.
3. **`gate_pack`** — compiles a fixture `content_repo` with one MCQ, MSQ, NAT, one image, one card; asserts AST JSON, FTS5 hit, zstd asset round-trip; rejects cyclic DAG and malformed answers.
4. **`gate_scheduler`** — auto-rating matrix (lucky guess → Again; Sure+Wrong → Again+false_mastery; Sure+Fast → Easy), retention ratchet (0.88/0.90/0.94/0.96), exam clamping, fractional elapsed days so same-day reviews are not skipped.
5. **`gate_analytics`** — fixture DB with known bleed, calibration, and ROI values; assert SQL outputs; daily plan is deterministic across rebuilds.
6. **`gate_ffi`** — FRB codegen succeeds; Dart bindings present.
7. **Flutter** — `flutter test` renders AST blocks (paragraph, inline/display math, code, callout, asset image) without exceptions.

## Content invariants (`tools/check_content.py`)

- 54 topics, active weight sum 100.
- Question count matches `gate-pyq/data/questions.json` (3,406).
- Every `OFFICIAL` question has a parseable `AnswerSpec` and a resolvable asset.
- `deprecated_2027` flags match `syllabus.json`.
- FTS5 index populated; search smoke test.

## Full verification

`python3 tools/grater.py verify` (or `make verify`) runs check, docs-check, content compile, and all tests.
