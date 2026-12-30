#!/usr/bin/env bash
# Auto-format all sources. Runs inside devenv shell.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=tools/_env.sh
source "tools/_env.sh"

cargo fmt --all
taplo fmt Cargo.toml deny.toml .cargo/config.toml crates/*/Cargo.toml
ruff check --fix tools
ruff format tools
markdownlint-cli2 --fix
if [ -f .fvmrc ] && [ -e .fvm/flutter_sdk ]; then
  ./tools/with-flutter.sh 'cd app && dart format lib test'
else
  echo "dart: skipped (bootstrap with ./tools/with-flutter.sh bootstrap)"
fi

echo "fmt OK"
