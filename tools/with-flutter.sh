#!/usr/bin/env bash
# On-demand Flutter invocation (prebuilt nixpkgs derivation).
# Kept out of devenv.nix because nixpkgs' flutter wrapper downloads Android SDK
# artifacts during shell evaluation, which is slow and not reliably cached.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ "$#" -eq 0 ]; then
  exec nix-shell -p flutter
fi
exec nix-shell -p flutter --run "cd '$ROOT/app' && $*"
