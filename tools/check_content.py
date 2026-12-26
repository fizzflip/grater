#!/usr/bin/env python3
"""Post-compile verification for out/content.db (T3).

Checks schema version, SQLite integrity/foreign keys/vacuum state, stray temp
files, pack_manifest.json parity + checksum, per-row parity against
content_repo/manifest.json, AST quality (no empty lists/ASTs), WebP/zstd asset
integrity, and FTS5 coverage across active domains. Uses stdlib sqlite3 only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXPECTED_SCHEMA_VER = 2
ZSTD_MAGIC = b"\x28\xb5\x2f\xfd"
FTS_DOMAIN_PROBES = (
    "probability",
    "eigenvalue",
    "boolean",
    "cache",
    "pointer",
    "sorting",
    "automata",
    "parser",
    "deadlock",
    "normalization",
    "tcp",
)


def fail(msg: str) -> None:
    print(f"FAIL: {msg}")


def check(db_path: Path, repo: Path, *, min_fts_domains: int = 11) -> int:
    if not db_path.is_file():
        fail(
            f"content.db not found: {db_path} (run `python3 tools/grater.py content` first)"
        )
        return 2

    manifest = json.loads((repo / "manifest.json").read_text(encoding="utf-8"))
    counts = manifest["counts"]
    manifest_by_id = {q["id"]: q for q in manifest["questions"]}
    pack_manifest_path = db_path.parent / "pack_manifest.json"
    errors: list[str] = []

    stray_tmps = sorted(p.name for p in db_path.parent.glob("*.tmp"))
    if stray_tmps:
        errors.append(f"stray temp files beside content.db: {stray_tmps}")

    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        integrity = conn.execute("PRAGMA integrity_check").fetchone()[0]
        if integrity != "ok":
            errors.append(f"PRAGMA integrity_check={integrity}")
        fk_errs = conn.execute("PRAGMA foreign_key_check").fetchall()
        if fk_errs:
            errors.append(
                f"PRAGMA foreign_key_check returned {len(fk_errs)} violations"
            )
        freelist = conn.execute("PRAGMA freelist_count").fetchone()[0]
        if freelist != 0:
            errors.append(f"PRAGMA freelist_count={freelist} (expected 0 after VACUUM)")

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

        expected_topics = counts.get("topics", 56)
        want = {
            "topics": expected_topics,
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
        if min_fts_domains >= 11 and got["topic_prereqs"] < 50:
            errors.append(f"topic_prereqs={got['topic_prereqs']} too few")

        tiers_db = dict(
            conn.execute(
                "SELECT answer_source, COUNT(*) FROM questions GROUP BY answer_source"
            )
        )
        if tiers_db != counts["tiers"]:
            errors.append(f"tiers mismatch: db={tiers_db} manifest={counts['tiers']}")

        # Asset offset table + companion assets.bin WebP / zstd header integrity
        assets_bin_path = db_path.parent / "assets.bin"
        if not assets_bin_path.is_file():
            errors.append(f"assets.bin not found beside content.db: {assets_bin_path}")
            assets_bin_bytes = 0
            assets_bin_sha = ""
        else:
            assets_bin_bytes = assets_bin_path.stat().st_size
            ah = hashlib.sha256()
            with assets_bin_path.open("rb") as af:
                for chunk in iter(lambda: af.read(1 << 20), b""):
                    ah.update(chunk)
            assets_bin_sha = ah.hexdigest()

        asset_ids: set[str] = set()
        asset_spans: list[tuple[int, int, str]] = []
        with (
            assets_bin_path.open("rb")
            if assets_bin_path.is_file()
            else open("/dev/null", "rb") as af
        ):
            for asset_id, mime, encoding, byte_offset, byte_len in conn.execute(
                "SELECT asset_id, mime_type, encoding, byte_offset, byte_len FROM assets ORDER BY byte_offset ASC"
            ):
                asset_ids.add(asset_id)
                if (
                    byte_offset < 0
                    or byte_len <= 0
                    or byte_offset + byte_len > assets_bin_bytes
                ):
                    errors.append(
                        f"asset {asset_id}: span ({byte_offset}, {byte_len}) out of bounds for assets.bin ({assets_bin_bytes})"
                    )
                    continue
                asset_spans.append((byte_offset, byte_offset + byte_len, asset_id))
                af.seek(byte_offset)
                head = af.read(min(12, byte_len))
                if encoding == "raw":
                    if mime == "image/webp" and (
                        len(head) < 12 or head[:4] != b"RIFF" or head[8:12] != b"WEBP"
                    ):
                        errors.append(
                            f"asset {asset_id}: invalid WebP header in assets.bin"
                        )
                elif encoding == "zstd":
                    if len(head) < 4 or head[:4] != ZSTD_MAGIC:
                        errors.append(
                            f"asset {asset_id}: invalid zstd magic header in assets.bin"
                        )
                else:
                    errors.append(f"asset {asset_id}: unexpected encoding {encoding}")

        prev_end = 0
        for start, end, aid in asset_spans:
            if start != prev_end:
                errors.append(
                    f"asset {aid}: gap/overlap in assets.bin (start={start}, prev_end={prev_end})"
                )
            prev_end = end
        if assets_bin_path.is_file() and prev_end != assets_bin_bytes:
            errors.append(
                f"assets.bin trailing bytes: spans cover {prev_end}, file is {assets_bin_bytes}"
            )

        # AST, answer JSON, crop order, and per-row manifest parity across all questions
        crop_refs = 0
        empty_list_items = 0
        expected_modes = {"MCQ": "mcq", "MSQ": "msq", "NAT": "nat"}
        for (
            qid,
            topic_id,
            q_type,
            marks,
            neg_marks,
            gradeable,
            source_label,
            year,
            deprecated_2027,
            answer_source,
            prompt_ast,
            answer_json,
            solution_ast,
        ) in conn.execute(
            """SELECT id, topic_id, q_type, marks, neg_marks, gradeable, source_label,
                      year, deprecated_2027, answer_source, prompt_ast, answer_json, solution_ast
               FROM questions"""
        ):
            mq = manifest_by_id.get(qid)
            if mq is None:
                errors.append(f"{qid}: missing from content_repo/manifest.json")
            else:
                if (
                    topic_id != mq["topic_id"]
                    or q_type != mq["q_type"]
                    or marks != mq["marks"]
                    or abs(neg_marks - mq["neg_marks"]) > 1e-9
                    or bool(gradeable) != mq["gradeable"]
                    or source_label != mq["source_label"]
                    or year != mq["year"]
                    or bool(deprecated_2027) != mq["deprecated_2027"]
                    or answer_source != mq["answer_source"]
                ):
                    errors.append(f"{qid}: row fields diverge from manifest.json")

            try:
                p_blocks = json.loads(prompt_ast)
                s_blocks = json.loads(solution_ast)
            except json.JSONDecodeError:
                errors.append(f"{qid}: invalid AST JSON")
                continue
            if (
                not isinstance(p_blocks, list)
                or not isinstance(s_blocks, list)
                or not p_blocks
                or not s_blocks
            ):
                errors.append(f"{qid}: prompt_ast or solution_ast is empty/non-list")
                continue

            row_crops: list[str] = []
            for block in p_blocks:
                if block.get("t") == "asset_image":
                    aid = block.get("asset_id")
                    row_crops.append(aid)
                    crop_refs += 1
                    if aid not in asset_ids:
                        errors.append(f"{qid}: unresolved crop {aid}")
            if mq is not None and row_crops != mq["crops"]:
                errors.append(f"{qid}: crop order mismatch vs manifest.json")

            for block in s_blocks:
                if block.get("t") == "bullet_list" and any(
                    len(item) == 0 for item in block.get("items", [])
                ):
                    empty_list_items += sum(
                        1 for item in block.get("items", []) if len(item) == 0
                    )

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
        if empty_list_items:
            errors.append(
                f"solution_ast contains {empty_list_items} empty bullet_list items"
            )
        if crop_refs != counts["assets_total"]:
            errors.append(
                f"crop refs: got {crop_refs}, expected {counts['assets_total']}"
            )

        # FTS5 domain coverage smoke test
        topic_domain = dict(conn.execute("SELECT id, domain FROM topics"))
        domains_hit: set[str] = set()
        for probe in FTS_DOMAIN_PROBES:
            for (tid,) in conn.execute(
                "SELECT DISTINCT topic_id FROM search_fts WHERE search_fts MATCH ?",
                (probe,),
            ):
                if tid in topic_domain:
                    domains_hit.add(topic_domain[tid])
        if len(domains_hit) < min_fts_domains:
            errors.append(
                f"FTS5 domain coverage too low: {len(domains_hit)} < {min_fts_domains} ({sorted(domains_hit)})"
            )
    finally:
        conn.close()

    if pack_manifest_path.is_file():
        pm = json.loads(pack_manifest_path.read_text(encoding="utf-8"))
        db_bytes = db_path.stat().st_size
        hasher = hashlib.sha256()
        with db_path.open("rb") as fh:
            for chunk in iter(lambda: fh.read(1 << 20), b""):
                hasher.update(chunk)
        db_sha = hasher.hexdigest()
        if pm.get("db_sha256") != db_sha:
            errors.append("pack_manifest.json db_sha256 mismatch")
        if pm.get("db_bytes") != db_bytes:
            errors.append(
                f"pack_manifest.json db_bytes={pm.get('db_bytes')} != {db_bytes}"
            )
        if pm.get("assets_bin_sha256") != assets_bin_sha:
            errors.append("pack_manifest.json assets_bin_sha256 mismatch")
        if pm.get("assets_bin_bytes") != assets_bin_bytes:
            errors.append(
                f"pack_manifest.json assets_bin_bytes={pm.get('assets_bin_bytes')} != {assets_bin_bytes}"
            )
        if pm.get("schema_ver") != EXPECTED_SCHEMA_VER:
            errors.append("pack_manifest.json schema_ver mismatch")
        for pm_key, db_key in (
            ("topics", "topics"),
            ("topic_prereqs", "topic_prereqs"),
            ("questions", "questions"),
            ("gradeable", "gradeable"),
            ("deprecated_2027", "deprecated_2027"),
            ("assets", "assets"),
            ("fts_rows", "fts"),
        ):
            if pm.get(pm_key) != got[db_key]:
                errors.append(
                    f"pack_manifest.json {pm_key}={pm.get(pm_key)} != db {got[db_key]}"
                )
    else:
        errors.append("pack_manifest.json missing")

    for k, v in got.items():
        print(f"{k}: {v}")
    print(f"crop_refs: {crop_refs}")
    print(f"fts_domains_hit: {len(domains_hit)}")
    print(f"empty_list_items: {empty_list_items}")
    if errors:
        for e in errors[:30]:
            fail(e)
        return 1
    print(
        f"OK: content.db ({db_path.stat().st_size / 1e6:.2f} MB) + assets.bin "
        f"({(db_path.parent / 'assets.bin').stat().st_size / 1e6:.2f} MB) verified"
    )
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--db", type=Path, default=ROOT / "out" / "content.db")
    ap.add_argument("--repo", type=Path, default=ROOT / "content_repo")
    ap.add_argument("--min-fts-domains", type=int, default=11)
    args = ap.parse_args()
    return check(args.db, args.repo, min_fts_domains=args.min_fts_domains)


if __name__ == "__main__":
    raise SystemExit(main())
