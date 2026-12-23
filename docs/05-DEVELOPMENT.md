# 05 — Development setup, caching and tooling

## Toolchain policy (D16)

- **Primary: `devenv` 2.4** (`devenv.nix` + `devenv.yaml`) provides prebuilt nixpkgs binaries: Rust, Python, sccache, mold, nextest, cargo-deny, cargo-audit, taplo, ruff, shellcheck, yamllint, markdownlint, lefthook, sqlite.
- **Flutter on demand:** `tools/with-flutter.sh "<command>"` or `comma flutter`. Flutter is excluded from the default devshell because nixpkgs' Flutter wrapper downloads Android SDK artifacts during evaluation (slow, unreliable cache).
- **Never build grater's Rust crates in nix-store.** `CARGO_TARGET_DIR=$PWD/target` and `SCCACHE_DIR=$PWD/.sccache` are forced inside this project directory. Only prebuilt nixpkgs derivations enter nix-store.
- Interactive alternative: `comma <command>` (opens an interactive picker; requires a TTY).
- Lightweight fallback without devenv: `tools/with-toolchain.sh "<command>"` (prebuilt Rust + Python + lint binaries).
- Non-interactive shells where `devenv` isn't on `PATH` can use the already-materialized local profile: `PATH="$PWD/.devenv/profile/bin:$PATH"`.
- Keep even test temp files inside the repo by setting `TMPDIR="$PWD/target/test-tmp"` (both test suites use RAII cleanup guards).

## Bootstrap

```sh
devenv shell                       # enters the full devshell
devenv tasks list                  # inspect available tasks
devenv tasks run grater:lint       # run a named task
lefthook install                   # optional: enable pre-commit hooks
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
| CI | `Swatinem/rust-cache` + `sccache-action` (`CARGO_INCREMENTAL=0`) + Flutter action cache | GitHub Actions |

- **`CARGO_INCREMENTAL` policy:** CI forces `CARGO_INCREMENTAL=0` so `sccache` caches workspace `rlib`s across PRs/branches on cold runners. Local shells keep Cargo's default `CARGO_INCREMENTAL=1` for ~1s single-branch edits while `sccache` still caches non-incremental registry dependencies; export `CARGO_INCREMENTAL=0` when switching branches or rebuilding after `cargo clean`.
- **`tools/grater.py` defaults:** `run()` auto-sets `CARGO_TARGET_DIR`, `SCCACHE_DIR`, `SCCACHE_CACHE_SIZE=10G`, `SCCACHE_BASEDIRS`, and `RUSTC_WRAPPER=sccache` (when present) even outside `devenv shell`. Run `make cache-stats` to inspect sizes and hit rates.
- **No global `.cargo/config.toml`:** `rustc-wrapper` and linker flags (`pkgs.mold` is included in `devenv.nix` for future refresh) are intentionally not hardcoded globally so cross-platform builds (Windows/Android/plain Cargo per D4) stay portable.

Optional remote sccache backend (S3 / GCS / Cachix) can be added later by setting `SCCACHE_BUCKET` — no code change needed. `cachix.enable = false` in `devenv.nix` so no account is required.

**Disk budget:** `target/` ~3.0 GB (`debug` 2.6 GB, `release` 498 MB), `.sccache/` ~719 MB, `out/content.db` ~135 MB, `gate-pyq/` ~287 MB (read-only fixture). Use `make cache-stats` to inspect; `make clean-cache` (sccache + test temp), `make clean-out` (`out/content.db`), or `make clean` (all build artifacts). **None of these touch `gate-pyq/` or `content_repo/`.**

## Linters and formatters (`scripts/lint.sh`, `scripts/fmt.sh`)

| Language | Check | Auto-fix |
|---|---|---|
| Rust | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` | `cargo fmt --all` |
| Cargo TOML | `taplo fmt --check` | `taplo fmt` |
| Python | `ruff check tools`, `ruff format --check tools` | `ruff check --fix`, `ruff format` |
| YAML | `yamllint -c .yamllint.yml` | manual |
| Markdown | `markdownlint-cli2` (MD013 off) | `markdownlint-cli2 --fix` |
| Dart | `dart format --output=none --set-exit-if-changed lib`, `flutter analyze` | `dart format lib` |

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
| `python3 tools/grater.py run-desktop` | `flutter run -d linux` |
| `python3 tools/grater.py apk` | Android release build |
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
- `python3 tools/grater.py test` supports `--rust-only` and skips Flutter automatically if `flutter` is not on `PATH`.
- `cargo-deny` and `cargo-audit` are available in the devshell (`make deny`, `make audit`); `prettier`, `pydantic`, and `pillow` were trimmed as unused.

## Daily loop (T8 onward)

1. `python3 tools/grater.py content` if `gate-pyq` or `content_repo` changed.
2. `python3 tools/grater.py lint && python3 tools/grater.py test`.
3. Launch app, complete a daily sprint, review diagnostics.
4. Bug found → record in `docs/BLOCKERS.md`, fix in next timebox, no feature creep.
