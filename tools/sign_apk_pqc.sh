#!/usr/bin/env bash
# Signs an unsigned release APK using Android APK Signature Scheme v3.2
# (hybrid classical EC/RSA + post-quantum ML-DSA with dual rotation lineages).
#
# Required env/args:
#   INPUT_APK              path to unsigned release APK
#   OUTPUT_APK             destination path for signed, 16 KB aligned APK
#   GRATER_KS_PATH         PKCS12/JKS keystore containing all 3 signer aliases
#   GRATER_KS_PASS         keystore password (passed via env: to apksigner, never argv)
#   GRATER_CLASSICAL_LINEAGE  rotation lineage: standalone -> hybrid classical key
#   GRATER_PQC_LINEAGE     rotation lineage: standalone -> hybrid ML-DSA key
#
# Optional env:
#   GRATER_STANDALONE_ALIAS       default: standalone
#   GRATER_HYBRID_CLASSICAL_ALIAS default: hybrid-classical
#   GRATER_HYBRID_PQC_ALIAS       default: hybrid-pqc
#   GRATER_HYBRID_MIN_SDK         default: 37
#   ANDROID_HOME / ANDROID_SDK_ROOT (falls back to <repo>/.android-sdk)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
SDK_ROOT="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$ROOT/.android-sdk}}"

INPUT_APK="${INPUT_APK:-}"
OUTPUT_APK="${OUTPUT_APK:-}"
GRATER_KS_PATH="${GRATER_KS_PATH:-}"
GRATER_KS_PASS="${GRATER_KS_PASS:-}"
GRATER_CLASSICAL_LINEAGE="${GRATER_CLASSICAL_LINEAGE:-}"
GRATER_PQC_LINEAGE="${GRATER_PQC_LINEAGE:-}"

STANDALONE_ALIAS="${GRATER_STANDALONE_ALIAS:-standalone}"
CLASSICAL_ALIAS="${GRATER_HYBRID_CLASSICAL_ALIAS:-hybrid-classical}"
PQC_ALIAS="${GRATER_HYBRID_PQC_ALIAS:-hybrid-pqc}"
HYBRID_MIN_SDK="${GRATER_HYBRID_MIN_SDK:-37}"

for req in INPUT_APK OUTPUT_APK GRATER_KS_PATH GRATER_KS_PASS GRATER_CLASSICAL_LINEAGE GRATER_PQC_LINEAGE; do
  if [ -z "${!req}" ]; then
    echo "FAIL: missing required env var $req" >&2
    exit 1
  fi
done
for f in "$INPUT_APK" "$GRATER_KS_PATH" "$GRATER_CLASSICAL_LINEAGE" "$GRATER_PQC_LINEAGE"; do
  if [ ! -f "$f" ]; then
    echo "FAIL: required file not found: $f" >&2
    exit 1
  fi
done

find_build_tool_37() {
  local name="$1"
  local best=""
  best="$(
    python3 - "$SDK_ROOT/build-tools" "$name" <<'PY'
import pathlib, re, sys
root, tool = pathlib.Path(sys.argv[1]), sys.argv[2]
if not root.is_dir():
    raise SystemExit(1)
cands = []
for d in root.iterdir():
    if not d.is_dir():
        continue
    m = re.match(r"^(\d+)\.(\d+)\.(\d+)$", d.name)
    if not m:
        continue
    ver = tuple(int(x) for x in m.groups())
    if ver[0] < 37:
        continue
    path = d / tool
    if path.is_file():
        cands.append((ver, path))
if not cands:
    raise SystemExit(1)
cands.sort(key=lambda item: item[0])
print(cands[-1][1])
PY
  )" || {
    echo "FAIL: $name from Android SDK build-tools >= 37.0.0 not found under $SDK_ROOT/build-tools" >&2
    exit 1
  }
  printf '%s\n' "$best"
}

ZIPALIGN="$(find_build_tool_37 zipalign)"
APKSIGNER="$(find_build_tool_37 apksigner)"

OUT_DIR="$(dirname "$OUTPUT_APK")"
mkdir -p "$OUT_DIR"
TMP_ALIGNED="$(mktemp "$OUT_DIR/.grater-aligned.XXXXXX.apk")"
TMP_SIGNED="$(mktemp "$OUT_DIR/.grater-signed.XXXXXX.apk")"
cleanup() {
  rm -f "$TMP_ALIGNED" "$TMP_SIGNED" "${TMP_SIGNED}.idsig"
}
trap cleanup EXIT

"$ZIPALIGN" -f -P 16 4 "$INPUT_APK" "$TMP_ALIGNED"

export GRATER_KS_PASS
bash "$APKSIGNER" sign \
  --ks "$GRATER_KS_PATH" \
  --ks-key-alias "$STANDALONE_ALIAS" \
  --ks-pass env:GRATER_KS_PASS \
  --key-pass env:GRATER_KS_PASS \
  --next-signer \
  --ks "$GRATER_KS_PATH" \
  --ks-key-alias "$CLASSICAL_ALIAS" \
  --ks-pass env:GRATER_KS_PASS \
  --key-pass env:GRATER_KS_PASS \
  --signer-lineage "$GRATER_CLASSICAL_LINEAGE" \
  --hybrid-signer-role classical \
  --next-signer \
  --ks "$GRATER_KS_PATH" \
  --ks-key-alias "$PQC_ALIAS" \
  --ks-pass env:GRATER_KS_PASS \
  --key-pass env:GRATER_KS_PASS \
  --signer-lineage "$GRATER_PQC_LINEAGE" \
  --hybrid-signer-role pqc \
  --hybrid-min-sdk-version "$HYBRID_MIN_SDK" \
  --out "$TMP_SIGNED" \
  "$TMP_ALIGNED"

mv -f "$TMP_SIGNED" "$OUTPUT_APK"
echo "OK: signed $OUTPUT_APK with hybrid PQC APK Signature Scheme v3.2 (minSdk=$HYBRID_MIN_SDK)"
