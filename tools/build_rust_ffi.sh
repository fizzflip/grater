#!/usr/bin/env bash
# Builds libgate_ffi for the host platform and stages it where FRB looks at runtime.
# Usage: tools/build_rust_ffi.sh [debug|release] [linux|android]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="${1:-debug}"
TARGET="${2:-linux}"
CARGO_PROFILE="$PROFILE"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
export SCCACHE_DIR="${SCCACHE_DIR:-$ROOT/.sccache}"
export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
export SCCACHE_BASEDIRS="${SCCACHE_BASEDIRS:-$ROOT}"
if command -v sccache >/dev/null 2>&1; then
  export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
  export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
fi
export TMPDIR="${TMPDIR:-$ROOT/target/test-tmp}"
mkdir -p "$TMPDIR" "$SCCACHE_DIR"

case "$TARGET" in
  linux)
    if [ "$PROFILE" = "release" ]; then
      cargo build --release -p gate_ffi
    else
      cargo build -p gate_ffi
    fi
    SO="$ROOT/target/$CARGO_PROFILE/libgate_ffi.so"
    for bundle in "$ROOT/app/build/linux/x64/debug/bundle/lib" "$ROOT/app/build/linux/x64/release/bundle/lib"; do
      if [ -d "$bundle" ]; then
        cp "$SO" "$bundle/.libgate_ffi.so.tmp"
        mv -f "$bundle/.libgate_ffi.so.tmp" "$bundle/libgate_ffi.so"
        echo "Staged $SO -> $bundle/libgate_ffi.so"
      fi
    done
    echo "Tip: for flutter run -d linux, set FRB_DART_LOAD_EXTERNAL_LIBRARY_NATIVE_LIB_DIR=$ROOT/target/$CARGO_PROFILE"
    ;;
  android)
    if [ -z "${ANDROID_NDK_HOME:-}" ] || [ ! -d "$ANDROID_NDK_HOME" ]; then
      echo "FAIL: ANDROID_NDK_HOME missing; run via tools/with-flutter.sh (bootstrap first)" >&2
      exit 1
    fi
    JNI_DIR="$ROOT/app/android/app/src/main/jniLibs"
    mkdir -p "$JNI_DIR"
    if [ "$PROFILE" = "release" ]; then
      cargo ndk -t arm64-v8a -o "$JNI_DIR" build --release -p gate_ffi
    else
      cargo ndk -t arm64-v8a -o "$JNI_DIR" build -p gate_ffi
    fi
    echo "Staged $JNI_DIR/arm64-v8a/libgate_ffi.so"
    ;;
  *)
    echo "Unsupported target: $TARGET" >&2; exit 1 ;;
esac
