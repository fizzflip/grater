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

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
export SCCACHE_DIR="${SCCACHE_DIR:-$ROOT/.sccache}"
export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
export SCCACHE_BASEDIRS="${SCCACHE_BASEDIRS:-$ROOT}"
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
mkdir -p "$CARGO_TARGET_DIR" "$SCCACHE_DIR"

# Pinned to the same NixOS/nixpkgs revision as devenv.lock for reproducibility.
NIXPKGS_URL="https://github.com/NixOS/nixpkgs/archive/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6.tar.gz"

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
  python3Packages.pyyaml
)

if [ "$#" -eq 0 ]; then
  exec nix-shell -I "nixpkgs=$NIXPKGS_URL" -p "${PKGS[@]}"
fi

exec nix-shell -I "nixpkgs=$NIXPKGS_URL" -p "${PKGS[@]}" --run "$*"
