# grater

An offline-first, native **GATE 2027 CS** daily revision app. Personal project, built for the February 2027 exam.

`grater` implements an **MVRL (Minimum Viable Revision Loop)**: a structured question bank → confidence-tagged attempts → FSRS-7 scheduling → rank-moving diagnostics → a concrete daily action plan. Everything runs locally with zero network dependency and no LLM calls.

## Status

**T10 complete** — Rust core (`gate_domain`, `gate_storage`, `gate_pack`, `gate_scheduler`, `gate_analytics`, `gate_ffi`), offline `content.db`, 18 FRB 2.13.0 commands, and the complete Stitch "grater — Material 3 Indigo" UI (4 tabs `Today/Sprint/Search/Progress`, Onboarding, Settings + Focus Subjects, Sprint states + Summary, Mistakes & History, Bootstrap/Startup Error; bundled Manrope + Geist Mono + Phosphor icons; light/dark themes; offline WAV sound effects). arm64-v8a Android release APK with project-local `fvm` + writable Android SDK toolchain built and verified. Next: **T9** (real-use bugfix buffer). See [`docs/07-TASK-BOARD.md`](docs/07-TASK-BOARD.md) for the triaged execution order.

## Layout

| Path | Purpose |
|---|---|
| `gate-pyq/` | Read-only upstream question corpus (nlplug / `SathiyarajS/gate-pyq`). **Never modify.** |
| `crates/` | Rust core: domain, storage, content compiler, scheduler, analytics, FFI. |
| `tools/` | One-time Python content importer and repo CLI. |
| `content_repo/` | Git-tracked Markdown/YAML source of truth for `content.db`. |
| `app/` | Flutter client (Linux/Windows + Android). |
| `docs/` | Decisions, spec, architecture, pipeline, development, testing, task board, roadmap. |

## Quick start

The read-only upstream corpus must be present at `gate-pyq/` (ignored by git; copy or clone `SathiyarajS/gate-pyq` there before running T2+). `gate-pyq/` is already in this working folder.

```sh
devenv shell                      # full prebuilt toolchain (Rust, Flutter, linters, sccache)
python3 tools/grater.py check     # verify skeleton integrity (stdlib Python only)
python3 tools/grater.py lint      # all linters and format checks
```

Full setup and build commands: [`docs/05-DEVELOPMENT.md`](docs/05-DEVELOPMENT.md).

## Documentation

1. [`docs/00-DECISIONS.md`](docs/00-DECISIONS.md) — locked decisions and stop rules
2. [`docs/01-MVRL-SPEC.md`](docs/01-MVRL-SPEC.md) — scope, done criteria, non-goals
3. [`docs/02-ARCHITECTURE.md`](docs/02-ARCHITECTURE.md) — crate boundaries and data flow
4. [`docs/03-CONTENT-PIPELINE.md`](docs/03-CONTENT-PIPELINE.md) — corpus → `content.db` mapping
5. [`docs/04-DATA-SOURCES.md`](docs/04-DATA-SOURCES.md) — provenance and licensing
6. [`docs/05-DEVELOPMENT.md`](docs/05-DEVELOPMENT.md) — toolchain, builds, daily loop
7. [`docs/06-TESTING.md`](docs/06-TESTING.md) — test strategy
8. [`docs/07-TASK-BOARD.md`](docs/07-TASK-BOARD.md) — triaged tasks T0–T9
9. [`docs/08-ROADMAP.md`](docs/08-ROADMAP.md) — deferred post-exam work

## Attribution

See [`ATTRIBUTION.md`](ATTRIBUTION.md) and [`docs/04-DATA-SOURCES.md`](docs/04-DATA-SOURCES.md). Question papers and cropped question images belong to the IITs/IISc that organise GATE; data and solutions are derived from `SathiyarajS/gate-pyq` under CC BY-NC-SA 4.0.
