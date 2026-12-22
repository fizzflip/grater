#!/usr/bin/env bash
# All linters and format checks. Runs inside devenv shell.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

echo "== rustfmt =="
cargo fmt --all -- --check

echo "== clippy =="
cargo clippy --workspace --all-targets -- -D warnings

echo "== taplo (TOML) =="
taplo fmt --check Cargo.toml crates/*/Cargo.toml

echo "== ruff (Python) =="
ruff check tools
ruff format --check tools

echo "== yamllint (YAML) =="
yamllint -c .yamllint.yml content_repo devenv.yaml .github/workflows lefthook.yml

echo "== markdownlint (Markdown) =="
markdownlint-cli2 "**/*.md" "#gate-pyq/**" "#target/**" "#.devenv/**"

echo "== dart format + analyze =="
(cd app && dart format --output=none --set-exit-if-changed lib && flutter analyze)

echo "lint OK"
