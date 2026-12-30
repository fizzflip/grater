# grater

A local GATE 2027 CS revision app. It builds a daily plan from your exam date and time budget, puts past-year questions in a timed sprint, grades them against official keys, and schedules the next review with FSRS-7. Diagnostics show where you're bleeding marks from negative marking or guessing, and where an hour of study buys the most marks.

No account, no network at runtime, no LLM. Everything lives in SQLite on your device. Set your own exam date in the app; the exam-clamped FSRS-7 schedule (constant `0.90` target retention) follows it.

## Downloads

Built by CI on `v*` tags: [v0.2.0](https://github.com/fizzflip/grater/releases/tag/v0.2.0).

| Platform | File | How to run |
|---|---|---|
| Linux x86_64 | `grater-0.2.0-x86_64.AppImage` | `chmod +x` and run |
| Windows x64 | `grater-0.2.0-windows-x64.zip` | Extract, run `grater.exe` |
| Android arm64-v8a | `grater-0.2.0-arm64-v8a.apk` | Install on device |

The compiled 61 MB pack (`content.db` + `assets.bin`, 3,406 questions and 3,871 unique cropped WebP images) is committed under `app/assets/`, so a clone builds without the upstream corpus.

## Build from source

Toolchain: `devenv shell` for Rust, Python and linters; `./tools/with-flutter.sh` for Flutter 3.50.3, the writable Android SDK/NDK and `cargo-ndk`. Rust artifacts stay in `target/` and `.sccache/`; nothing is built in nix-store.

```sh
devenv shell
./tools/with-flutter.sh bootstrap
python3 tools/grater.py check
python3 tools/grater.py lint
python3 tools/grater.py test
./tools/with-flutter.sh 'bash tools/build_rust_ffi.sh debug linux && cd app && flutter build linux --debug'
make apk
```

To regenerate the content pack, clone `SathiyarajS/gate-pyq` into `gate-pyq/` and run `python3 tools/grater.py content`. Don't edit or commit `gate-pyq/`; it's a read-only fixture.

## Layout

| Path | Purpose |
|---|---|
| `crates/` | Rust core: domain, storage, pack compiler, FSRS-7 scheduler, analytics, FFI |
| `app/` | Flutter client (Linux, Windows, Android) with bundled fonts, icons, sounds and content pack |
| `content_repo/` | Git-tracked questions, syllabus, aliases and source hashes |
| `tools/` | Content importer, pack checker, APK checker and the `grater` CLI |
| `docs/` | Decisions, spec, architecture, pipeline, setup, testing, task board, roadmap |
| `gate-pyq/` | Gitignored upstream fixture; never modify |

## Documentation

- [Decisions and stop rules](docs/00-DECISIONS.md)
- [MVRL spec](docs/01-MVRL-SPEC.md)
- [Architecture](docs/02-ARCHITECTURE.md)
- [Content pipeline](docs/03-CONTENT-PIPELINE.md)
- [Data sources](docs/04-DATA-SOURCES.md)
- [Development setup](docs/05-DEVELOPMENT.md)
- [Testing](docs/06-TESTING.md)
- [Task board](docs/07-TASK-BOARD.md)
- [Post-Feb 2027 roadmap](docs/08-ROADMAP.md)

## Attribution

For personal, non-commercial use. Adapted question data, solutions and explanations come from [SathiyarajS/gate-pyq](https://github.com/SathiyarajS/gate-pyq) under CC BY-NC-SA 4.0; the compiled pack changes their format for offline use. Cropped GATE question images come from the original papers of the IITs and IISc, reproduced with source and year cited for study. `grater` claims no rights in them. Details in [ATTRIBUTION.md](ATTRIBUTION.md).
