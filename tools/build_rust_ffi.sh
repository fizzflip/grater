#!/usr/bin/env bash
# Builds libgate_ffi for the host platform and stages it where FRB looks at runtime.
# Usage: tools/build_rust_ffi.sh [debug|release] [linux|android]
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tools/_env.sh
source "$SCRIPT_DIR/_env.sh"
ROOT="$GRATER_ROOT"

PROFILE="${1:-debug}"
TARGET="${2:-linux}"
LINUX_ARCH="${LINUX_ARCH:-x64}"
ANDROID_ABI="${ANDROID_ABI:-arm64-v8a}"

case "$PROFILE" in
  debug | release) ;;
  *)
    echo "Unsupported profile: $PROFILE (expected debug or release)" >&2
    exit 1
    ;;
esac

mkdir -p "$CARGO_TARGET_DIR" "$TMPDIR" "$SCCACHE_DIR"

case "$TARGET" in
  linux)
    if [ "$PROFILE" = "release" ]; then
      cargo build --release -p gate_ffi
    else
      cargo build -p gate_ffi
    fi
    SO="$CARGO_TARGET_DIR/$PROFILE/libgate_ffi.so"
    bundle="$ROOT/app/build/linux/$LINUX_ARCH/$PROFILE/bundle/lib"
    if [ -d "$bundle" ]; then
      cp "$SO" "$bundle/.libgate_ffi.so.tmp"
      mv -f "$bundle/.libgate_ffi.so.tmp" "$bundle/libgate_ffi.so"
      echo "Staged $SO -> $bundle/libgate_ffi.so"
    fi
    echo "Tip: for flutter run -d linux, set FRB_DART_LOAD_EXTERNAL_LIBRARY_NATIVE_LIB_DIR=$CARGO_TARGET_DIR/$PROFILE"
    ;;
  android)
    if [ -z "${ANDROID_NDK_HOME:-}" ] || [ ! -d "$ANDROID_NDK_HOME" ]; then
      echo "FAIL: ANDROID_NDK_HOME missing; run via tools/with-flutter.sh (bootstrap first)" >&2
      exit 1
    fi
    JNI_DIR="$ROOT/app/android/app/src/main/jniLibs"
    mkdir -p "$JNI_DIR"
    if [ "$PROFILE" = "release" ]; then
      cargo ndk -t "$ANDROID_ABI" -o "$JNI_DIR" build --release -p gate_ffi
    else
      cargo ndk -t "$ANDROID_ABI" -o "$JNI_DIR" build -p gate_ffi
    fi
    echo "Staged $JNI_DIR/$ANDROID_ABI/libgate_ffi.so"
    ;;
  *)
    echo "Unsupported target: $TARGET" >&2
    exit 1
    ;;
esac
