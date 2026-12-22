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

PKGS=(
  rustc
  cargo
  rustfmt
  clippy
  gnumake
  pkg-config
  python3Packages.pyyaml
  python3Packages.pydantic
  python3Packages.pillow
)

if [ "$#" -eq 0 ]; then
  exec nix-shell -p "${PKGS[@]}"
fi

exec nix-shell -p "${PKGS[@]}" --run "$*"
