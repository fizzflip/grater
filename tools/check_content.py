#!/usr/bin/env python3
"""Post-compile verification for out/content.db (T3).

Checks schema version, manifest parity, SQL constraints, AST/answer JSON,
WebP asset SHA-256 integrity, FTS5 index and pack_manifest.json checksum.
Uses stdlib sqlite3 only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXPECTED_SCHEMA_VER = 1


def fail(msg: str) -> None:
    print(f"FAIL: {msg}")


def check(db_path: Path, repo: Path) -> int:
    if not db_path.is_file():
        fail(
            f"content.db not found: {db_path} (run `python3 tools/grater.py content` first)"
        )
        return 2

    manifest = json.loads((repo / "manifest.json").read_text(encoding="utf-8"))
    counts = manifest["counts"]
    pack_manifest_path = db_path.parent / "pack_manifest.json"
    errors: list[str] = []

    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        row = conn.execute(
            "SELECT pack_id, schema_ver, content_ver, built_at_ms FROM pack_meta"
        ).fetchone()
        if row is None:
            errors.append("pack_meta is empty")
        elif row[1] != EXPECTED_SCHEMA_VER:
            errors.append(
                f"pack_meta.schema_ver={row[1]}, expected {EXPECTED_SCHEMA_VER}"
            )

        queries = {
            "topics": "SELECT COUNT(*) FROM topics",
            "topic_prereqs": "SELECT COUNT(*) FROM topic_prereqs",
            "questions": "SELECT COUNT(*) FROM questions",
            "gradeable": "SELECT COUNT(*) FROM questions WHERE gradeable = 1",
            "deprecated_2027": "SELECT COUNT(*) FROM questions WHERE deprecated_2027 = 1",
            "assets": "SELECT COUNT(*) FROM assets",
            "fts": "SELECT COUNT(*) FROM search_fts",
            "positive_neg_marks": "SELECT COUNT(*) FROM questions WHERE neg_marks > 0",
            "gradeable_invariants_bad": """SELECT COUNT(*) FROM questions WHERE gradeable = 1 AND NOT (
                q_type IN ('MCQ','MSQ','NAT') AND marks IN (1,2)
                AND answer_json IS NOT NULL AND answer_source = 'OFFICIAL'
                AND deprecated_2027 = 0)""",
        }
        got = {k: conn.execute(sql).fetchone()[0] for k, sql in queries.items()}

        want = {
            "topics": 56,
            "questions": counts["questions"],
            "gradeable": counts["gradeable"],
            "deprecated_2027": counts["deprecated_2027"],
            "assets": counts["assets_unique"],
            "fts": counts["questions"],
            "positive_neg_marks": 0,
            "gradeable_invariants_bad": 0,
        }
        for k, expected in want.items():
            if got[k] != expected:
                errors.append(f"{k}: got {got[k]}, expected {expected}")
        if got["topic_prereqs"] < 50:
            errors.append(f"topic_prereqs={got['topic_prereqs']} too few")

        # Tier parity
        tiers_db = dict(
            conn.execute(
                "SELECT answer_source, COUNT(*) FROM questions GROUP BY answer_source"
            )
        )
        if tiers_db != counts["tiers"]:
            errors.append(f"tiers mismatch: db={tiers_db} manifest={counts['tiers']}")

        # Asset SHA-256 + WebP integrity
        asset_ids: set[str] = set()
        for asset_id, mime, encoding, data in conn.execute(
            "SELECT asset_id, mime_type, encoding, data FROM assets"
        ):
            asset_ids.add(asset_id)
            if mime != "image/webp" or encoding != "raw":
                errors.append(f"asset {asset_id}: unexpected {mime}/{encoding}")
            if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"WEBP":
                errors.append(f"asset {asset_id}: invalid WebP header")
            elif hashlib.sha256(data).hexdigest() != asset_id:
                errors.append(f"asset {asset_id}: SHA-256 mismatch")

        # AST, answer JSON, and crop references across all questions
        crop_refs = 0
        expected_modes = {"MCQ": "mcq", "MSQ": "msq", "NAT": "nat"}
        for (
            qid,
            q_type,
            gradeable,
            prompt_ast,
            answer_json,
            solution_ast,
        ) in conn.execute(
            "SELECT id, q_type, gradeable, prompt_ast, answer_json, solution_ast FROM questions"
        ):
            try:
                p_blocks = json.loads(prompt_ast)
                s_blocks = json.loads(solution_ast)
            except json.JSONDecodeError:
                errors.append(f"{qid}: invalid AST JSON")
                continue
            if not isinstance(p_blocks, list) or not isinstance(s_blocks, list):
                errors.append(f"{qid}: AST is not a list")
            for block in p_blocks:
                if block.get("t") == "asset_image":
                    crop_refs += 1
                    if block.get("asset_id") not in asset_ids:
                        errors.append(f"{qid}: unresolved crop {block.get('asset_id')}")
            if gradeable:
                if not answer_json:
                    errors.append(f"{qid}: gradeable with NULL answer_json")
                else:
                    try:
                        spec = json.loads(answer_json)
                    except json.JSONDecodeError:
                        errors.append(f"{qid}: invalid answer_json")
                    else:
                        if spec.get("mode") != expected_modes.get(q_type):
                            errors.append(
                                f"{qid}: answer mode {spec.get('mode')} != {q_type}"
                            )
        if crop_refs != counts["assets_total"]:
            errors.append(
                f"crop refs: got {crop_refs}, expected {counts['assets_total']}"
            )

        # FTS5 smoke test
        hits = conn.execute(
            "SELECT COUNT(*) FROM search_fts WHERE search_fts MATCH 'scheduling'"
        ).fetchone()[0]
        if hits == 0:
            errors.append("FTS5 smoke query returned no hits for 'scheduling'")
    finally:
        conn.close()

    if pack_manifest_path.is_file():
        pm = json.loads(pack_manifest_path.read_text(encoding="utf-8"))
        db_sha = hashlib.sha256(db_path.read_bytes()).hexdigest()
        if pm.get("db_sha256") != db_sha:
            errors.append("pack_manifest.json db_sha256 mismatch")
        if pm.get("schema_ver") != EXPECTED_SCHEMA_VER:
            errors.append("pack_manifest.json schema_ver mismatch")
    else:
        errors.append("pack_manifest.json missing")

    for k, v in got.items():
        print(f"{k}: {v}")
    print(f"crop_refs: {crop_refs}")
    if errors:
        for e in errors[:30]:
            fail(e)
        return 1
    print(
        "OK: content.db schema, counts, AST, answers, WebP assets, FTS5 and checksum verified"
    )
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--db", type=Path, default=ROOT / "out" / "content.db")
    ap.add_argument("--repo", type=Path, default=ROOT / "content_repo")
    args = ap.parse_args()
    return check(args.db, args.repo)


if __name__ == "__main__":
    raise SystemExit(main())
