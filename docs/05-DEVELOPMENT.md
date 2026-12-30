# 05 — Development setup, caching and tooling

## Toolchain policy (D16)

- **Primary: `devenv` 2.4** (`devenv.nix` + `devenv.yaml`) provides prebuilt nixpkgs binaries: Rust, Python, sccache, mold, nextest, cargo-deny, cargo-audit, taplo, ruff, shellcheck, yamllint, markdownlint, lefthook, sqlite.
- **Flutter + Android on demand (T8 migration):** `tools/with-flutter.sh "<command>"` uses `fvm` pinned to `3.50.3` in `.fvmrc` with its cache in `.fvm-cache/`, plus a **writable** Android SDK in `.android-sdk/` (`sdkmanager` from nixpkgs, NDK `28.2.13676358`, platform `36`, build-tools `36.0.0` + `37.0.0`, `jdk25`) and `rust-overlay` `1.99.1` with the `aarch64-linux-android` target + `cargo-ndk`. It replaced the old `nix-shell -p flutter` wrapper: nixpkgs' Flutter wrapper downloads Android SDK artifacts on shell evaluation, and nix-store SDKs are read-only so Gradle cannot install missing components.
- **Never build grater's Rust crates in nix-store.** `CARGO_TARGET_DIR=$PWD/target`, `SCCACHE_DIR=$PWD/.sccache`, and all toolchain caches stay inside this project directory. Only prebuilt nixpkgs derivations enter nix-store.
- Interactive alternative: `comma <command>` (opens an interactive picker; requires a TTY).
- Lightweight fallback without devenv: `tools/with-toolchain.sh <command...>` (prebuilt Rust + Python + `shellcheck`/`cargo-deny`/`cargo-audit` + lint binaries, pinned to `devenv.lock`'s nixpkgs rev).
- Non-interactive shells where `devenv` isn't on `PATH` can use the already-materialized local profile: `PATH="$PWD/.devenv/profile/bin:$PATH"`.
- Keep even test temp files inside the repo by setting `TMPDIR="$PWD/target/test-tmp"` (both test suites use RAII cleanup guards).

## Bootstrap

```sh
devenv shell                       # enters the full devshell
devenv tasks list                  # inspect available tasks
devenv tasks run grater:lint       # run a named task
lefthook install                   # optional: enable pre-commit hooks
./tools/with-flutter.sh bootstrap  # one-time Flutter 3.50.3 + writable Android SDK setup
./tools/with-flutter.sh 'cd app && flutter test'
```

Or in an interactive terminal with comma: `, devenv`, `, cargo`, `, flutter`.

`.envrc` calls `eval "$(devenv direnvrc)"`, so `devenv` must be on `PATH` for direnv auto-activation (e.g. `comma -i devenv` or `nix profile install nixpkgs#devenv`).

## Build caching (designed from T0)

| Layer | Mechanism | Location |
|---|---|---|
| Dependency resolution | `Cargo.lock` committed | repo root |
| Incremental Rust build | `CARGO_TARGET_DIR` | `./target/` (gitignored) |
| Cross-branch compile cache | `sccache` via `RUSTC_WRAPPER` (`10G` cap, `SCCACHE_BASEDIRS=$PWD`) | `./.sccache/` (gitignored) |
| Nix toolchain | prebuilt nixpkgs + devenv eval cache | nix-store / `.devenv/` |
| CI | `sccache-action` (`CARGO_INCREMENTAL=0`) + Flutter action cache | GitHub Actions |

- **`CARGO_INCREMENTAL` policy:** `devenv.nix`, `tools/_env.sh`, `tools/grater.py`, and CI all force `CARGO_INCREMENTAL=0` so `sccache` caches workspace `rlib`s reliably across branches and runners.
- **Shared shell/Python defaults:** `tools/_env.sh` centralizes Cargo/sccache/`CARGO_INCREMENTAL=0`/`TMPDIR`/`NIXPKGS_URL` exports plus `grater_read_flutter_version` (reading `.fvmrc`), sourced by `tools/build_rust_ffi.sh`, `tools/with-toolchain.sh`, `tools/with-flutter.sh`, and `scripts/lint.sh`. `tools/grater.py` mirrors those defaults in `run()` and reuses `tools/_common.py` for SHA-256 and atomic writes. Run `make cache-stats` to inspect sizes and hit rates.
- **Target-scoped `.cargo/config.toml`:** enables `mold` only for `x86_64-unknown-linux-gnu` so Windows and Android builds stay portable.

Optional remote sccache backend (S3 / GCS / Cachix) can be added later by setting `SCCACHE_BUCKET` — no code change needed. `cachix.enable = false` in `devenv.nix` so no account is required.

**Design assets:** Stitch "grater — Material 3 Indigo" tokens live in `app/lib/theme/grater_theme.dart`; bundled offline fonts (`Manrope` 400–700, `Geist Mono` 400–600 + OFL licences) are in `app/assets/fonts/`, WAV sound effects in `app/assets/sounds/` played via Android `AudioChannel.kt`, and icons via local trimmed `Phosphor.ttf` / `Phosphor-Fill.ttf` mapped in `app/lib/theme/app_icons.dart` (tree-shaken in release).

**Release packaging:** `app/assets/{content.db,assets.bin,pack_manifest.json}` (`61.3 MB` / `58.5 MiB` split pack: `content.db` `14.30 MB` + `assets.bin` `47.05 MB` `hybrid_gray_l15_86_p6_vp8l`) is committed so fresh clones and CI are self-contained; locally regenerate it with `python3 tools/grater.py content` when `gate-pyq/` is present (`--skip-import` skips the upstream import step). Linux AppImage assembles a standard freedesktop `AppDir` (`tools/appimage/{AppRun,com.grater.grater.desktop,com.grater.grater.metainfo.xml,grater.png}`) on Ubuntu 22.04 using host GTK3 and Flutter's `$ORIGIN/lib` `RUNPATH`, packed with pinned official `AppImage/appimagetool` `1.9.1` and `AppImage/type2-runtime` `20251108`; Windows portable EXE bundle stages `target/release/gate_ffi.dll` via `app/windows/CMakeLists.txt` alongside the VC++ CRT DLLs and `data/`; Android APK uses `cargo-ndk` arm64-v8a. `.github/workflows/release.yml` publishes all three on `v*` tags with `SHA256SUMS.txt` and `ATTRIBUTION.md`.

**Android release signing & backups:** The Android signing toolchain runs on **JDK 25 LTS** and **SDK Build-Tools `37.0.0`** (with `compileSdk`/`targetSdk` kept at `36`) to sign releases with **APK Signature Scheme v3.2** hybrid post-quantum signatures (`standalone` RSA-4096 fallback + `EC secp521r1` classical + **`ML-DSA-65`** PQC + dual rotation lineages) via the shared `tools/sign_apk_pqc.sh` script. `app/android/app/build.gradle.kts` supports `GRATER_EXTERNAL_SIGNING=true` (emitting `app/build/app/outputs/apk/release/app-release-unsigned.apk` for `sign_apk_pqc.sh`), classical `app/android/key.properties` (gitignored), `GRATER_REQUIRE_RELEASE_SIGNING=true` (fail-closed guard), and `~/.android/debug.keystore` fallback only for local dev builds. Generate `~/grater-release-pqc.jks` (3 aliases: `standalone`, `hybrid-classical`, `hybrid-pqc`) and the 2 lineage files (`apksigner rotate`) outside the repo, then add the 4 required GitHub Secrets (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_CLASSICAL_LINEAGE_BASE64`, `ANDROID_PQC_LINEAGE_BASE64`), the 2 required repo variables (`ANDROID_CERT_SHA256`, `ANDROID_PQC_CERT_SHA256`), and optional alias overrides (`ANDROID_STANDALONE_ALIAS`, `ANDROID_HYBRID_CLASSICAL_ALIAS`, `ANDROID_HYBRID_PQC_ALIAS`); `tools/check_apk.py --strict --require-pqc-v32` verifies scheme v3.2 and both digests via `apksigner verify -v --print-certs`. Lossless JSON backups use format `v4` (including the immutable `sync_events` log alongside readable projections) streamed via file paths (`export_user_data_to_file` / `import_user_data_from_file`); Android uses zero-dependency Storage Access Framework (`BackupChannel.kt`) copying via temp files so exports survive uninstalls with zero storage permissions, while Linux/Windows use native `file_selector` Save/Open dialogs.

**Native FFI packaging:** `tools/build_rust_ffi.sh [debug|release] linux` builds `$CARGO_TARGET_DIR/<mode>/libgate_ffi.so` (parameterized by `LINUX_ARCH`, default `x64`), and `app/linux/CMakeLists.txt` (respecting `CARGO_TARGET_DIR`) installs it automatically into `app/build/linux/x64/<mode>/bundle/lib/` on every `flutter build linux`. `app/windows/CMakeLists.txt` likewise respects `CARGO_TARGET_DIR` and stages `gate_ffi.dll` for `Debug` and `Profile;Release`. `tools/build_rust_ffi.sh release android` runs `cargo ndk -t "${ANDROID_ABI:-arm64-v8a}" -o app/android/app/src/main/jniLibs build --release -p gate_ffi`; `app/android/app/build.gradle.kts` pins NDK `28.2.13676358`, sets `abiFilters += listOf("arm64-v8a")`, and excludes non-arm64 transitive plugin `.so`s via `packaging.jniLibs.excludes` (paired with `--target-platform android-arm64`). `python3 tools/grater.py content` keeps `app/assets/{content.db,assets.bin,pack_manifest.json}` synced with `out/`; `python3 tools/grater.py run-desktop [--release]` and `python3 tools/grater.py apk` both sync assets first and build the native library via `tools/with-flutter.sh`. On Android, `ContentAssetChannel.kt` streams the `14.30 MB` `content.db` out of the APK with a 256 KB buffer and exposes the `STORED` `assets.bin` offset/length directly to Rust; on Linux and Windows desktop, `platform_services_io.dart` reads `data/flutter_assets/assets/{content.db,assets.bin}` directly in-place (with `rootBundle.load` fallback).

**FRB bindings:** `app/lib/bridge/{api,dto,frb_generated*}.dart` and `crates/gate_ffi/src/frb_generated.rs` are generated by `flutter_rust_bridge_codegen 2.13.0` and **committed**, with the hand-written `app/lib/bridge/bridge.dart` barrel re-exporting `api.dart` and `dto.dart` (configured via `app/flutter_rust_bridge.yaml`; see `app/lib/bridge/README.md` for the regeneration command).

**Disk budget (typical warmed vs post-prune):** Warmed: `target/` `~7.2G`, `app/build/` `~1.9G`, `.sccache/` `~1.1G`, `app/.dart_tool/` `~369M`, `.fvm-cache/` `~1.8G`, `.android-sdk/` `~2.9G`, `out/` (`content.db` `14.30 MB` + `assets.bin` `47.05 MB` = `61.3 MB`), `gate-pyq/` `287M` (read-only fixture). Use `make cache-stats` to inspect; `make clean-cache` (sccache + test temp), `make clean-out` (`out/`), or `make clean` (all build artifacts). **None of these touch `gate-pyq/`, `content_repo/`, `.fvm-cache/`, or `.android-sdk/`.**

## Linters and formatters (`scripts/lint.sh`, `scripts/fmt.sh`)

| Language | Check | Auto-fix |
|---|---|---|
| Rust | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` | `cargo fmt --all` |
| Cargo TOML | `taplo fmt --check` | `taplo fmt` |
| Python | `ruff check tools`, `ruff format --check tools` | `ruff check --fix`, `ruff format` |
| YAML | `yamllint -c .yamllint.yml` | manual |
| Markdown | `markdownlint-cli2` (MD013 off) | `markdownlint-cli2 --fix` |
| Shell | `shellcheck scripts/*.sh tools/*.sh` | manual |
| Content pack | `python3 tools/check_content.py --db app/assets/content.db --repo content_repo` | rebuild via `content` |
| Dart | `dart format --output=none --set-exit-if-changed lib test`, `flutter analyze` | `dart format lib test` |

`.github/workflows/ci.yml` runs the same checks on push/PR. `lefthook.yml` wires local pre-commit hooks.

## Commands

`make <target>` delegates to `python3 tools/grater.py <target>` (works without GNU make):

| Command | Purpose |
|---|---|
| `python3 tools/grater.py help` | list targets |
| `python3 tools/grater.py check` | verify skeleton + 54-node DAG weights |
| `python3 tools/grater.py docs-check` | verify docs and README links |
| `python3 tools/grater.py lint` / `fmt` | all linters / auto-formatters |
| `python3 tools/grater.py content` | import `gate-pyq` → `content_repo/questions/`, then compile `out/content.db` |
| `python3 tools/grater.py test` | `cargo test --workspace` + Python tests + `flutter test` |
| `python3 tools/grater.py clippy` | Rust clippy |
| `python3 tools/grater.py run-desktop` | build host `libgate_ffi.so`, sync assets, `flutter run -d linux` |
| `python3 tools/grater.py apk` | sync assets, build arm64-v8a `libgate_ffi.so`, `flutter build apk --release` |
| `python3 tools/grater.py verify` | full checklist |

Direct equivalents inside devenv:

```sh
cargo check --workspace
cargo nextest run --workspace
cargo run -p gate_pack -- build --repo content_repo --out out/content.db
python3 tools/check_content.py --db out/content.db
```

## Fixture caution

`gate-pyq/` is gitignored and **not recoverable from this repo**. Never run `git clean -fdx` in this directory — it deletes ignored files including the entire upstream corpus (122 MB of crops + 14.7 MB JSON). Use `git clean -fd` (without `-x`) instead.

- `python3 tools/grater.py check` verifies the local repo including `gate-pyq/data/questions.json`; pass `--allow-missing-corpus` in CI (where `gate-pyq/` is gitignored).
- `python3 tools/grater.py test` supports `--rust-only` and skips Flutter automatically if `.fvmrc` or `.fvm/flutter_sdk` is absent.
- `cargo-deny` (configured via `deny.toml`) and `cargo-audit` are available in the devshell (`make deny`, `make audit`); `prettier`, `pydantic`, and `pillow` were trimmed as unused.

## Daily loop (T8 onward)

1. `python3 tools/grater.py content` if `gate-pyq` or `content_repo` changed.
2. `python3 tools/grater.py lint && python3 tools/grater.py test`.
3. Launch app, complete a daily sprint, review diagnostics.
4. Bug found → record in `docs/BLOCKERS.md`, fix in next timebox, no feature creep.
