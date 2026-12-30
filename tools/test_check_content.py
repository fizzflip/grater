#!/usr/bin/env python3
"""Unit tests for `tools/check_content.py` (T3)."""

from __future__ import annotations

import hashlib
import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
ROOT = TOOLS_DIR.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import check_content

CONTENT_SQL = (
    ROOT / "crates" / "gate_storage" / "migrations" / "content" / "001_init.sql"
)
WEBP_BYTES = b"RIFF\x10\x00\x00\x00WEBPAAAA11112222"
WEBP_SHA = hashlib.sha256(WEBP_BYTES).hexdigest()


def _build_fixture(td: Path) -> tuple[Path, Path]:
    repo = td / "repo"
    out = td / "out"
    repo.mkdir()
    out.mkdir()
    db_path = out / "content.db"
    assets_bin = out / "assets.bin"
    assets_bin.write_bytes(WEBP_BYTES)

    conn = sqlite3.connect(db_path)
    conn.executescript(CONTENT_SQL.read_text(encoding="utf-8"))
    conn.execute(
        "INSERT INTO pack_meta (pack_id, schema_ver, content_ver, built_at_ms) "
        "VALUES ('p', 4, 'v1', 1766000000000)"
    )
    conn.execute(
        "INSERT INTO topics (id, domain, title, cs_weight, est_study_mins, deprecated_2027) "
        "VALUES ('os.sched', 'os', 'Scheduling', 100.0, 40, 0)"
    )
    conn.execute(
        "INSERT INTO assets (asset_id, mime_type, encoding, byte_offset, byte_len) "
        "VALUES (?, 'image/webp', 'raw', 0, ?)",
        (WEBP_SHA, len(WEBP_BYTES)),
    )
    prompt_ast = json.dumps([{"t": "asset_image", "asset_id": WEBP_SHA, "alt": "Q1"}])
    sol_ast = json.dumps(
        [{"t": "bullet_list", "items": [[{"t": "text", "v": "step"}]]}]
    )
    ans_json = json.dumps({"mode": "mcq", "alternatives": [0]})
    conn.execute(
        """INSERT INTO questions (
            id, topic_id, q_type, marks, neg_marks, expected_secs, difficulty,
            gradeable, source_label, search_title, year, deprecated_2027, answer_source,
            discrepancy_ids, answer_json, prompt_ast, solution_ast
           ) VALUES ('CS-2025-Q1','os.sched','MCQ',1,?,?,3,1,'GATE CS-2025 Q1','CPU scheduling Q1',2025,0,'OFFICIAL','[]',?,?,?)""",
        (-1.0 / 3.0, 90, ans_json, prompt_ast, sol_ast),
    )
    conn.execute(
        "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body) "
        "VALUES ('QUESTION', 'CS-2025-Q1', 'os.sched', 'Q1', 'deadlock cache')"
    )
    conn.commit()
    conn.execute("VACUUM")
    conn.close()

    manifest = {
        "schema_ver": 1,
        "counts": {
            "topics": 1,
            "questions": 1,
            "gradeable": 1,
            "deprecated_2027": 0,
            "assets_unique": 1,
            "assets_total": 1,
            "tiers": {"OFFICIAL": 1},
        },
        "questions": [
            {
                "id": "CS-2025-Q1",
                "topic_id": "os.sched",
                "q_type": "MCQ",
                "marks": 1,
                "neg_marks": -1.0 / 3.0,
                "gradeable": True,
                "source_label": "GATE CS-2025 Q1",
                "year": 2025,
                "deprecated_2027": False,
                "answer_source": "OFFICIAL",
                "crops": [WEBP_SHA],
            }
        ],
    }
    (repo / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    _write_pack_manifest(db_path)
    return db_path, repo


def _write_pack_manifest(db_path: Path, *, asset_profile: str = "raw") -> None:
    assets_bin = db_path.parent / "assets.bin"
    pm = {
        "pack_id": "p",
        "schema_ver": 4,
        "asset_profile": asset_profile,
        "db_bytes": db_path.stat().st_size,
        "db_sha256": hashlib.sha256(db_path.read_bytes()).hexdigest(),
        "assets_bin_bytes": assets_bin.stat().st_size,
        "assets_bin_sha256": hashlib.sha256(assets_bin.read_bytes()).hexdigest(),
        "topics": 1,
        "topic_prereqs": 0,
        "concept_cards": 0,
        "questions": 1,
        "gradeable": 1,
        "deprecated_2027": 0,
        "assets": 1,
        "fts_rows": 1,
    }
    (db_path.parent / "pack_manifest.json").write_text(json.dumps(pm), encoding="utf-8")


class TestCheckContent(unittest.TestCase):
    def test_valid_fixture_passes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 0)

    def test_detects_tampered_asset(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            (db.parent / "assets.bin").write_bytes(b"BAD!_HEADER_111122223333")
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_detects_empty_bullet_list_item(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            conn = sqlite3.connect(db)
            conn.execute(
                "UPDATE questions SET solution_ast = ?",
                (json.dumps([{"t": "bullet_list", "items": [[]]}]),),
            )
            conn.commit()
            conn.close()
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_detects_stale_sha256_and_wrong_count(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            pm_path = db.parent / "pack_manifest.json"
            pm = json.loads(pm_path.read_text(encoding="utf-8"))
            pm["db_sha256"] = "0" * 64
            pm_path.write_text(json.dumps(pm), encoding="utf-8")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

            _write_pack_manifest(db)
            pm = json.loads(pm_path.read_text(encoding="utf-8"))
            pm["questions"] = 999
            pm_path.write_text(json.dumps(pm), encoding="utf-8")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_detects_row_drift_and_crop_order_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            m_path = repo / "manifest.json"
            manifest = json.loads(m_path.read_text(encoding="utf-8"))
            manifest["questions"][0]["deprecated_2027"] = True
            m_path.write_text(json.dumps(manifest), encoding="utf-8")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

            manifest["questions"][0]["deprecated_2027"] = False
            manifest["questions"][0]["crops"] = []
            m_path.write_text(json.dumps(manifest), encoding="utf-8")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_detects_positive_neg_marks_via_manifest_bypass(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            conn = sqlite3.connect(db)
            conn.execute("PRAGMA ignore_check_constraints = ON")
            conn.execute("UPDATE questions SET neg_marks = 0.5")
            conn.commit()
            conn.close()
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_detects_stray_tmp_and_empty_fts(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            (db.parent / "content.db.tmp").write_bytes(b"stale")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)
            (db.parent / "content.db.tmp").unlink()

            conn = sqlite3.connect(db)
            conn.execute("DELETE FROM search_fts")
            conn.commit()
            conn.close()
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

    def test_raw_profile_checks_blob_sha256_and_hybrid_allows_transform(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            transformed = b"RIFF\x10\x00\x00\x00WEBPBBBB11112222"
            (db.parent / "assets.bin").write_bytes(transformed)
            _write_pack_manifest(db, asset_profile="raw")
            # Raw profile must reject valid WebP bytes whose SHA-256 differs from asset_id.
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

            # Hybrid transformed profile requires keep_color_questions.txt to exist.
            _write_pack_manifest(db, asset_profile="hybrid_gray_l15_86_p6_vp8l")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)
            (repo / "keep_color_questions.txt").write_text("", encoding="utf-8")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 0)

            # Allowlisted question must retain exact original SHA-256 bytes.
            (repo / "keep_color_questions.txt").write_text(
                "CS-2025-Q1  # keep original\n", encoding="utf-8"
            )
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)
            (db.parent / "assets.bin").write_bytes(WEBP_BYTES)
            _write_pack_manifest(db, asset_profile="hybrid_gray_l15_86_p6_vp8l")
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 0)

    def test_topic_count_derived_from_syllabus_yaml_without_56_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            m_path = repo / "manifest.json"
            manifest = json.loads(m_path.read_text(encoding="utf-8"))
            del manifest["counts"]["topics"]
            m_path.write_text(json.dumps(manifest), encoding="utf-8")
            # Neither syllabus.yaml nor counts.topics present -> must fail (no 56 fallback).
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

            (repo / "syllabus.yaml").write_text(
                'topics:\n  - { id: os.sched, domain: os, title: "Sched", weight: 100.0 }\n',
                encoding="utf-8",
            )
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 0)

    def test_detects_bad_repeat_of_and_unbalanced_card_tex(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            db, repo = _build_fixture(Path(td))
            conn = sqlite3.connect(db)
            conn.execute("PRAGMA ignore_check_constraints = ON")
            conn.execute("PRAGMA foreign_keys = OFF")
            conn.execute("UPDATE questions SET repeat_of = 'CS-2025-Q1'")
            conn.commit()
            conn.close()
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)

            conn = sqlite3.connect(db)
            conn.execute("UPDATE questions SET repeat_of = NULL")
            conn.execute(
                "INSERT INTO concept_cards (id, topic_id, card_category, title, ast_json) "
                "VALUES ('c1', 'os.sched', 'FORMULA_CLOZE', 'Bad TeX', ?)",
                (
                    json.dumps(
                        [
                            {
                                "t": "callout",
                                "style": "formula",
                                "blocks": [{"t": "display_math", "tex": r"\frac{a}{b"}],
                            }
                        ]
                    ),
                ),
            )
            conn.execute(
                "INSERT INTO search_fts (entity_type, entity_id, topic_id, title, body) "
                "VALUES ('CARD', 'c1', 'os.sched', 'Bad TeX', 'frac')"
            )
            conn.commit()
            conn.close()
            _write_pack_manifest(db)
            self.assertEqual(check_content.check(db, repo, min_fts_domains=1), 1)


if __name__ == "__main__":
    unittest.main()
