#!/usr/bin/env bash
# Project-local Flutter + Android toolchain (D16): fvm 3.50.3, writable .android-sdk,
# rust-overlay (for aarch64-linux-android std), cargo-ndk, jdk17, Linux desktop libs.
# Replaces the old `nix-shell -p flutter` wrapper: Flutter is pinned in .fvmrc and
# cached in .fvm-cache/, never evaluated through nixpkgs' Flutter wrapper.
#
# Usage:
#   tools/with-flutter.sh bootstrap          # one-time SDK + Flutter setup
#   tools/with-flutter.sh <command...>        # run any command inside the shell
#   tools/with-flutter.sh                     # interactive dev shell
#
# Everything is installed inside this repo folder (D1) and no grater Rust crate
# is ever built in nix-store (D16).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CALLER_PWD="$PWD"

# Pinned nixpkgs (matching devenv.lock) + rust-overlay revision for reproducible builds.
NIXPKGS_URL="https://github.com/NixOS/nixpkgs/archive/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6.tar.gz"
RUST_OVERLAY_URL="https://github.com/oxalica/rust-overlay/archive/cbb147b0c1ba528cf4cf888be59d4b236ed0c59f.tar.gz"
NDK_VERSION="28.2.13676358"
SDK_PACKAGES=(
  "cmdline-tools;latest"
  "platform-tools"
  "platforms;android-36"
  "build-tools;36.0.0"
  "cmake;3.22.1"
  "ndk;${NDK_VERSION}"
)

# shellcheck disable=SC2016 # Nix expression is intentionally single-quoted.
SHELL_EXPR='
with import <nixpkgs> { overlays = [ (import <rust-overlay>) ]; };
let
  rustToolchain = rust-bin.stable."1.99.1".default.override {
    targets = [ "aarch64-linux-android" ];
  };
  nixLibs = lib.filter (p: builtins.pathExists "${p}/lib") [
    gtk3 glib.out wayland fontconfig.lib libglvnd libxkbcommon libepoxy
    atk pango.out cairo gdk-pixbuf libx11 libxext libxrender libxi libxtst
    freetype pixman libpng zlib libdrm libxcb libxau libxdmcp
  ];
  nixLdFlags = lib.concatMapStringsSep " "
    (p: "-rpath,${p}/lib -rpath-link,${p}/lib -L${p}/lib") nixLibs;
  nixLibPath = lib.concatMapStringsSep ":" (p: "${p}/lib") nixLibs;
in mkShell {
  packages = [
    fvm unzip sdkmanager cargo-ndk jdk17 sccache patchelf
    gtk3 cmake ninja pkg-config clang
    rustToolchain
  ];
  shellHook = "export NIX_LDFLAGS=\"${nixLdFlags}\" GRATER_NIX_LIB_PATH=\"${nixLibPath}\"";
}
'

export FVM_CACHE_PATH="$ROOT/.fvm-cache"
export ANDROID_HOME="$ROOT/.android-sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$NDK_VERSION"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
export SCCACHE_DIR="${SCCACHE_DIR:-$ROOT/.sccache}"
export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
export SCCACHE_BASEDIRS="${SCCACHE_BASEDIRS:-$ROOT}"
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
export TMPDIR="${TMPDIR:-$ROOT/target/test-tmp}"
export XDG_CACHE_HOME="${XDG_CACHE_HOME:-$ROOT/.cache}"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ROOT/.fvm/flutter_sdk/bin:$PATH"
mkdir -p "$FVM_CACHE_PATH" "$ANDROID_HOME" "$CARGO_TARGET_DIR" "$SCCACHE_DIR" "$TMPDIR" "$XDG_CACHE_HOME"

if [ "$#" -eq 0 ] || [ "$1" = "bootstrap" ]; then
  BOOTSTRAP=1
  shift || true
else
  BOOTSTRAP=0
fi

# Support both `tools/with-flutter.sh 'cd app && flutter test'` and argv form.
if [ "$#" -eq 1 ] && [[ "$1" == *" "* ]]; then
  set -- bash -c "$1"
fi

CMD_Q=""
for arg in "$@"; do
  CMD_Q+=" $(printf '%q' "$arg")"
done
SDK_Q=""
for pkg in "${SDK_PACKAGES[@]}"; do
  SDK_Q+=" $(printf '%q' "$pkg")"
done

INNER="set -e
cd $(printf '%q' "$ROOT")
export TMPDIR=$(printf '%q' "$TMPDIR")
export JAVA_HOME=\"\$(dirname \"\$(dirname \"\$(readlink -f \"\$(command -v javac)\")\")\")\"
if [ \"$BOOTSTRAP\" = 1 ]; then
  yes | sdkmanager --sdk_root=\"\$ANDROID_HOME\" --licenses >/dev/null 2>&1 || true
  sdkmanager --sdk_root=\"\$ANDROID_HOME\" $SDK_Q
  FVM_CACHE_PATH=\"\$FVM_CACHE_PATH\" fvm use 3.50.3 --force
  FVM_CACHE_PATH=\"\$FVM_CACHE_PATH\" fvm flutter config --android-sdk \"\$ANDROID_HOME\" --no-analytics
  (cd app && FVM_CACHE_PATH=\"\$FVM_CACHE_PATH\" fvm flutter pub get)
  FVM_CACHE_PATH=\"\$FVM_CACHE_PATH\" fvm flutter --version
fi
cd $(printf '%q' "$CALLER_PWD")
${CMD_Q:-true}
"

exec nix-shell -I "nixpkgs=$NIXPKGS_URL" -I "rust-overlay=$RUST_OVERLAY_URL" -E "$SHELL_EXPR" --run "$INNER"
