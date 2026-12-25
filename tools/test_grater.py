#!/usr/bin/env python3
"""Unit tests for tools/grater.py asset sync integrity."""

from __future__ import annotations

import hashlib
import json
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
            self.assertEqual(len(good), len(corrupt))

            manifest = {
                "db_bytes": len(good),
                "db_sha256": hashlib.sha256(good).hexdigest(),
            }
            manifest_bytes = json.dumps(manifest).encode("utf-8")
            (out_dir / "content.db").write_bytes(good)
            (out_dir / "pack_manifest.json").write_bytes(manifest_bytes)
            # Same byte length and identical manifest, but corrupted DB bytes.
            (app_assets / "content.db").write_bytes(corrupt)
            (app_assets / "pack_manifest.json").write_bytes(manifest_bytes)

            with mock.patch.object(grater, "ROOT", root):
                grater._sync_app_assets()
                self.assertEqual((app_assets / "content.db").read_bytes(), good)

                # Once synced, a second call should be a no-op without rewriting.
                with mock.patch.object(grater, "_copy_file_atomic") as copy_mock:
                    grater._sync_app_assets()
                    copy_mock.assert_not_called()


if __name__ == "__main__":
    unittest.main()
