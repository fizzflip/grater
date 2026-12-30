#!/usr/bin/env python3
"""Post-compile verification for out/content.db (T3).

Checks schema version, SQLite integrity/foreign keys/vacuum state, stray temp
files, pack_manifest.json parity + checksum, per-row parity against
content_repo/manifest.json, AST quality (no empty lists/ASTs), WebP/zstd asset
integrity (per-blob SHA-256 for raw profiles; whole-pack SHA-256, RIFF/WEBP
magic, and keep_color_questions.txt SHA-256 allowlist for transformed profiles),
and FTS5 coverage across active domains. Uses stdlib sqlite3 only.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import re
import sqlite3
from pathlib import Path

from _common import sha256_file_with_size

ROOT = Path(__file__).resolve().parent.parent
EXPECTED_SCHEMA_VER = 4
ZSTD_MAGIC = b"\x28\xb5\x2f\xfd"
_CHUNK_SIZE = 1 << 20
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


def _hash_span(af, offset: int, length: int) -> str:
    af.seek(offset)
    h = hashlib.sha256()
    remaining = length
    while remaining > 0:
        chunk = af.read(min(_CHUNK_SIZE, remaining))
        if not chunk:
            break
        h.update(chunk)
        remaining -= len(chunk)
    return h.hexdigest()


def _expected_topic_and_prereq_counts(
    repo: Path, counts: dict[str, object]
) -> tuple[int | None, int | None]:
    syllabus_yaml = repo / "syllabus.yaml"
    if syllabus_yaml.is_file():
        text = syllabus_yaml.read_text(encoding="utf-8")
        # Support both flow-style `- { id: ... }` and block-style `- id: ...` YAML entries.
        topic_count = len(re.findall(r"^\s*-\s*(?:\{\s*)?id\s*:", text, re.MULTILINE))
        prereq_count = 0
        for m in re.finditer(r"prereqs:\s*\[([^\]]*)\]", text):
            prereq_count += len([p.strip() for p in m.group(1).split(",") if p.strip()])
        return topic_count, prereq_count
    raw = counts.get("topics")
    return (raw if isinstance(raw, int) else None), None


def _walk_ast_blocks(blocks: list[object]):
    for blk in blocks:
        if not isinstance(blk, dict):
            continue
        yield blk
        if blk.get("t") == "callout":
            inner = blk.get("blocks")
            if isinstance(inner, list):
                yield from _walk_ast_blocks(inner)


def _balanced_tex_braces(tex: str) -> bool:
    depth = 0
    escaped = False
    for ch in tex:
        if escaped:
            escaped = False
            continue
        if ch == "\\":
            escaped = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth < 0:
                return False
    return depth == 0


def _expected_card_ids(repo: Path) -> set[str] | None:
    cards_dir = repo / "cards"
    if not cards_dir.is_dir():
        return set()
    yaml_files = sorted(
        p for p in cards_dir.iterdir() if p.is_file() and p.suffix in (".yaml", ".yml")
    )
    if not yaml_files:
        return set()
    try:
        import yaml  # type: ignore[import-untyped]
    except ImportError:
        return None
    ids: set[str] = set()
    for p in yaml_files:
        data = yaml.safe_load(p.read_text(encoding="utf-8")) or {}
        for card in data.get("cards") or []:
            cid = str(card.get("id") or "").strip()
            if cid:
                ids.add(cid)
    return ids


def _load_keep_color_asset_ids(
    keep_color_path: Path,
    manifest_by_id: dict[str, dict],
    errors: list[str],
) -> set[str]:
    keep_ids: set[str] = set()
    for line in keep_color_path.read_text(encoding="utf-8").splitlines():
        qid = line.split("#", 1)[0].strip()
        if not qid:
            continue
        mq = manifest_by_id.get(qid)
        if mq is None:
            errors.append(
                f"keep_color_questions.txt references unknown question: {qid}"
            )
            continue
        keep_ids.update(mq["crops"])
    return keep_ids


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

    pm: dict[str, object] | None = None
    asset_profile: str | None = None
    if pack_manifest_path.is_file():
        try:
            parsed_pm = json.loads(pack_manifest_path.read_text(encoding="utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            errors.append(f"corrupt pack_manifest.json: {exc}")
        else:
            if not isinstance(parsed_pm, dict):
                errors.append("corrupt pack_manifest.json: expected JSON object")
            else:
                pm = parsed_pm
                raw_profile = pm.get("asset_profile")
                if raw_profile is None or raw_profile == "":
                    asset_profile = "raw"
                elif isinstance(raw_profile, str):
                    asset_profile = raw_profile
                else:
                    errors.append(
                        f"pack_manifest.json asset_profile must be a string, got {type(raw_profile).__name__}"
                    )
    else:
        errors.append("pack_manifest.json missing")

    is_raw_profile = asset_profile == "raw"
    is_transformed_profile = isinstance(
        asset_profile, str
    ) and asset_profile.startswith(("hybrid_gray_", "gray_"))
    if asset_profile is not None and not is_raw_profile and not is_transformed_profile:
        errors.append(f"unrecognized asset_profile: {asset_profile!r}")

    keep_color_path = repo / "keep_color_questions.txt"
    keep_color_asset_ids: set[str] = set()
    if isinstance(asset_profile, str) and asset_profile.startswith("hybrid_"):
        if not keep_color_path.is_file():
            errors.append(
                f"keep_color_questions.txt missing for hybrid asset_profile {asset_profile!r}"
            )
        else:
            keep_color_asset_ids = _load_keep_color_asset_ids(
                keep_color_path, manifest_by_id, errors
            )

    stray_tmps = sorted(p.name for p in db_path.parent.glob("*.tmp"))
    if stray_tmps:
        errors.append(f"stray temp files beside content.db: {stray_tmps}")

    db_uri = f"{db_path.resolve().as_uri()}?mode=ro"
    conn = sqlite3.connect(db_uri, uri=True)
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
            "concept_cards": "SELECT COUNT(*) FROM concept_cards",
            "questions": "SELECT COUNT(*) FROM questions",
            "gradeable": "SELECT COUNT(*) FROM questions WHERE gradeable = 1",
            "deprecated_2027": "SELECT COUNT(*) FROM questions WHERE deprecated_2027 = 1",
            "assets": "SELECT COUNT(*) FROM assets",
            "fts": "SELECT COUNT(*) FROM search_fts",
            "fts_cards": "SELECT COUNT(*) FROM search_fts WHERE entity_type = 'CARD'",
            "positive_neg_marks": "SELECT COUNT(*) FROM questions WHERE neg_marks > 0",
            "gradeable_invariants_bad": """SELECT COUNT(*) FROM questions WHERE gradeable = 1 AND NOT (
                q_type IN ('MCQ','MSQ','NAT') AND marks IN (1,2)
                AND answer_json IS NOT NULL AND answer_source = 'OFFICIAL'
                AND deprecated_2027 = 0)""",
        }
        got = {k: conn.execute(sql).fetchone()[0] for k, sql in queries.items()}

        expected_topics, expected_prereqs = _expected_topic_and_prereq_counts(
            repo, counts
        )
        if expected_topics is None:
            errors.append(
                "cannot determine expected topic count: missing syllabus.yaml and manifest counts.topics"
            )
        expected_cards = _expected_card_ids(repo)
        want: dict[str, int] = {
            "questions": counts["questions"],
            "gradeable": counts["gradeable"],
            "deprecated_2027": counts["deprecated_2027"],
            "assets": counts["assets_unique"],
            "fts": counts["questions"] + got["concept_cards"],
            "fts_cards": got["concept_cards"],
            "positive_neg_marks": 0,
            "gradeable_invariants_bad": 0,
        }
        if expected_cards is not None:
            want["concept_cards"] = len(expected_cards)
        if expected_topics is not None:
            want["topics"] = expected_topics
        for k, expected in want.items():
            if got[k] != expected:
                errors.append(f"{k}: got {got[k]}, expected {expected}")
        if expected_prereqs is not None and got["topic_prereqs"] < expected_prereqs:
            errors.append(
                f"topic_prereqs={got['topic_prereqs']} < syllabus.yaml declared {expected_prereqs}"
            )

        tiers_db = dict(
            conn.execute(
                "SELECT answer_source, COUNT(*) FROM questions GROUP BY answer_source"
            )
        )
        if tiers_db != counts["tiers"]:
            errors.append(f"tiers mismatch: db={tiers_db} manifest={counts['tiers']}")

        # Asset offset table + companion assets.bin WebP / zstd header integrity
        assets_bin_path = db_path.parent / "assets.bin"
        has_assets_bin = assets_bin_path.is_file()
        if not has_assets_bin:
            errors.append(f"assets.bin not found beside content.db: {assets_bin_path}")
            assets_bin_bytes = 0
            assets_bin_sha = ""
        else:
            assets_bin_bytes, assets_bin_sha = sha256_file_with_size(assets_bin_path)

        asset_ids: set[str] = set()
        asset_spans: list[tuple[int, int, str]] = []
        with (
            assets_bin_path.open("rb")
            if has_assets_bin
            else contextlib.nullcontext(None)
        ) as af:
            for asset_id, mime, encoding, byte_offset, byte_len in conn.execute(
                "SELECT asset_id, mime_type, encoding, byte_offset, byte_len FROM assets ORDER BY byte_offset ASC"
            ):
                asset_ids.add(asset_id)
                if (
                    af is None
                    or byte_offset < 0
                    or byte_len <= 0
                    or byte_offset + byte_len > assets_bin_bytes
                ):
                    if has_assets_bin:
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
                    elif is_raw_profile or asset_id in keep_color_asset_ids:
                        actual_sha = _hash_span(af, byte_offset, byte_len)
                        if actual_sha != asset_id:
                            label = (
                                "allowlisted color asset"
                                if asset_id in keep_color_asset_ids
                                else "raw asset"
                            )
                            errors.append(
                                f"{label} {asset_id}: SHA-256 mismatch (got {actual_sha})"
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
        if has_assets_bin and prev_end != assets_bin_bytes:
            errors.append(
                f"assets.bin trailing bytes: spans cover {prev_end}, file is {assets_bin_bytes}"
            )
        if has_assets_bin and keep_color_asset_ids:
            missing_keep = sorted(keep_color_asset_ids - asset_ids)
            if missing_keep:
                errors.append(
                    f"keep_color_questions.txt assets missing from DB: {missing_keep[:5]}"
                )

        # Validate concept_cards rows, categories, AST shape, and balanced TeX braces.
        db_card_ids: set[str] = set()
        for cid, cat, ast_raw in conn.execute(
            "SELECT id, card_category, ast_json FROM concept_cards"
        ):
            db_card_ids.add(cid)
            if cat not in ("CONCEPT", "FORMULA_CLOZE", "TRAP"):
                errors.append(f"concept_card {cid}: invalid category {cat!r}")
            try:
                c_blocks = json.loads(ast_raw)
            except json.JSONDecodeError:
                errors.append(f"concept_card {cid}: invalid ast_json")
                continue
            if not isinstance(c_blocks, list) or not c_blocks:
                errors.append(f"concept_card {cid}: empty or non-list ast_json")
                continue
            for blk in _walk_ast_blocks(c_blocks):
                if blk.get("t") == "display_math":
                    tex = blk.get("tex", "")
                    if not _balanced_tex_braces(tex):
                        errors.append(
                            f"concept_card {cid}: unbalanced TeX braces in {tex!r}"
                        )
        if expected_cards is not None and db_card_ids != expected_cards:
            errors.append(
                f"concept_cards IDs diverge from cards/*.yaml: db={len(db_card_ids)} yaml={len(expected_cards)}"
            )

        # AST, answer JSON, crop order, repeat_of, and per-row manifest parity across all questions
        all_qids = {row[0] for row in conn.execute("SELECT id FROM questions")}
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
            search_title,
            year,
            deprecated_2027,
            answer_source,
            repeat_of,
            prompt_ast,
            answer_json,
            solution_ast,
        ) in conn.execute(
            """SELECT id, topic_id, q_type, marks, neg_marks, gradeable, source_label,
                      search_title, year, deprecated_2027, answer_source, repeat_of,
                      prompt_ast, answer_json, solution_ast
               FROM questions"""
        ):
            if repeat_of is not None:
                if repeat_of == qid:
                    errors.append(f"{qid}: repeat_of references itself")
                elif repeat_of not in all_qids:
                    errors.append(f"{qid}: dangling repeat_of target {repeat_of}")
            if not str(search_title).strip():
                errors.append(f"{qid}: empty search_title")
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
                    or repeat_of != mq.get("repeat_of")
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
            for block in _walk_ast_blocks(p_blocks):
                if block.get("t") == "asset_image":
                    aid = block.get("asset_id")
                    row_crops.append(aid)
                    crop_refs += 1
                    if aid not in asset_ids:
                        errors.append(f"{qid}: unresolved crop {aid}")
            if mq is not None and row_crops != mq["crops"]:
                errors.append(f"{qid}: crop order mismatch vs manifest.json")

            for block in _walk_ast_blocks(s_blocks):
                if block.get("t") == "bullet_list":
                    empty_list_items += sum(
                        1 for item in block.get("items", []) if not item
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

        ocr_fts_path = repo / "ocr_fts_tokens.json"
        if ocr_fts_path.is_file():
            ocr_payload = json.loads(ocr_fts_path.read_text(encoding="utf-8"))
            if ocr_payload.get("schema_ver") != 1 or not isinstance(
                ocr_payload.get("tokens_by_question"), dict
            ):
                errors.append("ocr_fts_tokens.json: invalid schema_ver or payload")
            else:
                fts_q_body = dict(
                    conn.execute(
                        "SELECT entity_id, body FROM search_fts WHERE entity_type = 'QUESTION'"
                    )
                )
                for oqid, otext in ocr_payload["tokens_by_question"].items():
                    if oqid not in all_qids:
                        errors.append(
                            f"ocr_fts_tokens.json: unknown question id {oqid}"
                        )
                        continue
                    body_val = fts_q_body.get(oqid, "")
                    if otext and not (
                        body_val == otext or body_val.endswith(f"\n{otext}")
                    ):
                        errors.append(
                            f"ocr_fts_tokens.json: missing OCR FTS suffix for {oqid}"
                        )
    finally:
        conn.close()

    db_bytes, db_sha = sha256_file_with_size(db_path)
    if pm is not None:
        if pm.get("db_sha256") != db_sha:
            errors.append("pack_manifest.json db_sha256 mismatch")
        if pm.get("db_bytes") != db_bytes:
            errors.append(
                f"pack_manifest.json db_bytes={pm.get('db_bytes')} != {db_bytes}"
            )
        if has_assets_bin:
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
            ("concept_cards", "concept_cards"),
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

    for k, v in got.items():
        print(f"{k}: {v}")
    print(f"crop_refs: {crop_refs}")
    print(f"fts_domains_hit: {len(domains_hit)}")
    print(f"empty_list_items: {empty_list_items}")
    if errors:
        for e in errors[:30]:
            fail(e)
        if len(errors) > 30:
            fail(f"... and {len(errors) - 30} more errors")
        return 1
    print(
        f"OK: content.db ({db_bytes / 1e6:.2f} MB) + assets.bin "
        f"({assets_bin_bytes / 1e6:.2f} MB) verified"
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
