# 07 — Triaged task board

Execution order is fixed. Marks: `[ ]` not started, `[x]` done, `[!]` blocked (log reason in `docs/BLOCKERS.md` and move on).

| ID | Task | Depends | Acceptance criteria | Est |
|---|---|---|---|---|
| [x] | **T0** Initialize repo, docs, tooling, goals | — | `cargo metadata --no-deps`, `make help`, `python3 tools/grater.py check`, `docs-check`, `import_nlplug.py --help` all pass | 0.5d |
| [ ] | **T1** `gate_domain` + `gate_storage` migrations | T0 | Review fixes D/F1–F7 in `02-ARCHITECTURE.md`; migrations apply; event projection + replay test green | 1d |
| [ ] | **T2** `tools/import_nlplug.py` full implementation | T0 | `content_repo/questions/` generated for all 3,406; tiers assigned; `deprecated_2027` from syllabus; alias coverage ≥95% (rest in `BLOCKERS.md`) | 1d |
| [ ] | **T3** `gate_pack` compiler | T1, T2 | `out/content.db` built; FTS5, AST, zstd assets verified by `check_content.py`; manifest emitted | 1d |
| [ ] | **T4** `gate_scheduler` | T1 | FSRS-7 auto-rating, retention ratchet, exam clamping, deterministic 3-bucket planner; unit tests green | 1d |
| [ ] | **T5** `gate_analytics` | T1 | Bleed, calibration, ROI SQL tested on fixture DB; no randomized plan | 0.5d |
| [ ] | **T6** `gate_ffi` + FRB codegen | T4, T5 | Coarse async API; `flutter_rust_bridge_codegen generate` produces Dart bindings | 0.5d |
| [ ] | **T7** Flutter MVRL UI | T6 | Today + Sprint + Analytics + AST renderer; `flutter test` passes; one full sprint completes on Linux | 2d |
| [ ] | **T8** Android build + daily-use handoff | T7 | APK builds; offline launch on Android; start using app daily | 1d |
| [ ] | **T9** Real-use bugfix buffer | T8 | No new features; fix content/scheduler/UI bugs | 1d |

## T0 exit status

Completed and committed. Exit checks (inside `devenv shell`):

- `cargo metadata --no-deps`, `cargo check --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
- `python3 tools/grater.py check` (37+ required files, 54 active syllabus nodes, weight sum 100.0, 59 valid aliases)
- `python3 tools/grater.py docs-check`, `python3 tools/grater.py help`, `python3 tools/import_nlplug.py --help` (loads 3,406 upstream questions)
- `make lint` (rustfmt, clippy, taplo, ruff, yamllint, markdownlint; Dart on demand)
- `lefthook validate`, `bash -n` on all shell scripts

## Rules

- Do not start a task before its dependencies pass acceptance.
- If blocked >30 minutes, mark `[!]`, write to `docs/BLOCKERS.md`, continue to next independent task.
- `make verify` is the final gate.
