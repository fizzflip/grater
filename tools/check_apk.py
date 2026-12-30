#!/usr/bin/env python3
"""Verify release APK packaging, ABI parity, 16 KB alignment, content hash, and manifest.

Stdlib-only for ZIP/ELF/DEX checks; invokes Android SDK tools (aapt2, zipalign,
apksigner) when present under ANDROID_HOME / ANDROID_SDK_ROOT / .android-sdk/.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path

from _common import parse_version_tuple, sha256_file_with_size, sha256_stream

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
REQUIRED_MANIFEST_KEYS = (
    "db_bytes",
    "db_sha256",
    "assets_bin_bytes",
    "assets_bin_sha256",
)


def _android_sdk_root() -> Path:
    raw = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    return Path(raw) if raw else (ROOT / ".android-sdk")


def _ndk_version_key(path: Path, sdk_root: Path) -> tuple[int, ...]:
    try:
        rel = path.relative_to(sdk_root / "ndk")
        return parse_version_tuple(rel.parts[0])
    except ValueError:
        return parse_version_tuple(str(path))


def _check_output(cmd: list[str], label: str, errors: list[str]) -> str | None:
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.STDOUT)
    except (OSError, subprocess.CalledProcessError) as exc:
        detail = getattr(exc, "output", None) or str(exc)
        last_line = detail.strip().splitlines()[-1:] or ["unknown"]
        errors.append(f"{label} failed: {last_line[0]}")
        return None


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
    sdk_root = _android_sdk_root()
    build_tools = sdk_root / "build-tools"
    if not build_tools.is_dir():
        return None
    names = [name, f"{name}.bat"] if os.name == "nt" else [name]
    candidates = sorted(
        (
            p / cand
            for p in build_tools.iterdir()
            if p.is_dir()
            for cand in names
            if (p / cand).is_file()
        ),
        key=lambda p: (parse_version_tuple(p.parent.name), p.name == name),
    )
    return candidates[-1] if candidates else None


def _ndk_llvm_tool_name(stem: str) -> str:
    return f"{stem}.exe" if os.name == "nt" else stem


def _find_readelf(sdk_root: Path) -> Path | None:
    system_readelf = shutil.which("readelf")
    if system_readelf:
        return Path(system_readelf)
    exe_name = _ndk_llvm_tool_name("llvm-readelf")
    ndk_readelfs = sorted(
        sdk_root.glob(f"ndk/*/toolchains/llvm/prebuilt/*/bin/{exe_name}"),
        key=lambda p: _ndk_version_key(p, sdk_root),
    )
    if ndk_readelfs:
        return ndk_readelfs[-1]
    devenv_readelf = ROOT / ".devenv/profile/bin/readelf"
    return devenv_readelf if devenv_readelf.is_file() else None


def _find_llvm_objdump(sdk_root: Path) -> Path | None:
    exe_name = _ndk_llvm_tool_name("llvm-objdump")
    objdumps = sorted(
        sdk_root.glob(f"ndk/*/toolchains/llvm/prebuilt/*/bin/{exe_name}"),
        key=lambda p: _ndk_version_key(p, sdk_root),
    )
    return objdumps[-1] if objdumps else None


def _normalize_hex_digest(raw: str) -> str:
    return re.sub(r"[^0-9a-fA-F]", "", raw).lower()


def _parse_apksigner_signers(apksigner_stdout: str) -> dict[str, str]:
    """Parse signer SHA-256 digests from single- or multi-line apksigner blocks."""
    digests: dict[str, str] = {}
    current: str | None = None
    digest_re = re.compile(r"certificate SHA-256 digest:\s*([0-9a-fA-F:]+)")
    header_patterns = (
        ("pqc", re.compile(r"^V3\.2 Hybrid PQC Signer:")),
        ("classical", re.compile(r"^V3\.2 Hybrid Classical Signer:")),
        ("standalone", re.compile(r"^(?:V3\.0 Signer:|Signer #1\b)")),
    )
    for raw_line in apksigner_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        matched_header = False
        for key, pattern in header_patterns:
            if pattern.search(line):
                current = key
                matched_header = True
                break
        if matched_header:
            m = digest_re.search(line)
            if m and current is not None:
                digests.setdefault(current, _normalize_hex_digest(m.group(1)))
                current = None
            continue
        if re.match(r"^(?:V\d+(?:\.\d+)?\s+|Signer\s+#\d+)", line):
            current = None
            continue
        if current is not None:
            m = digest_re.search(line)
            if m:
                digests.setdefault(current, _normalize_hex_digest(m.group(1)))
                current = None
    return digests


def _check_signer_cert(
    apksigner_stdout: str,
    expected_cert_sha256: str | None,
    errors: list[str],
    *,
    require_pqc_v32: bool = False,
    expected_pqc_cert_sha256: str | None = None,
) -> None:
    v32_verified = bool(
        re.search(
            r"Verified using v3\.2 scheme \(APK Signature Scheme v3\.2\):\s*true\b",
            apksigner_stdout,
        )
    )
    signers = _parse_apksigner_signers(apksigner_stdout)
    standalone_actual = signers.get("standalone")
    hybrid_classical_actual = signers.get("classical")
    pqc_actual = signers.get("pqc")

    if standalone_actual:
        print(f"APK signer SHA-256: {standalone_actual}")
    if hybrid_classical_actual:
        print(f"APK v3.2 classical SHA-256: {hybrid_classical_actual}")
    if pqc_actual:
        print(f"APK v3.2 PQC SHA-256: {pqc_actual}")

    if require_pqc_v32:
        if not v32_verified:
            errors.append("APK Signature Scheme v3.2 (hybrid PQC) is not verified")
        if not hybrid_classical_actual:
            errors.append("apksigner output missing V3.2 Hybrid Classical Signer")
        if not pqc_actual:
            errors.append("apksigner output missing V3.2 Hybrid PQC Signer")

    if expected_cert_sha256:
        expected = _normalize_hex_digest(expected_cert_sha256)
        if not standalone_actual:
            errors.append(
                "apksigner --print-certs output missing standalone/Signer #1 SHA-256 digest"
            )
        elif not expected or standalone_actual != expected:
            errors.append(
                f"APK signer SHA-256 mismatch: got {standalone_actual}, expected {expected}"
            )

    if expected_pqc_cert_sha256:
        expected_pqc = _normalize_hex_digest(expected_pqc_cert_sha256)
        if not pqc_actual:
            errors.append(
                "apksigner --print-certs output missing V3.2 Hybrid PQC SHA-256 digest"
            )
        elif not expected_pqc or pqc_actual != expected_pqc:
            errors.append(
                f"APK v3.2 PQC SHA-256 mismatch: got {pqc_actual}, expected {expected_pqc}"
            )


def _check_sdk_tools(
    apk: Path,
    allowed_abis: set[str],
    errors: list[str],
    *,
    expected_cert_sha256: str | None = None,
    require_pqc_v32: bool = False,
    expected_pqc_cert_sha256: str | None = None,
    strict: bool = False,
) -> None:
    aapt2 = _find_latest_build_tool("aapt2")
    if aapt2 is None:
        msg = "aapt2 not found"
        if strict:
            errors.append(f"Missing required tool: {msg}")
        else:
            print(f"WARN: {msg}; skipping manifest/badging checks")
    else:
        badging = _check_output(
            [str(aapt2), "dump", "badging", str(apk)], "aapt2 dump badging", errors
        )
        if badging is not None:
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

        perms = _check_output(
            [str(aapt2), "dump", "permissions", str(apk)],
            "aapt2 dump permissions",
            errors,
        )
        if perms is not None and "android.permission.INTERNET" in perms:
            errors.append("APK requests unexpected android.permission.INTERNET")

        xml = _check_output(
            [str(aapt2), "dump", "xmltree", "--file", "AndroidManifest.xml", str(apk)],
            "aapt2 dump xmltree",
            errors,
        )
        if xml is not None:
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
        msg = "zipalign not found"
        if strict:
            errors.append(f"Missing required tool: {msg}")
        else:
            print(f"WARN: {msg}; skipping 16KB page-alignment verification")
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
    signer_required = bool(
        strict or require_pqc_v32 or expected_cert_sha256 or expected_pqc_cert_sha256
    )
    if apksigner is None or shutil.which("java") is None:
        msg = "apksigner or java not found"
        if signer_required:
            errors.append(
                f"Missing required tool for requested signature verification: {msg}"
            )
        else:
            print(f"WARN: {msg}; skipping APK signature verification")
    else:
        if apksigner.suffix.lower() == ".bat" or os.path.exists("/bin/bash"):
            cmd = [str(apksigner), "verify", "-v", "--print-certs", str(apk)]
        else:
            cmd = ["bash", str(apksigner), "verify", "-v", "--print-certs", str(apk)]
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout).strip().splitlines()[-1:] or [
                "unknown"
            ]
            errors.append(f"apksigner verify failed: {detail[0]}")
        else:
            _check_signer_cert(
                proc.stdout,
                expected_cert_sha256,
                errors,
                require_pqc_v32=require_pqc_v32,
                expected_pqc_cert_sha256=expected_pqc_cert_sha256,
            )


def _check_elf_needed_and_frb_hash(
    so_path: Path | None,
    frb_dart: Path | None,
    errors: list[str],
    *,
    abi: str = "arm64-v8a",
    strict: bool = False,
) -> None:
    if so_path is None or not so_path.is_file():
        return
    sdk_root = _android_sdk_root()
    readelf = _find_readelf(sdk_root)
    if readelf is None:
        msg = "readelf not found"
        if strict:
            errors.append(f"Missing required tool: {msg}")
        else:
            print(f"WARN: {msg}; skipping DT_NEEDED library check")
    else:
        dyn = _check_output([str(readelf), "-d", str(so_path)], "readelf -d", errors)
        if dyn is not None:
            needed = set(
                re.findall(r"\(NEEDED\)\s+Shared library:\s+\[([^\]]+)\]", dyn)
            )
            unexpected = sorted(needed - ALLOWED_NEEDED_LIBS)
            if unexpected:
                errors.append(
                    f"{so_path.name} ({abi}): unexpected DT_NEEDED libraries: {unexpected}"
                )

    if abi != "arm64-v8a" or frb_dart is None or not frb_dart.is_file():
        return
    hash_m = re.search(
        r"rustContentHash => (-?\d+);", frb_dart.read_text(encoding="utf-8")
    )
    if not hash_m:
        errors.append(f"Could not parse rustContentHash from {frb_dart}")
        return
    expected_u32 = int(hash_m.group(1)) & 0xFFFFFFFF

    objdump = _find_llvm_objdump(sdk_root)
    if objdump is None:
        msg = "llvm-objdump not found"
        if strict:
            errors.append(f"Missing required tool: {msg}")
        else:
            print(f"WARN: {msg}; skipping FRB content hash verification")
    else:
        dis = _check_output(
            [
                str(objdump),
                "-d",
                "--disassemble-symbols=frb_get_rust_content_hash",
                str(so_path),
            ],
            "llvm-objdump",
            errors,
        )
        if dis is None:
            return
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
    expected_cert_sha256: str | None = None,
    require_pqc_v32: bool = False,
    expected_pqc_cert_sha256: str | None = None,
    frb_dart: Path | None = None,
    skip_sdk_tools: bool = False,
    strict: bool = False,
) -> list[str]:
    allowed = allowed_abis or {"arm64-v8a"}
    errors: list[str] = []
    if not apk.is_file():
        return [f"APK not found: {apk}"]
    if expected_db is not None and not expected_db.is_file():
        errors.append(f"Expected content.db not found: {expected_db}")
    if expected_assets_bin is not None and not expected_assets_bin.is_file():
        errors.append(f"Expected assets.bin not found: {expected_assets_bin}")

    apk_gate_ffi_by_abi: dict[str, bytes] = {}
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
                if entry_name == so_name:
                    apk_gate_ffi_by_abi[abi] = so_bytes

        for sound_name in ("tap.wav", "success.wav"):
            sound_entry = f"assets/flutter_assets/assets/sounds/{sound_name}"
            if sound_entry not in names:
                errors.append(f"Missing bundled sound asset: {sound_entry}")

        manifest_name = "assets/flutter_assets/assets/pack_manifest.json"
        db_name = "assets/flutter_assets/assets/content.db"
        assets_bin_name = "assets/flutter_assets/assets/assets.bin"
        manifest: dict[str, object] | None = None
        if manifest_name not in names:
            errors.append(f"Missing asset: {manifest_name}")
        else:
            try:
                parsed = json.loads(z.read(manifest_name).decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError) as exc:
                errors.append(f"Corrupt {manifest_name}: {exc}")
            else:
                if not isinstance(parsed, dict):
                    errors.append(f"Corrupt {manifest_name}: expected JSON object")
                else:
                    manifest = parsed
                    missing_keys = [
                        k for k in REQUIRED_MANIFEST_KEYS if k not in parsed
                    ]
                    if missing_keys:
                        errors.append(
                            f"Corrupt {manifest_name}: missing keys {missing_keys}"
                        )

        if db_name not in names:
            errors.append(f"Missing asset: {db_name}")
        else:
            with z.open(db_name) as f:
                db_len, db_sha = sha256_stream(f)
            if manifest is not None:
                if manifest.get("db_bytes") != db_len:
                    errors.append(
                        f"content.db size mismatch: apk={db_len}, manifest={manifest.get('db_bytes')}"
                    )
                if manifest.get("db_sha256") != db_sha:
                    errors.append(
                        f"content.db SHA-256 mismatch: apk={db_sha}, manifest={manifest.get('db_sha256')}"
                    )
            if expected_db is not None and expected_db.is_file():
                exp_len, exp_sha = sha256_file_with_size(expected_db)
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
            with z.open(assets_bin_name) as f:
                a_len, a_sha = sha256_stream(f)
            if manifest is not None:
                if manifest.get("assets_bin_bytes") != a_len:
                    errors.append(
                        f"assets.bin size mismatch: apk={a_len}, manifest={manifest.get('assets_bin_bytes')}"
                    )
                if manifest.get("assets_bin_sha256") != a_sha:
                    errors.append(
                        f"assets.bin SHA-256 mismatch: apk={a_sha}, manifest={manifest.get('assets_bin_sha256')}"
                    )
            if expected_assets_bin is not None and expected_assets_bin.is_file():
                exp_len, exp_sha = sha256_file_with_size(expected_assets_bin)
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
        _check_sdk_tools(
            apk,
            allowed,
            errors,
            expected_cert_sha256=expected_cert_sha256,
            require_pqc_v32=require_pqc_v32,
            expected_pqc_cert_sha256=expected_pqc_cert_sha256,
            strict=strict,
        )
    # Inspect only libgate_ffi.so entries extracted from the APK (never fall back to disk).
    for abi, so_bytes in sorted(apk_gate_ffi_by_abi.items()):
        with tempfile.TemporaryDirectory() as tmp:
            extracted_so = Path(tmp) / "libgate_ffi.so"
            extracted_so.write_bytes(so_bytes)
            _check_elf_needed_and_frb_hash(
                extracted_so, frb_dart, errors, abi=abi, strict=strict
            )
    return errors


def main() -> int:
    ap = argparse.ArgumentParser(description="Verify grater Android release APK")
    ap.add_argument(
        "--apk",
        type=Path,
        default=ROOT / "app/build/app/outputs/flutter-apk/app-release.apk",
    )
    ap.add_argument("--expected-db", type=Path, default=None)
    ap.add_argument("--expected-assets-bin", type=Path, default=None)
    ap.add_argument("--expected-cert-sha256", type=str, default=None)
    ap.add_argument("--require-pqc-v32", action="store_true")
    ap.add_argument("--expected-pqc-cert-sha256", type=str, default=None)
    ap.add_argument(
        "--frb-dart",
        type=Path,
        default=ROOT / "app/lib/bridge/frb_generated.dart",
    )
    ap.add_argument("--abi", action="append", default=None)
    ap.add_argument("--skip-sdk-tools", action="store_true")
    ap.add_argument(
        "--strict",
        action="store_true",
        help="Fail instead of warning when SDK/ELF inspection tools are unavailable",
    )
    args = ap.parse_args()

    default_db = ROOT / "out/content.db"
    default_assets = ROOT / "out/assets.bin"
    expected_db = (
        args.expected_db
        if args.expected_db is not None
        else (default_db if default_db.is_file() else None)
    )
    expected_assets = (
        args.expected_assets_bin
        if args.expected_assets_bin is not None
        else (default_assets if default_assets.is_file() else None)
    )

    allowed = set(args.abi) if args.abi else {"arm64-v8a"}
    errors = verify_apk(
        args.apk,
        allowed_abis=allowed,
        expected_db=expected_db,
        expected_assets_bin=expected_assets,
        expected_cert_sha256=args.expected_cert_sha256,
        require_pqc_v32=args.require_pqc_v32,
        expected_pqc_cert_sha256=args.expected_pqc_cert_sha256,
        frb_dart=args.frb_dart,
        skip_sdk_tools=args.skip_sdk_tools,
        strict=args.strict,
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
