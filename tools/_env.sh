# shellcheck shell=bash
# Shared toolchain environment for grater shell wrappers.
# Source from repo scripts: source "$(dirname "${BASH_SOURCE[0]}")/_env.sh"

GRATER_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export GRATER_ROOT
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$GRATER_ROOT/target}"
export SCCACHE_DIR="${SCCACHE_DIR:-$GRATER_ROOT/.sccache}"
export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
export SCCACHE_BASEDIRS="${SCCACHE_BASEDIRS:-$GRATER_ROOT}"
if command -v sccache >/dev/null 2>&1; then
  export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
fi
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export TMPDIR="${TMPDIR:-$GRATER_ROOT/target/test-tmp}"
export NIXPKGS_URL="${NIXPKGS_URL:-https://github.com/NixOS/nixpkgs/archive/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6.tar.gz}"

grater_read_flutter_version() {
  local fvmrc="${1:-$GRATER_ROOT/.fvmrc}"
  if [ ! -f "$fvmrc" ]; then
    echo "FAIL: missing $fvmrc" >&2
    return 1
  fi
  local ver=""
  if command -v python3 >/dev/null 2>&1; then
    ver="$(python3 -c 'import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    data = json.load(fh)
val = data.get("flutter")
if not isinstance(val, str) or not val.strip():
    raise SystemExit(1)
print(val.strip())' "$fvmrc")" || true
  else
    ver="$(sed -n 's/.*"flutter"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$fvmrc" | head -n 1)"
  fi
  if [ -z "$ver" ]; then
    echo "FAIL: could not read flutter version from $fvmrc" >&2
    return 1
  fi
  printf '%s\n' "$ver"
}
