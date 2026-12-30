#!/usr/bin/env bash
# All linters and format checks. Runs inside devenv shell.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=tools/_env.sh
source "tools/_env.sh"

echo "== rustfmt =="
cargo fmt --all -- --check

echo "== clippy =="
cargo clippy --workspace --all-targets -- -D warnings

echo "== taplo (TOML) =="
taplo fmt --check Cargo.toml deny.toml .cargo/config.toml crates/*/Cargo.toml

echo "== ruff (Python) =="
ruff check tools
ruff format --check tools

echo "== yamllint (YAML) =="
yamllint -c .yamllint.yml content_repo devenv.yaml .github/workflows lefthook.yml AppImageBuilder.yml app/*.yaml

echo "== markdownlint (Markdown) =="
markdownlint-cli2

echo "== repo, docs & content checks =="
python3 tools/grater.py check --allow-missing-corpus
python3 tools/grater.py docs-check
python3 tools/check_content.py --db app/assets/content.db --repo content_repo

echo "== shellcheck (Shell) =="
shellcheck scripts/*.sh tools/*.sh

if [ -f .fvmrc ] && [ -e .fvm/flutter_sdk ]; then
  FLUTTER_VERSION="$(grater_read_flutter_version .fvmrc)"
  echo "== dart format + analyze (fvm ${FLUTTER_VERSION}) =="
  ./tools/with-flutter.sh 'cd app && dart format --output=none --set-exit-if-changed lib test && flutter analyze'
else
  echo "== dart: skipped (bootstrap with ./tools/with-flutter.sh bootstrap) =="
fi

echo "lint OK"
