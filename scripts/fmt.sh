#!/usr/bin/env bash
# Auto-format all sources. Runs inside devenv shell.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo fmt --all
taplo fmt Cargo.toml crates/*/Cargo.toml
ruff check --fix tools
ruff format tools
markdownlint-cli2 --fix "**/*.md" "#gate-pyq/**" "#target/**" "#.devenv/**"
(cd app && dart format lib)

echo "fmt OK"
