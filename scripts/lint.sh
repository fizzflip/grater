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

if [ -f .fvmrc ] && [ -e .fvm/flutter_sdk ]; then
  echo "== dart format + analyze (fvm 3.50.3) =="
  ./tools/with-flutter.sh 'cd app && dart format --output=none --set-exit-if-changed lib test && flutter analyze'
else
  echo "== dart: skipped (bootstrap with ./tools/with-flutter.sh bootstrap) =="
fi

echo "lint OK"
