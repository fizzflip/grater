# grater

Offline GATE 2027 CS revision app for Linux, Windows, and Android. Pick your exam date and daily time budget, and `grater` builds a timed sprint from past-year questions, grades answers against official keys, and schedules reviews with FSRS-7 clamped to the exam date (target retention fixed at `0.90`). The four tabs cover `Today`, `Syllabus`, `Search`, and `Progress`; active sprints run full-screen over them.

Everything stays in SQLite on your device. No account, no runtime network calls, and no LLM. Settings includes local lossless backup export and restore (on Android, through Storage Access Framework).

## Downloads

GitHub releases are built by CI on `v*` tags: [v0.3.0](https://github.com/fizzflip/grater/releases/tag/v0.3.0).

| Platform | File | How to run |
|---|---|---|
| Linux x86_64 | `grater-0.3.0-x86_64.AppImage` | `chmod +x` and run |
| Windows x64 | `grater-0.3.0-windows-x64.zip` | Extract, run `grater.exe` |
| Android arm64-v8a | `grater-0.3.0-arm64-v8a.apk` | Install on device |

From `v0.3.0` onward, Android APKs are signed with a persistent hybrid post-quantum APK Signature Scheme v3.2 identity (`ML-DSA-65`, EC `secp521r1`, and RSA-4096 rotation lineages). Because `v0.1.0` and `v0.2.0` used ephemeral debug keys, upgrading from either requires one uninstall and reinstall; later releases upgrade in place. Desktop bundles keep user data where it is.

The compiled 61.3 MB pack (`14.3 MB` `content.db` + `47.0 MB` `assets.bin`) is committed under `app/assets/`, so a clone builds without the upstream corpus. It holds 3,406 questions (`1,505` clean `OFFICIAL`-key gradeable, `664` from 2020–2026, `165` deprecated for 2027), 3,871 unique cropped WebP images, 56 topics (`54` active), and 23 concept cards.

## Build from source

Use `devenv shell` (or `, devenv shell` / `tools/with-toolchain.sh`) for Rust, Python, and linters, and `./tools/with-flutter.sh` for Flutter 3.50.3, the writable Android SDK/NDK, and `cargo-ndk`. If `devenv` is on `PATH`, `direnv allow` activates `.envrc` automatically; otherwise `.envrc` exits with a short error. Cargo artifacts stay in `target/` and `.sccache/` inside this repo rather than `nix-store`.

```sh
, devenv shell
./tools/with-flutter.sh bootstrap
python3 tools/grater.py check
python3 tools/grater.py lint
python3 tools/grater.py test
./tools/with-flutter.sh 'bash tools/build_rust_ffi.sh debug linux && cd app && flutter build linux --debug'
make apk
```

To rebuild the content pack, clone `SathiyarajS/gate-pyq` into `gate-pyq/` and run `python3 tools/grater.py content`. Treat `gate-pyq/` as read-only; never edit or commit it.

## Layout

| Path | Purpose |
|---|---|
| `crates/` | Rust core: domain, storage, pack compiler, FSRS-7 scheduler, analytics, FFI |
| `app/` | Flutter client (Linux, Windows, Android) with bundled fonts, icons, sounds, and content pack |
| `content_repo/` | Git-tracked questions, syllabus, aliases, and source hashes |
| `tools/` | Content importer, pack checker, APK checker, PQC signer, and the `grater` CLI |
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

For personal, non-commercial use. `grater` source code is MIT-licensed ([LICENSE](LICENSE)), and bundled fonts carry their own licenses under `app/assets/fonts/`. Adapted question data, solutions, and explanations come from [SathiyarajS/gate-pyq](https://github.com/SathiyarajS/gate-pyq) under CC BY-NC-SA 4.0; the compiled pack changes their format for offline use. Cropped GATE question images come from the original papers of the IITs and IISc, reproduced with source and year cited for study. `grater` claims no rights in them. Details in [ATTRIBUTION.md](ATTRIBUTION.md).
