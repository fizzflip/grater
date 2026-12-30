#!/usr/bin/env python3
"""Unit tests for tools/check_apk.py using synthetic APK ZIP fixtures."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_apk


def _make_elf64_so(*, p_align: int = 0x4000, p_offset: int = 0x4000) -> bytes:
    """Minimal valid 64-bit LE ELF with one PT_LOAD segment."""
    header = bytearray(64)
    header[0:4] = b"\x7fELF"
    header[4] = 2  # ELFCLASS64
    header[5] = 1  # ELFDATA2LSB
    struct.pack_into("<Q", header, 32, 64)  # e_phoff
    struct.pack_into("<HH", header, 54, 56, 1)  # e_phentsize, e_phnum
    phdr = struct.pack(
        "<IIQQQQQQ",
        1,  # PT_LOAD
        5,  # PF_R | PF_X
        p_offset,
        0x4000,
        0x4000,
        16,
        16,
        p_align,
    )
    return bytes(header) + phdr


def _build_fixture_apk(
    path: Path,
    *,
    db_bytes: bytes = b"sqlite-fixture-content",
    assets_bin_bytes: bytes = b"RIFF\x04\x00\x00\x00WEBP",
    assets_bin_compress: int = zipfile.ZIP_STORED,
    manifest_override: dict[str, object] | None = None,
    extra_entries: list[tuple[str, bytes, int]] | None = None,
    so_compress: int = zipfile.ZIP_STORED,
    so_align: int = 0x4000,
    dex_bytes: bytes | None = None,
) -> None:
    manifest = manifest_override or {
        "db_bytes": len(db_bytes),
        "db_sha256": hashlib.sha256(db_bytes).hexdigest(),
        "assets_bin_bytes": len(assets_bin_bytes),
        "assets_bin_sha256": hashlib.sha256(assets_bin_bytes).hexdigest(),
    }
    dex = (
        dex_bytes
        if dex_bytes is not None
        else b"|".join(check_apk.EXPECTED_DEX_STRINGS)
    )
    with zipfile.ZipFile(path, "w") as z:
        z.writestr(
            "lib/arm64-v8a/libgate_ffi.so",
            _make_elf64_so(p_align=so_align),
            compress_type=so_compress,
        )
        z.writestr(
            "assets/flutter_assets/assets/content.db",
            db_bytes,
            compress_type=zipfile.ZIP_DEFLATED,
        )
        z.writestr(
            "assets/flutter_assets/assets/assets.bin",
            assets_bin_bytes,
            compress_type=assets_bin_compress,
        )
        z.writestr(
            "assets/flutter_assets/assets/pack_manifest.json",
            json.dumps(manifest),
        )
        z.writestr("classes.dex", dex)
        for sound in ("tap.wav", "success.wav"):
            z.writestr(f"assets/flutter_assets/assets/sounds/{sound}", b"RIFF")
        for name, data, ctype in extra_entries or []:
            z.writestr(name, data, compress_type=ctype)


class TestCheckApk(unittest.TestCase):
    def test_valid_fixture_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            exp_db = Path(tmp) / "content.db"
            exp_db.write_bytes(b"sqlite-fixture-content")
            exp_assets = Path(tmp) / "assets.bin"
            exp_assets.write_bytes(b"RIFF\x04\x00\x00\x00WEBP")
            _build_fixture_apk(apk)
            errs = check_apk.verify_apk(
                apk,
                expected_db=exp_db,
                expected_assets_bin=exp_assets,
                skip_sdk_tools=True,
            )
            self.assertEqual(errs, [])

    def test_detects_compressed_assets_bin(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            _build_fixture_apk(apk, assets_bin_compress=zipfile.ZIP_DEFLATED)
            errs = check_apk.verify_apk(apk, skip_sdk_tools=True)
            self.assertTrue(any("assets.bin must be STORED" in e for e in errs), errs)

    def test_detects_extra_abi_missing_libgate_ffi(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            _build_fixture_apk(
                apk,
                extra_entries=[
                    ("lib/x86_64/libflutter.so", _make_elf64_so(), zipfile.ZIP_STORED)
                ],
            )
            errs = check_apk.verify_apk(apk, skip_sdk_tools=True)
            self.assertTrue(any("ABIs mismatch" in e for e in errs), errs)
            self.assertTrue(any("lib/x86_64/libgate_ffi.so" in e for e in errs), errs)

    def test_detects_tampered_content_db_and_compressed_so(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            _build_fixture_apk(
                apk,
                db_bytes=b"tampered",
                manifest_override={"db_bytes": 8, "db_sha256": "0" * 64},
                so_compress=zipfile.ZIP_DEFLATED,
            )
            errs = check_apk.verify_apk(apk, skip_sdk_tools=True)
            self.assertTrue(any("SHA-256 mismatch" in e for e in errs), errs)
            self.assertTrue(any("must be STORED" in e for e in errs), errs)

    def test_detects_bad_elf_alignment_and_missing_dex_string(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            _build_fixture_apk(apk, so_align=0x1000, dex_bytes=b"incomplete")
            errs = check_apk.verify_apk(apk, skip_sdk_tools=True)
            self.assertTrue(any("p_align=0x1000" in e for e in errs), errs)
            self.assertTrue(any("Missing DEX contract string" in e for e in errs), errs)

    def test_warns_when_sdk_and_elf_tools_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apk = root / "app.apk"
            so = root / "libgate_ffi.so"
            so.write_bytes(_make_elf64_so())
            frb = root / "frb_generated.dart"
            frb.write_text("int get rustContentHash => 1234;\n", encoding="utf-8")
            _build_fixture_apk(apk)

            stdout = io.StringIO()
            with (
                mock.patch.object(check_apk, "ROOT", root),
                mock.patch.object(
                    check_apk, "_find_latest_build_tool", return_value=None
                ),
                mock.patch.object(check_apk.shutil, "which", return_value=None),
                mock.patch.dict(
                    check_apk.os.environ, {"ANDROID_HOME": str(root / "no-sdk")}
                ),
                contextlib.redirect_stdout(stdout),
            ):
                errs: list[str] = []
                check_apk._check_sdk_tools(apk, {"arm64-v8a"}, errs)
                check_apk._check_elf_needed_and_frb_hash(so, frb, errs)
            out = stdout.getvalue()
            self.assertEqual(errs, [])
            self.assertIn("WARN: aapt2 not found", out)
            self.assertIn("WARN: zipalign not found", out)
            self.assertIn("WARN: apksigner or java not found", out)
            self.assertIn("WARN: readelf not found", out)
            self.assertIn("WARN: llvm-objdump not found", out)

    def test_detects_missing_sound_asset(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            manifest = {
                "db_bytes": 22,
                "db_sha256": hashlib.sha256(b"sqlite-fixture-content").hexdigest(),
            }
            with zipfile.ZipFile(apk, "w") as z:
                z.writestr(
                    "lib/arm64-v8a/libgate_ffi.so",
                    _make_elf64_so(),
                    compress_type=zipfile.ZIP_STORED,
                )
                z.writestr(
                    "assets/flutter_assets/assets/content.db",
                    b"sqlite-fixture-content",
                    compress_type=zipfile.ZIP_DEFLATED,
                )
                z.writestr(
                    "assets/flutter_assets/assets/pack_manifest.json",
                    json.dumps(manifest),
                )
                z.writestr("classes.dex", b"|".join(check_apk.EXPECTED_DEX_STRINGS))
            errs = check_apk.verify_apk(apk, skip_sdk_tools=True)
            self.assertTrue(
                any("assets/sounds/tap.wav" in e for e in errs),
                errs,
            )
            self.assertTrue(
                any("assets/sounds/success.wav" in e for e in errs),
                errs,
            )

    def test_build_tool_version_sort_and_android_sdk_root_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            sdk = Path(tmp)
            for ver in ("9.0.0", "36.0.0", "35.0.1"):
                d = sdk / "build-tools" / ver
                d.mkdir(parents=True)
                (d / "aapt2").write_text("", encoding="utf-8")
            with mock.patch.dict(
                check_apk.os.environ,
                {"ANDROID_HOME": "", "ANDROID_SDK_ROOT": str(sdk)},
                clear=False,
            ):
                found = check_apk._find_latest_build_tool("aapt2")
            self.assertEqual(found, sdk / "build-tools" / "36.0.0" / "aapt2")

    def test_corrupt_pack_manifest_reports_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            _build_fixture_apk(apk)
            bad = Path(tmp) / "bad.apk"
            with zipfile.ZipFile(apk, "r") as zin, zipfile.ZipFile(bad, "w") as zout:
                for item in zin.infolist():
                    data = (
                        b"{corrupt"
                        if item.filename
                        == "assets/flutter_assets/assets/pack_manifest.json"
                        else zin.read(item.filename)
                    )
                    zout.writestr(item, data)
            errs = check_apk.verify_apk(bad, skip_sdk_tools=True)
            self.assertTrue(any("Corrupt" in e for e in errs), errs)

    def test_non_arm64_abi_skips_arm64_disassembly_and_no_disk_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            with zipfile.ZipFile(apk, "w") as z:
                z.writestr(
                    "lib/x86_64/libgate_ffi.so",
                    _make_elf64_so(),
                    compress_type=zipfile.ZIP_STORED,
                )
                z.writestr(
                    "assets/flutter_assets/assets/content.db",
                    b"sqlite-fixture-content",
                    compress_type=zipfile.ZIP_DEFLATED,
                )
                z.writestr(
                    "assets/flutter_assets/assets/assets.bin",
                    b"RIFF\x04\x00\x00\x00WEBP",
                    compress_type=zipfile.ZIP_STORED,
                )
                z.writestr(
                    "assets/flutter_assets/assets/pack_manifest.json",
                    json.dumps(
                        {
                            "db_bytes": 22,
                            "db_sha256": hashlib.sha256(
                                b"sqlite-fixture-content"
                            ).hexdigest(),
                            "assets_bin_bytes": 12,
                            "assets_bin_sha256": hashlib.sha256(
                                b"RIFF\x04\x00\x00\x00WEBP"
                            ).hexdigest(),
                        }
                    ),
                )
                z.writestr("classes.dex", b"|".join(check_apk.EXPECTED_DEX_STRINGS))
                for sound in ("tap.wav", "success.wav"):
                    z.writestr(f"assets/flutter_assets/assets/sounds/{sound}", b"RIFF")
            frb = Path(tmp) / "frb_generated.dart"
            frb.write_text("int get rustContentHash => 1234;\n", encoding="utf-8")
            with mock.patch.object(check_apk, "_check_output", return_value=""):
                errs = check_apk.verify_apk(
                    apk,
                    allowed_abis={"x86_64"},
                    frb_dart=frb,
                    skip_sdk_tools=True,
                )
            self.assertEqual(errs, [])

            # When libgate_ffi.so is absent from APK, verify_apk must NOT inspect any disk file.
            empty_apk = Path(tmp) / "empty.apk"
            with zipfile.ZipFile(empty_apk, "w") as z:
                z.writestr("classes.dex", b"|".join(check_apk.EXPECTED_DEX_STRINGS))
            with mock.patch.object(
                check_apk, "_check_elf_needed_and_frb_hash"
            ) as elf_mock:
                errs = check_apk.verify_apk(empty_apk, skip_sdk_tools=True)
                elf_mock.assert_not_called()
            self.assertTrue(
                any("lib/arm64-v8a/libgate_ffi.so" in e for e in errs), errs
            )

    def test_signer_cert_sha256_match_mismatch_and_missing(self) -> None:
        digest = "ab" * 32
        colon_digest = ":".join("AB" for _ in range(32))
        output = f"Signer #1 certificate SHA-256 digest: {digest}\n"

        errs: list[str] = []
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            check_apk._check_signer_cert(output, colon_digest, errs)
        self.assertEqual(errs, [])
        self.assertIn(f"APK signer SHA-256: {digest}", stdout.getvalue())

        errs = []
        check_apk._check_signer_cert(output, "cd" * 32, errs)
        self.assertTrue(any("mismatch" in e for e in errs), errs)

        errs = []
        check_apk._check_signer_cert("no digest here\n", digest, errs)
        self.assertTrue(any("missing standalone/Signer #1" in e for e in errs), errs)

    def test_pqc_v32_hybrid_signer_verification(self) -> None:
        standalone = "76" * 32
        hybrid_c = "c1" * 32
        pqc = "ef" * 32
        sample = (
            "Verifies\n"
            "Verified using v3.2 scheme (APK Signature Scheme v3.2): true\n"
            f"V3.2 Hybrid Classical Signer: (minSdkVersion=36, maxSdkVersion=2147483647) certificate SHA-256 digest: {hybrid_c}\n"
            f"V3.2 Hybrid PQC Signer: (minSdkVersion=36, maxSdkVersion=2147483647) certificate SHA-256 digest: {pqc}\n"
            f"V3.0 Signer: certificate SHA-256 digest: {standalone}\n"
        )
        errs: list[str] = []
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            check_apk._check_signer_cert(
                sample,
                standalone,
                errs,
                require_pqc_v32=True,
                expected_pqc_cert_sha256=":".join("EF" for _ in range(32)),
            )
        self.assertEqual(errs, [])
        out = stdout.getvalue()
        self.assertIn(f"APK signer SHA-256: {standalone}", out)
        self.assertIn(f"APK v3.2 classical SHA-256: {hybrid_c}", out)
        self.assertIn(f"APK v3.2 PQC SHA-256: {pqc}", out)

        errs = []
        check_apk._check_signer_cert(
            sample,
            standalone,
            errs,
            require_pqc_v32=True,
            expected_pqc_cert_sha256="00" * 32,
        )
        self.assertTrue(any("PQC SHA-256 mismatch" in e for e in errs), errs)

        errs = []
        check_apk._check_signer_cert(
            "Verified using v3.2 scheme (APK Signature Scheme v3.2): false\n",
            None,
            errs,
            require_pqc_v32=True,
        )
        self.assertTrue(
            any("v3.2 (hybrid PQC) is not verified" in e for e in errs), errs
        )

    def test_multiline_signer_blocks_and_strict_missing_tools(self) -> None:
        standalone = "11" * 32
        classical = "22" * 32
        pqc = "33" * 32
        multiline = (
            "Verifies\n"
            "Verified using v3.2 scheme (APK Signature Scheme v3.2): true\n"
            "V3.2 Hybrid Classical Signer:\n"
            f"    certificate SHA-256 digest: {classical}\n"
            "V3.2 Hybrid PQC Signer:\n"
            f"    certificate SHA-256 digest: {pqc}\n"
            "V3.0 Signer:\n"
            f"    certificate SHA-256 digest: {standalone}\n"
        )
        errs: list[str] = []
        check_apk._check_signer_cert(
            multiline,
            standalone,
            errs,
            require_pqc_v32=True,
            expected_pqc_cert_sha256=pqc,
        )
        self.assertEqual(errs, [])

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apk = root / "app.apk"
            _build_fixture_apk(apk)
            errs = check_apk.verify_apk(
                apk,
                expected_db=root / "does-not-exist.db",
                skip_sdk_tools=True,
            )
            self.assertTrue(
                any("Expected content.db not found" in e for e in errs), errs
            )

            with (
                mock.patch.object(
                    check_apk, "_find_latest_build_tool", return_value=None
                ),
                mock.patch.object(check_apk.shutil, "which", return_value=None),
            ):
                pqc_errs: list[str] = []
                check_apk._check_sdk_tools(
                    apk,
                    {"arm64-v8a"},
                    pqc_errs,
                    require_pqc_v32=True,
                )
                self.assertTrue(
                    any(
                        "Missing required tool for requested signature verification"
                        in e
                        for e in pqc_errs
                    ),
                    pqc_errs,
                )
                strict_errs: list[str] = []
                check_apk._check_sdk_tools(apk, {"arm64-v8a"}, strict_errs, strict=True)
                self.assertTrue(
                    any("aapt2 not found" in e for e in strict_errs), strict_errs
                )
                self.assertTrue(
                    any("zipalign not found" in e for e in strict_errs), strict_errs
                )


if __name__ == "__main__":
    unittest.main()
