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
markdownlint-cli2

echo "== repo & docs checks =="
python3 tools/grater.py check --allow-missing-corpus
python3 tools/grater.py docs-check

if command -v shellcheck >/dev/null 2>&1; then
  echo "== shellcheck (Shell) =="
  shellcheck scripts/*.sh tools/*.sh
else
  echo "== shellcheck: skipped (not installed in current shell profile) =="
fi

if command -v dart >/dev/null 2>&1; then
  echo "== dart format + analyze =="
  (cd app && dart format --output=none --set-exit-if-changed lib && flutter analyze)
else
  echo "== dart: skipped (Flutter on demand: ./tools/with-flutter.sh 'dart format --output=none --set-exit-if-changed lib') =="
fi

echo "lint OK"
