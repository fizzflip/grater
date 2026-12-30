# 00 — Locked decisions and stop rules

Decisions frozen before execution. **Do not re-litigate during T1–T9.** Changing any of these requires editing this file first and noting the reason.

## Decisions

| # | Decision | Rationale |
|---|---|---|
| D1 | Project name `grater`; repo root is `/home/mrbot/.temp/grater` itself. Nothing leaves this folder. | User instruction. |
| D2 | `gate-pyq/` is a **read-only upstream fixture** — never modify, never commit to it. | Its `AGENTS.md` rules govern that repo only; we only read `data/` and `site-assets/q/`. |
| D3 | Rust crates retain `gate_*` names from `docs/reference/design-blueprint.md` for continuity with the blueprint; the overall project/app is `grater`. | Avoids divergence from the design doc. |
| D4 | CS-only; Linux/Windows + Android; Flutter (Dart) + Rust FFI. | Locked in the design chat. |
| D5 | MVRL = Today + Syllabus + Search + Progress (4 tabs, active sprint as full-screen overlay; Stitch design), plus Onboarding, Settings, Mistakes & Sprint History, Sprint Summary, local export/reset, plus approved pre-exam in-app improvements: FTS5 BM25 `"Similar questions"` micro-drill, Baseline + 7-day diagnostic checkpoints + Today phase anchor, live-data `TopicQuickRevisionSheet`, 11-domain `SyllabusScreen` + `TopicPyqSheetScreen`, FSRS-backed `"Due now"` filter + weekly checkpoint drill, local-first bookmarks & short revision notes (`<= 500` chars), authored original top-10 `concept_cards` (`callout`/`table` AST blocks + `flutter_math_fork` LaTeX rendering + Search `Cards` filter), `content.db` v4 (`search_title`, `idx_q_topic`, `UNINDEXED` FTS metadata, `repeat_of` FK/check/index, card SHA-256 hashing), and `user_state.db` v7 (per-field LWW bookmarks & checkpoint guards). Printables/deliverables (A4 HTML/Markdown revision sheet) stay parked in `docs/08-ROADMAP.md`. | User approved applying Stitch design, in-app exam-prep improvements, `flutter_math_fork`, schema v4, and migration `007`; printables/deliverables, CBT, parameterized generators, and vector scratchpad stay parked. |
| D6 | Content source = local `gate-pyq` (nlplug). No LLM, no API keys, no PDF parsing, no gater JSON. Local-only `clean/` is strictly gitignored and used solely for read-only parity audits against official `gate-pyq` crops via `datalab-to/indra` (never committed or bundled; original `content_repo/cards/` authored independently). | nlplug has official keys, solutions, 2027 syllabus flags, and question crops; `clean/` authorship/license is not public-domain for prose/SVGs/mocks. |
| D7 | Answer tiers: `OFFICIAL` / `DERIVED` / `DISCREPANCY` / `EXCLUDED`. Default grading = `OFFICIAL`. | 1,580 `official_key_matched`; key provenance stays explicit. |
| D8 | MVRL graded pool = `official_answer != null` AND `verification_status == official_key_matched` AND not `MTA` AND not `DISCREPANCY` AND not `syllabus.json`-excluded, default years 2020–2026 (`664` clean questions out of `680` `official_key_matched`; `1,505` clean out of `1,580` overall). | Current exam pattern + verified, in-syllabus, non-disputed keys. |
| D9 | Cropped WebP question image is the **primary prompt**; paraphrased `question_text` is searchable FTS text only. | Upstream `gate-pyq` has zero LaTeX, but `question_text` is often paraphrased (only 279 source-transcription verified) and many prompts depend on diagrams/options embedded in the crop. |
| D10 | Keep all 3,406 questions in `content.db`; lazy-load AST + images per question; no size limit. | User decision. |
| D11 | R2 sync deferred, but `sync_events` + `applied_batches` stay in `user_state.db` schema. | Avoids a migration later. |
| D12 | Exam date is **user-set at runtime** via Today's date picker, persisted in `user_prefs.exam_date_iso` through `SyncEventPayload::PrefUpdated`; no hardcoded default (`exam_ms = i64::MAX` until set). Target retention is locked at a **constant `0.90`** whether unset or set; the exam date clamps scheduled intervals instead of ratcheting retention. | User does not yet know their GATE 2027 slot (Feb 6/7/13/14/20/21). |
| D13 | Licence: personal non-commercial use with attribution to `SathiyarajS/gate-pyq`; distributed data adaptations must be CC BY-NC-SA 4.0. | Upstream `LICENSE-CONTENT.md`. |
| D14 | First build target Linux desktop; Android second. | Fastest iteration loop. |
| D15 | Timebox ~2h/day, 9 working days. | Anti-cannibalisation of revision time. |
| D16 | Core toolchain via nixpkgs / `comma`; **never build Rust inside nix-store**. All build artifacts stay in project `target/`, `.sccache/`, and local cache dirs. Project-local version managers (`fvm`, `rust-overlay`, `sdkmanager` into `.android-sdk/`) are permitted for Android builds with a writable SDK; D1 still holds (all caches inside this folder). | User instruction; nix-store cannot reliably cache Rust builds, and nix-store's read-only Android SDK breaks Gradle component installation while nixpkgs' Flutter wrapper downloads Android SDK artifacts on shell evaluation. |

## Open inputs (non-blocking defaults)

| Item | Default | Action if wrong |
|---|---|---|
| Exam date | Set via Today screen date picker | Stored in `user_prefs.exam_date_iso`; `set_exam_date` updates the exam-clamped FSRS-7 schedule immediately |
| First device | Linux desktop | Run `make apk` earlier instead |
| Daily budget | ~2h | Cut diagnostics to bleed + calibration only |

## Stop rules (anti-spiral)

1. **No new feature without editing this file.** Deferred ideas go in `08-ROADMAP.md`.
2. **No re-research.** Source investigation is closed; `docs/04-DATA-SOURCES.md` has the conclusions.
3. **Timebox overrun → log to `docs/BLOCKERS.md` and move to the next task.** Never redesign mid-task.
4. **Do not modify `gate-pyq/`.** Read-only fixture.
5. **Every task ends at its acceptance criteria** in `07-TASK-BOARD.md`. No gold-plating.
