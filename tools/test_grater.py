#!/usr/bin/env python3
"""Unit tests for tools/grater.py CLI subparsers, asset sync, and docs_check."""

from __future__ import annotations

import hashlib
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import grater


class TestGraterAssetSync(unittest.TestCase):
    def test_sync_app_assets_detects_same_size_corruption_via_sha256(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out_dir = root / "out"
            app_assets = root / "app" / "assets"
            out_dir.mkdir(parents=True)
            app_assets.mkdir(parents=True)

            good = b"VALID-SQLITE-PAYLOAD"
            corrupt = b"BAD!!-SQLITE-PAYLOAD"
            assets_bin = b"RIFF\x04\x00\x00\x00WEBP"
            self.assertEqual(len(good), len(corrupt))

            manifest = {
                "db_bytes": len(good),
                "db_sha256": hashlib.sha256(good).hexdigest(),
                "assets_bin_bytes": len(assets_bin),
                "assets_bin_sha256": hashlib.sha256(assets_bin).hexdigest(),
            }
            manifest_bytes = json.dumps(manifest).encode("utf-8")
            (out_dir / "content.db").write_bytes(good)
            (out_dir / "assets.bin").write_bytes(assets_bin)
            (out_dir / "pack_manifest.json").write_bytes(manifest_bytes)
            # Same byte length and identical manifest, but corrupted DB bytes.
            (app_assets / "content.db").write_bytes(corrupt)
            (app_assets / "assets.bin").write_bytes(assets_bin)
            (app_assets / "pack_manifest.json").write_bytes(manifest_bytes)

            with mock.patch.object(grater, "ROOT", root):
                grater._sync_app_assets()
                self.assertEqual((app_assets / "content.db").read_bytes(), good)
                self.assertEqual((app_assets / "assets.bin").read_bytes(), assets_bin)

                # Once synced, a second call should be a no-op without rewriting.
                with mock.patch.object(grater, "atomic_copy_file") as copy_mock:
                    grater._sync_app_assets()
                    copy_mock.assert_not_called()

    def test_sync_app_assets_fails_loudly_on_corrupt_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out_dir = root / "out"
            app_assets = root / "app" / "assets"
            out_dir.mkdir(parents=True)
            app_assets.mkdir(parents=True)
            (out_dir / "content.db").write_bytes(b"db")
            (out_dir / "assets.bin").write_bytes(b"assets")
            (out_dir / "pack_manifest.json").write_bytes(b"{not-json")

            with mock.patch.object(grater, "ROOT", root):
                with self.assertRaises(ValueError):
                    grater._sync_app_assets()
                self.assertEqual(grater._ensure_app_assets(), 1)

    def test_link_or_copy_does_not_chmod_source_inode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "src.bin"
            dst = root / "dst.bin"
            src.write_bytes(b"payload")
            os.chmod(src, 0o600)

            grater._link_or_copy_atomic(src, dst)
            self.assertEqual(src.stat().st_mode & 0o777, 0o600)
            self.assertEqual(dst.stat().st_mode & 0o777, 0o644)
            self.assertEqual(dst.read_bytes(), b"payload")


class TestGraterCli(unittest.TestCase):
    def test_verify_accepts_skip_import_and_passes_to_helper(self) -> None:
        with (
            mock.patch.object(grater, "check", return_value=0),
            mock.patch.object(grater, "docs_check", return_value=0),
            mock.patch.object(grater, "main_content_and_test", return_value=0) as m,
        ):
            rc = grater.main(["verify", "--skip-import", "--rust-only"])
            self.assertEqual(rc, 0)
            m.assert_called_once_with(skip_import=True, rust_only=True)

    def test_subparsers_reject_cross_command_flags(self) -> None:
        with self.assertRaises(SystemExit):
            grater._build_parser().parse_args(["docs-check", "--skip-import"])

    def test_docs_check_ignores_fenced_links_and_reports_missing_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs").mkdir()
            for d in grater.DOCS:
                (root / "docs" / d).write_text("x" * 120, encoding="utf-8")
            (root / "README.md").write_text(
                "```md\n[ignored](does-not-exist.md)\n```\n",
                encoding="utf-8",
            )
            (root / "ATTRIBUTION.md").write_text("ok\n", encoding="utf-8")
            (root / "docs/BLOCKERS.md").write_text("ok\n", encoding="utf-8")
            # Intentionally omit app/lib/bridge/README.md to assert error instead of crash.
            with mock.patch.object(grater, "ROOT", root):
                self.assertEqual(grater.docs_check(), 1)
            (root / "app/lib/bridge").mkdir(parents=True)
            (root / "app/lib/bridge/README.md").write_text("ok\n", encoding="utf-8")
            with mock.patch.object(grater, "ROOT", root):
                self.assertEqual(grater.docs_check(), 0)


if __name__ == "__main__":
    unittest.main()
