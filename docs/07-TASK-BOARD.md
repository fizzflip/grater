# 07 — Triaged task board

Execution order is fixed. Marks: `[ ]` not started, `[x]` done, `[!]` blocked (log reason in `docs/BLOCKERS.md` and move on).

| ID | Task | Depends | Acceptance criteria | Est |
|---|---|---|---|---|
| [x] | **T0** Initialize repo, docs, tooling, goals | — | `cargo metadata --no-deps`, `make help`, `python3 tools/grater.py check`, `docs-check`, `import_nlplug.py --help` all pass | 0.5d |
| [x] | **T1** `gate_domain` + `gate_storage` migrations | T0 | Review fixes F1–F5, F7 in `02-ARCHITECTURE.md`; migrations apply; 8 unit tests + lint green | 1d |
| [x] | **T2** `tools/import_nlplug.py` full implementation | T0 | 3,406 `.md` files + `manifest.json` (2.4 MB, 7 source SHA-256s); 119 `topic_overrides` (plus 13 unused `subject_defaults`), 100% coverage; 165 `deprecated_2027` rescuing 176 EM Qs; tiers 1,505/1,269/467/165 (`490 − 23 = 467` in `DISCREPANCY`; 664 OFFICIAL in 2020–2026); `neg_marks` `-1/3`/`-2/3`; 3,871 unique WebP assets / 4,351 refs; 36 `repeat_of`, 1,040 title fallbacks; Python + Rust parity tests green | 1d |
| [x] | **T3** `gate_pack` compiler | T1, T2 | **`61.3 MB`** split hybrid pack (`content.db` `14.30 MB` + `assets.bin` `47.05 MB`, `hybrid_gray_l15_86_p6_vp8l`, schema v4) built atomically via `gate_pack::lib`; 56 topics, 3,406 questions (1,505 gradeable, 165 deprecated), 3,871 WebP assets, 23 `concept_cards`, 3,429 FTS rows, 0 empty bullet items, full 1,680-row AnswerSpec parity, real `zstd` support; verified by upgraded `check_content.py` (integrity/FK/vacuum/11-domain FTS/row parity) + `gate_pack_tests.rs` + `test_check_content.py` | 1d |
| [x] | **T4** `gate_scheduler` | T1 | FSRS-7 auto-rating, locked constant `0.90` target retention, exam clamping, fractional elapsed days, gradeable/deprecated/variant guardrails, Bucket 2/4 progression past seen items, lucky-guess mastery exclusion, total budget cap; unit tests + `t4_simulations.rs` (47-day countdown) green | 1d |
| [x] | **T5** `gate_analytics` | T1 | Bleed, calibration, quadrants, ROI SQL (lucky-guess excluded, `est_study_mins=0` guarded, raw-ROI tie-break matching T4) + single-pass 4-branch detox prescription; unit boundary tests + `t5_simulations.rs` (47-day multi-phase countdown, replay equivalence, 5k latency) green | 0.5d |
| [x] | **T6** `gate_ffi` + FRB codegen | T4, T5 | **36** `pub fn` FRB entrypoints (`init_app`, `init_engine`, and **34** post-init commands, incl. streaming `export_user_data_to_file`/`import_user_data_from_file`, `set_exam_date`/`get_exam_date`/`get_topic_titles`, mistakes/history, bookmarks/notes/checkpoints/syllabus/cards, user prefs, JSON export/import, progress reset) + local value DTOs (`marks: Option<i64>`); char-safe UTF-8 FTS5 snippets, strict date/tag parsing, dangling `attempt_id` rejection; FRB 2.13.0 bindings committed; `api.rs` unit tests + `ffi_tests.rs` (3,406-Q & UTF-8 sweep) + `t6_uninit.rs` + `t6_simulations.rs` + Flutter bridge smoke test green | 0.5d |
| [x] | **T7** Flutter MVRL UI | T6 | Today (dynamic exam date picker, budget, queue) + Sprint (`didUpdateWidget`, MCQ/MSQ/NAT validation, Skip, live timer, 6 error tags, double-submit/stale guards) + Analytics (body window picker, drill launches) + hardened AST renderer (`errorBuilder`, retry eviction); atomic SHA-256-guarded `content.db` + `pack_manifest.json` bundling; widget + live Dart↔Rust tests + `flutter build linux --debug` green | 2d |
| [x] | **T8** Android build + daily-use handoff | T7 | Project-local `fvm` 3.50.3 + writable `.android-sdk` (D16 migration); arm64-v8a-only release APK (`--target-platform android-arm64`) + background single-pass SHA-256/`fsync` `ContentAssetChannel.kt` + `allowBackup=false`; human-readable syllabus titles in UI; verified by `tools/check_apk.py` + `test_check_apk.py` + `content_extraction_test.dart`; device install/offline sprint deferred to daily use | 1d |
| [ ] | **T9** Real-use bugfix buffer | T8 | No new features; cleanup completed in `93dff7e..bfb6019`; physical Android device acceptance still pending | 1d |
| [x] | **T10** Stitch UI overhaul | T8 | Apply complete Stitch "Grater - GATE Prep App" design (4 tabs `Today/Sprint/Search/Progress`, 3-step onboarding, full Sprint states, Progress + Mistakes & History, Settings + Focus Subjects, Bootstrap/Startup Error; Sprint tab replaced by Syllabus overlay in `6ee5478`); bundled Manrope + Geist Mono + Phosphor icons; light/dark design tokens; FFI for mistakes/history/prefs/export/reset; tests + Linux & APK builds green | 2d |
| [x] | **T11** Public release v0.1.0 | T10 | Public `fizzflip/grater` repo with attribution; Windows scaffold + cross-platform Rust `read_exact_at`; reproducible pack via `content --skip-import`; AppImage + portable Windows EXE + Android APK release workflow; `v0.1.0` tag published | 1d |

## T0 exit status

Completed and committed. Exit checks (inside `devenv shell`):

- `cargo metadata --no-deps`, `cargo check --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
- `python3 tools/grater.py check` (37+ required files, 54 active syllabus nodes, weight sum 100.0, 59 valid aliases)
- `python3 tools/grater.py docs-check`, `python3 tools/grater.py help`, `python3 tools/import_nlplug.py --help` (loads 3,406 upstream questions)
- `make lint` (rustfmt, clippy, taplo, ruff, yamllint, markdownlint; Dart on demand)
- `lefthook validate`, `bash -n` on all shell scripts

## Deferred T8/T9 follow-ups (from T7 runtime audit)

Items tracked from the T7 live-app runtime audit and pre-UI-overhaul tech-debt pass:

1. ~~**Dark-mode framing around white-background WebP crops (T9):**~~ **Done** — rounded white container + subtle border in `AstView` (no color inversion).
2. ~~**Re-submit behavior on Previous (T9):**~~ **Done** — in-session read-only prior verdict restoration in `SprintRunnerScreen` with explicit `Retry` button.
3. **Android device acceptance (daily use):** install the release APK on a physical device, run one offline sprint, and confirm cold-start extraction latency; if needed, profile `ContentAssetChannel.kt` streaming copy on low-RAM hardware.

## Rules

- Do not start a task before its dependencies pass acceptance.
- If blocked >30 minutes, mark `[!]`, write to `docs/BLOCKERS.md`, continue to next independent task.
- `make verify` is the final gate.
