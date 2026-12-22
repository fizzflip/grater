#!/usr/bin/env bash
# Auto-format all sources. Runs inside devenv shell.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo fmt --all
taplo fmt Cargo.toml crates/*/Cargo.toml
ruff check --fix tools
ruff format tools
markdownlint-cli2 --fix
if command -v dart >/dev/null 2>&1; then
  (cd app && dart format lib)
else
  echo "dart: skipped (Flutter on demand: ./tools/with-flutter.sh 'dart format lib')"
fi

echo "fmt OK"
