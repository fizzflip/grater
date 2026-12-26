#!/usr/bin/env python3
"""Verify release APK packaging, ABI parity, 16 KB alignment, content hash, and manifest.

Stdlib-only for ZIP/ELF/DEX checks; invokes Android SDK tools (aapt2, zipalign,
apksigner) when present under ANDROID_HOME / .android-sdk/.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXPECTED_DEX_STRINGS = (
    b"Lcom/grater/grater/MainActivity;",
    b"com.grater.grater/content_asset",
    b"extractContentDb",
    b"getAssetsPackLocation",
    b"flutter_assets/assets/content.db",
    b"flutter_assets/assets/assets.bin",
    b"expectedBytes",
    b"expectedSha256",
    b"SIZE_MISMATCH",
    b"SHA_MISMATCH",
    b"LOW_STORAGE",
    b"EXTRACT_FAILED",
    b"BAD_ARGS",
)
ALLOWED_NEEDED_LIBS = {"liblog.so", "libdl.so", "libm.so", "libc.so"}


def _sha256_file(path: Path) -> tuple[int, str]:
    h = hashlib.sha256()
    size = 0
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            size += len(chunk)
            h.update(chunk)
    return size, h.hexdigest()


def _check_elf64_16k_alignment(data: bytes, label: str, errors: list[str]) -> None:
    if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        errors.append(f"{label}: not a valid 64-bit little-endian ELF")
        return
    e_phoff = struct.unpack_from("<Q", data, 32)[0]
    e_phentsize, e_phnum = struct.unpack_from("<HH", data, 54)
    loads = 0
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        if off + 56 > len(data):
            errors.append(f"{label}: truncated ELF program header {i}")
            return
        p_type, _flags, p_offset, p_vaddr, _paddr, _filesz, _memsz, p_align = (
            struct.unpack_from("<IIQQQQQQ", data, off)
        )
        if p_type == 1:  # PT_LOAD
            loads += 1
            if p_align < 0x4000:
                errors.append(
                    f"{label}: PT_LOAD segment {loads} p_align=0x{p_align:x} < 0x4000"
                )
            elif (p_offset % 0x4000) != (p_vaddr % 0x4000):
                errors.append(
                    f"{label}: PT_LOAD segment {loads} offset/vaddr misaligned mod 16KB"
                )
    if loads == 0:
        errors.append(f"{label}: zero PT_LOAD segments")


def _find_latest_build_tool(name: str) -> Path | None:
    sdk_root = Path(os.environ.get("ANDROID_HOME") or (ROOT / ".android-sdk"))
    build_tools = sdk_root / "build-tools"
    if not build_tools.is_dir():
        return None
    candidates = sorted(
        (p / name for p in build_tools.iterdir() if (p / name).is_file()),
        key=lambda p: p.parent.name,
    )
    return candidates[-1] if candidates else None


def _check_sdk_tools(apk: Path, allowed_abis: set[str], errors: list[str]) -> None:
    aapt2 = _find_latest_build_tool("aapt2")
    if aapt2 is None:
        print("WARN: aapt2 not found; skipping manifest/badging checks")
    else:
        badging = subprocess.check_output(
            [str(aapt2), "dump", "badging", str(apk)], text=True
        )
        if "application-debuggable" in badging:
            errors.append("APK manifest has application-debuggable set")
        native_m = re.search(r"^native-code:\s*(.+)$", badging, re.MULTILINE)
        if native_m:
            declared = set(re.findall(r"'([^']+)'", native_m.group(1)))
            if declared != allowed_abis:
                errors.append(
                    f"native-code ABIs mismatch: got {sorted(declared)}, expected {sorted(allowed_abis)}"
                )
        else:
            errors.append("aapt2 badging missing native-code declaration")

        perms = subprocess.check_output(
            [str(aapt2), "dump", "permissions", str(apk)], text=True
        )
        if "android.permission.INTERNET" in perms:
            errors.append("APK requests unexpected android.permission.INTERNET")

        xml = subprocess.check_output(
            [str(aapt2), "dump", "xmltree", "--file", "AndroidManifest.xml", str(apk)],
            text=True,
        )
        for attr, expected in [
            ("allowBackup", "false"),
            ("extractNativeLibs", "false"),
            ("minSdkVersion", "24"),
            ("targetSdkVersion", "36"),
        ]:
            if not re.search(rf":{attr}\([^)]+\)={expected}\b", xml):
                errors.append(f"AndroidManifest.xml missing {attr}={expected}")

    zipalign = _find_latest_build_tool("zipalign")
    if zipalign is None:
        print("WARN: zipalign not found; skipping 16KB page-alignment verification")
    else:
        proc = subprocess.run(
            [str(zipalign), "-c", "-P", "16", "4", str(apk)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout).strip().splitlines()[-1:] or [
                "unknown"
            ]
            errors.append(f"zipalign -c -P 16 4 verification failed: {detail[0]}")

    apksigner = _find_latest_build_tool("apksigner")
    if apksigner is None or shutil.which("java") is None:
        print("WARN: apksigner or java not found; skipping APK signature verification")
    else:
        proc = subprocess.run(
            ["bash", str(apksigner), "verify", str(apk)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout).strip().splitlines()[-1:] or [
                "unknown"
            ]
            errors.append(f"apksigner verify failed: {detail[0]}")


def _check_elf_needed_and_frb_hash(
    so_path: Path | None, frb_dart: Path | None, errors: list[str]
) -> None:
    if so_path is None or not so_path.is_file():
        return
    readelf = shutil.which("readelf") or str(ROOT / ".devenv/profile/bin/readelf")
    if not Path(readelf).is_file():
        print("WARN: readelf not found; skipping DT_NEEDED library check")
    else:
        dyn = subprocess.check_output([readelf, "-d", str(so_path)], text=True)
        needed = set(re.findall(r"\(NEEDED\)\s+Shared library:\s+\[([^\]]+)\]", dyn))
        unexpected = sorted(needed - ALLOWED_NEEDED_LIBS)
        if unexpected:
            errors.append(
                f"{so_path.name}: unexpected DT_NEEDED libraries: {unexpected}"
            )

    if frb_dart is None or not frb_dart.is_file():
        return
    hash_m = re.search(
        r"rustContentHash => (-?\d+);", frb_dart.read_text(encoding="utf-8")
    )
    if not hash_m:
        errors.append(f"Could not parse rustContentHash from {frb_dart}")
        return
    expected_u32 = int(hash_m.group(1)) & 0xFFFFFFFF

    sdk_root = Path(os.environ.get("ANDROID_HOME") or (ROOT / ".android-sdk"))
    objdumps = sorted(
        sdk_root.glob("ndk/*/toolchains/llvm/prebuilt/*/bin/llvm-objdump")
    )
    if not objdumps:
        print("WARN: llvm-objdump not found; skipping FRB content hash verification")
    else:
        dis = subprocess.check_output(
            [
                str(objdumps[-1]),
                "-d",
                "--disassemble-symbols=frb_get_rust_content_hash",
                str(so_path),
            ],
            text=True,
        )
        lo_m = re.search(r"(?:mov|movz)\s+w0,\s*#(0x[0-9a-fA-F]+|\d+)", dis)
        hi_m = re.search(
            r"movk\s+w0,\s*#(0x[0-9a-fA-F]+|\d+),\s*lsl\s*#16",
            dis,
        )
        neg_m = re.search(r"movn\s+w0,\s*#(0x[0-9a-fA-F]+|\d+)", dis)
        if lo_m and hi_m:
            actual_u32 = (int(hi_m.group(1), 0) << 16) | int(lo_m.group(1), 0)
        elif lo_m:
            actual_u32 = int(lo_m.group(1), 0) & 0xFFFFFFFF
        elif neg_m:
            actual_u32 = (~int(neg_m.group(1), 0)) & 0xFFFFFFFF
        else:
            snippet = " | ".join(ln.strip() for ln in dis.strip().splitlines()[-4:])
            errors.append(
                f"Could not decode frb_get_rust_content_hash instructions: {snippet}"
            )
            return
        if actual_u32 != expected_u32:
            errors.append(
                f"FRB content hash mismatch: so=0x{actual_u32:08x}, dart=0x{expected_u32:08x}"
            )


def verify_apk(
    apk: Path,
    *,
    allowed_abis: set[str] | None = None,
    expected_db: Path | None = None,
    expected_assets_bin: Path | None = None,
    jnilibs_so: Path | None = None,
    frb_dart: Path | None = None,
    skip_sdk_tools: bool = False,
) -> list[str]:
    allowed = allowed_abis or {"arm64-v8a"}
    errors: list[str] = []
    if not apk.is_file():
        return [f"APK not found: {apk}"]

    apk_gate_ffi_bytes: bytes | None = None
    with zipfile.ZipFile(apk) as z:
        names = set(z.namelist())
        abis = {
            parts[1]
            for name in names
            if name.startswith("lib/")
            for parts in [name.split("/")]
            if len(parts) >= 3
        }
        if abis != allowed:
            errors.append(
                f"APK lib/ ABIs mismatch: got {sorted(abis)}, expected {sorted(allowed)}"
            )
        for abi in sorted(abis | allowed):
            so_name = f"lib/{abi}/libgate_ffi.so"
            if so_name not in names:
                errors.append(f"Missing native library: {so_name}")
            for entry_name in sorted(
                n for n in names if n.startswith(f"lib/{abi}/") and n.endswith(".so")
            ):
                info = z.getinfo(entry_name)
                if info.compress_type != zipfile.ZIP_STORED:
                    errors.append(
                        f"{entry_name} must be STORED (compress_type=0), got {info.compress_type}"
                    )
                so_bytes = z.read(entry_name)
                _check_elf64_16k_alignment(so_bytes, entry_name, errors)
                if entry_name == so_name and abi == "arm64-v8a":
                    apk_gate_ffi_bytes = so_bytes

        for sound_name in ("tap.wav", "success.wav"):
            sound_entry = f"assets/flutter_assets/assets/sounds/{sound_name}"
            if sound_entry not in names:
                errors.append(f"Missing bundled sound asset: {sound_entry}")

        manifest_name = "assets/flutter_assets/assets/pack_manifest.json"
        db_name = "assets/flutter_assets/assets/content.db"
        assets_bin_name = "assets/flutter_assets/assets/assets.bin"
        if manifest_name not in names:
            errors.append(f"Missing asset: {manifest_name}")
            manifest: dict[str, object] = {}
        else:
            manifest = json.loads(z.read(manifest_name).decode("utf-8"))

        if db_name not in names:
            errors.append(f"Missing asset: {db_name}")
        else:
            h = hashlib.sha256()
            db_len = 0
            with z.open(db_name) as f:
                for chunk in iter(lambda: f.read(1 << 20), b""):
                    db_len += len(chunk)
                    h.update(chunk)
            db_sha = h.hexdigest()
            if manifest:
                if manifest.get("db_bytes") != db_len:
                    errors.append(
                        f"content.db size mismatch: apk={db_len}, manifest={manifest.get('db_bytes')}"
                    )
                if manifest.get("db_sha256") != db_sha:
                    errors.append(
                        f"content.db SHA-256 mismatch: apk={db_sha}, manifest={manifest.get('db_sha256')}"
                    )
            if expected_db is not None:
                exp_len, exp_sha = _sha256_file(expected_db)
                if db_len != exp_len or db_sha != exp_sha:
                    errors.append(
                        f"content.db mismatch vs {expected_db}: apk=({db_len}, {db_sha}), expected=({exp_len}, {exp_sha})"
                    )

        if assets_bin_name not in names:
            errors.append(f"Missing asset: {assets_bin_name}")
        else:
            ainfo = z.getinfo(assets_bin_name)
            if ainfo.compress_type != zipfile.ZIP_STORED:
                errors.append(
                    f"{assets_bin_name} must be STORED (noCompress), got compress_type={ainfo.compress_type}"
                )
            ah = hashlib.sha256()
            a_len = 0
            with z.open(assets_bin_name) as f:
                for chunk in iter(lambda: f.read(1 << 20), b""):
                    a_len += len(chunk)
                    ah.update(chunk)
            a_sha = ah.hexdigest()
            if manifest:
                if manifest.get("assets_bin_bytes") != a_len:
                    errors.append(
                        f"assets.bin size mismatch: apk={a_len}, manifest={manifest.get('assets_bin_bytes')}"
                    )
                if manifest.get("assets_bin_sha256") != a_sha:
                    errors.append(
                        f"assets.bin SHA-256 mismatch: apk={a_sha}, manifest={manifest.get('assets_bin_sha256')}"
                    )
            if expected_assets_bin is not None:
                exp_len, exp_sha = _sha256_file(expected_assets_bin)
                if a_len != exp_len or a_sha != exp_sha:
                    errors.append(
                        f"assets.bin mismatch vs {expected_assets_bin}: apk=({a_len}, {a_sha}), expected=({exp_len}, {exp_sha})"
                    )

        dex_blob = b"".join(
            z.read(n) for n in sorted(names) if re.fullmatch(r"classes\d*\.dex", n)
        )
        if not dex_blob:
            errors.append("No classes*.dex found in APK")
        else:
            errors.extend(
                f"Missing DEX contract string: {needle.decode('ascii')}"
                for needle in EXPECTED_DEX_STRINGS
                if needle not in dex_blob
            )

    if not skip_sdk_tools:
        _check_sdk_tools(apk, allowed, errors)
    # Inspect the actual libgate_ffi.so packaged inside the APK rather than jniLibs/ on disk.
    if apk_gate_ffi_bytes is not None:
        with tempfile.TemporaryDirectory() as tmp:
            extracted_so = Path(tmp) / "libgate_ffi.so"
            extracted_so.write_bytes(apk_gate_ffi_bytes)
            _check_elf_needed_and_frb_hash(extracted_so, frb_dart, errors)
    else:
        _check_elf_needed_and_frb_hash(jnilibs_so, frb_dart, errors)
    return errors


def main() -> int:
    ap = argparse.ArgumentParser(description="Verify grater Android release APK")
    ap.add_argument(
        "--apk",
        type=Path,
        default=ROOT / "app/build/app/outputs/flutter-apk/app-release.apk",
    )
    ap.add_argument("--expected-db", type=Path, default=ROOT / "out/content.db")
    ap.add_argument("--expected-assets-bin", type=Path, default=ROOT / "out/assets.bin")
    ap.add_argument(
        "--jnilibs-so",
        type=Path,
        default=ROOT / "app/android/app/src/main/jniLibs/arm64-v8a/libgate_ffi.so",
    )
    ap.add_argument(
        "--frb-dart",
        type=Path,
        default=ROOT / "app/lib/bridge/frb_generated.dart",
    )
    ap.add_argument("--abi", action="append", default=None)
    ap.add_argument("--skip-sdk-tools", action="store_true")
    args = ap.parse_args()

    allowed = set(args.abi) if args.abi else {"arm64-v8a"}
    errors = verify_apk(
        args.apk,
        allowed_abis=allowed,
        expected_db=args.expected_db if args.expected_db.is_file() else None,
        expected_assets_bin=(
            args.expected_assets_bin if args.expected_assets_bin.is_file() else None
        ),
        jnilibs_so=args.jnilibs_so,
        frb_dart=args.frb_dart,
        skip_sdk_tools=args.skip_sdk_tools,
    )
    if errors:
        for err in errors:
            print(f"FAIL: {err}")
        return 1
    size_mb = args.apk.stat().st_size / (1024 * 1024)
    print(
        f"OK: {args.apk.name} ({size_mb:.1f} MiB) verified "
        f"(ABIs={sorted(allowed)}, 16KB aligned, content.db + assets.bin STORED SHA-256, DEX contract)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
