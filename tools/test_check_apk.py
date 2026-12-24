#!/usr/bin/env python3
"""Unit tests for tools/check_apk.py using synthetic APK ZIP fixtures."""

from __future__ import annotations

import hashlib
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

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
    manifest_override: dict[str, object] | None = None,
    extra_entries: list[tuple[str, bytes, int]] | None = None,
    so_compress: int = zipfile.ZIP_STORED,
    so_align: int = 0x4000,
    dex_bytes: bytes | None = None,
) -> None:
    manifest = manifest_override or {
        "db_bytes": len(db_bytes),
        "db_sha256": hashlib.sha256(db_bytes).hexdigest(),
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
            "assets/flutter_assets/assets/pack_manifest.json",
            json.dumps(manifest),
        )
        z.writestr("classes.dex", dex)
        for name, data, ctype in extra_entries or []:
            z.writestr(name, data, compress_type=ctype)


class TestCheckApk(unittest.TestCase):
    def test_valid_fixture_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            apk = Path(tmp) / "app.apk"
            exp_db = Path(tmp) / "content.db"
            exp_db.write_bytes(b"sqlite-fixture-content")
            _build_fixture_apk(apk)
            errs = check_apk.verify_apk(apk, expected_db=exp_db, skip_sdk_tools=True)
            self.assertEqual(errs, [])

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


if __name__ == "__main__":
    unittest.main()
