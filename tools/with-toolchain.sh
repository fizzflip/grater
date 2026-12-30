#!/usr/bin/env bash
# Run a command with prebuilt nixpkgs toolchain binaries in PATH.
#
# IMPORTANT: this only instantiates prebuilt nixpkgs derivations (rustc, cargo, make,
# python packages). It NEVER builds grater's Rust crates in nix-store. Cargo always
# writes artifacts to ./target in this project directory.
#
# In an interactive terminal you can also use `comma <command>`, which opens an
# interactive picker; non-interactive shells should use this script instead.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tools/_env.sh
source "$SCRIPT_DIR/_env.sh"
# sccache is provided by PKGS inside the nix-shell even if absent on host PATH.
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
mkdir -p "$CARGO_TARGET_DIR" "$SCCACHE_DIR" "$TMPDIR"

PKGS=(
  rustc
  cargo
  rustfmt
  clippy
  sccache
  cargo-nextest
  cargo-deny
  cargo-audit
  taplo
  ruff
  yamllint
  markdownlint-cli2
  shellcheck
  sqlite
  gnumake
  pkg-config
  mold
  imagemagick
  python3Packages.pyyaml
)

if [ "$#" -eq 0 ]; then
  exec nix-shell -I "nixpkgs=$NIXPKGS_URL" -p "${PKGS[@]}"
fi

CMD_Q=""
for arg in "$@"; do
  CMD_Q+=" $(printf '%q' "$arg")"
done

exec nix-shell -I "nixpkgs=$NIXPKGS_URL" -p "${PKGS[@]}" --run "$CMD_Q"
