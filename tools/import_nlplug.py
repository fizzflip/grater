#!/usr/bin/env python3
"""Build-time importer: gate-pyq/ -> content_repo/questions/*.md + manifest.json.

T2 implementation. No network calls, no LLM, no PDF parsing. Requires PyYAML.
The read-only upstream fixture in gate-pyq/ is never modified.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
from dataclasses import dataclass, field
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent

GRADEABLE_TYPES = {"MCQ", "MSQ", "NAT"}
TIERS = ("OFFICIAL", "DERIVED", "DISCREPANCY", "EXCLUDED")


@dataclass
class UpstreamQuestion:
    """Subset of fields in gate-pyq/data/questions.json needed by grater."""

    question_id: str
    paper_id: str
    source_question_number: str
    subject: str
    question_text: str
    question_type: str
    marks: int | None
    solution: str
    derived_answer: str | None = None
    official_answer: str | None = None
    verification_status: str = "pending"
    discrepancy_ids: list[str] = field(default_factory=list)
    source_url: str | None = None
    key_url: str | None = None
    question_title: str | None = None


@dataclass
class AnswerTier:
    """Grading provenance tier recorded on each compiled question."""

    OFFICIAL = "OFFICIAL"  # official_answer + official_key_matched, non-MTA, non-disputed, in syllabus
    DERIVED = "DERIVED"  # derived answer only
    DISCREPANCY = "DISCREPANCY"  # catalogued key/solution conflict; never graded
    EXCLUDED = "EXCLUDED"  # out of GATE 2027 syllabus


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def load_upstream(path: Path) -> list[UpstreamQuestion]:
    raw = load_json(path)
    if not isinstance(raw, list):
        raise TypeError(f"expected a JSON list in {path}")
    return [
        UpstreamQuestion(
            **{
                k: v
                for k, v in row.items()
                if k in UpstreamQuestion.__dataclass_fields__
            }
        )
        for row in raw
    ]


def is_mta(raw: str | None) -> bool:
    """Return True for empty / marks-to-all official keys (not gradeable)."""
    if raw is None:
        return True
    s = raw.strip().upper()
    return s == "" or s in {"MTA", "MARKS TO ALL"}


def parse_official_answer(q_type: str, raw: str | None) -> dict | None:
    """Python mirror of gate_domain::parse_official_answer for manifest emission.

    gate_pack re-validates via the Rust implementation; this gives T2 an
    early deterministic check and produces the AnswerSpec JSON shape.
    """
    if raw is None or is_mta(raw) or q_type not in GRADEABLE_TYPES:
        return None
    s = raw.strip().upper()
    if q_type == "MCQ":
        alts = set()
        for part in s.split(" OR "):
            letter = part.strip()
            if letter not in {"A", "B", "C", "D"}:
                return None
            alts.add("ABCD".index(letter))
        return {"mode": "mcq", "alternatives": sorted(alts)}
    if q_type == "MSQ":
        alts = set()
        for part in s.split(" OR "):
            mask = 0
            for tok in re.split(r"[,;\s]+", part):
                if not tok:
                    continue
                if tok not in {"A", "B", "C", "D"}:
                    return None
                mask |= 1 << ("ABCD".index(tok))
            if mask == 0:
                return None
            alts.add(mask)
        return {"mode": "msq", "alternatives": sorted(alts)} if alts else None
    # NAT
    num = r"-?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?"
    ranges = []
    for part in s.split(" OR "):
        part = part.strip()
        m = re.fullmatch(rf"({num})\s*:\s*({num})", part)
        if not m:
            m = re.fullmatch(rf"({num})\s*to\s*({num})", part, re.IGNORECASE)
        if m:
            lo, hi = float(m.group(1)), float(m.group(2))
        else:
            try:
                lo = hi = float(part)
            except ValueError:
                return None
        if not (math.isfinite(lo) and math.isfinite(hi)) or lo > hi:
            return None
        ranges.append([lo, hi])
    return {"mode": "nat", "ranges": ranges} if ranges else None


def compute_deprecated(
    q: UpstreamQuestion, true_subject: str, slug: str, syllabus: dict
) -> bool:
    qid = q.question_id
    # questions.json overwrites `subject` with "excluded" for all 13-other-topics
    # rows; the true subject comes from topics.json[subject]["assign"].
    in_topic_exclusion = slug in syllabus.get("not_listed", {}).get(true_subject, {})
    q_notes = syllabus.get("questions", {})
    in_q_exclusion = qid in set(q_notes.get("not_listed", []))
    in_q_listed = qid in set(q_notes.get("listed", []))
    return (in_topic_exclusion or in_q_exclusion) and not in_q_listed


def classify_tier(q: UpstreamQuestion, *, deprecated: bool, answer: dict | None) -> str:
    if deprecated:
        return AnswerTier.EXCLUDED
    if q.discrepancy_ids or q.verification_status == "discrepancy_open":
        return AnswerTier.DISCREPANCY
    if (
        q.official_answer is not None
        and not is_mta(q.official_answer)
        and q.verification_status == "official_key_matched"
        and answer is not None
    ):
        return AnswerTier.OFFICIAL
    return AnswerTier.DERIVED


def _question_sort_key(qid: str) -> tuple[int, int, int, str]:
    m = re.match(r"^CS-(\d{4})(?:-S(\d+))?-Q(\d+)$", qid)
    if not m:
        return (0, 0, 0, qid)
    return (int(m.group(1)), int(m.group(2) or 0), int(m.group(3)), qid)


def load_repeat_map(path: Path) -> dict[str, str]:
    """Map the later question of each source-reviewed repeat pair to the earlier one."""
    data = load_json(path)
    out: dict[str, str] = {}
    for pair in data.get("pairs", []):
        if pair.get("status") != "reviewed":
            continue
        a, b = pair.get("a"), pair.get("b")
        if not a or not b:
            continue
        earlier, later = sorted((a, b), key=_question_sort_key)
        if later in out and out[later] != earlier:
            raise ValueError(
                f"duplicate repeat_of target {later}: {out[later]} vs {earlier}"
            )
        out[later] = earlier
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--gate-pyq", type=Path, default=ROOT / "gate-pyq")
    ap.add_argument(
        "--repo",
        type=Path,
        default=ROOT / "content_repo",
        help="input schema YAML directory",
    )
    ap.add_argument(
        "--out",
        type=Path,
        default=ROOT / "content_repo",
        help="output directory for questions/ + manifest.json",
    )
    ap.add_argument("--year-min", type=int, default=1991)
    ap.add_argument("--official-only", action="store_true")
    ap.add_argument(
        "--skip-corpus-assertions",
        action="store_true",
        help="skip hard-coded 3406/165/1505 full-corpus count checks (for synthetic fixtures)",
    )
    args = ap.parse_args()

    data_dir = args.gate_pyq / "data"
    questions_path = data_dir / "questions.json"
    topics_path = data_dir / "topics.json"
    syllabus_path = data_dir / "syllabus.json"
    repeats_path = data_dir / "repeats.json"
    crop_manifest_path = args.gate_pyq / "site-assets" / "q" / "manifest.json"

    for p in (questions_path, topics_path, syllabus_path, crop_manifest_path):
        if not p.is_file():
            ap.error(f"upstream file not found: {p}")

    rows = load_upstream(questions_path)
    topics = load_json(topics_path)
    syllabus = load_json(syllabus_path)
    crop_manifest = load_json(crop_manifest_path)
    repeat_map = load_repeat_map(repeats_path) if repeats_path.is_file() else {}

    aliases_doc = yaml.safe_load(
        (args.repo / "topic_aliases.yaml").read_text(encoding="utf-8")
    )
    subject_defaults: dict[str, str] = aliases_doc["subject_defaults"]
    topic_overrides: dict[str, str] = aliases_doc["topic_overrides"]

    syllabus_doc = yaml.safe_load(
        (args.repo / "syllabus.yaml").read_text(encoding="utf-8")
    )
    valid_node_ids = {t["id"] for t in syllabus_doc["topics"]}

    # Assign map: subject -> {question_id: slug}
    assign: dict[str, str] = {}
    for subject, entry in topics.items():
        for qid, slug in entry.get("assign", {}).items():
            assign[qid] = f"{subject}/{slug}"

    out_questions = args.out / "questions"
    full_corpus = (
        not args.official_only
        and args.year_min == 1991
        and not args.skip_corpus_assertions
    )

    assets: dict[str, dict] = {}
    manifest_questions: list[dict] = []
    rendered_md: list[tuple[str, str]] = []
    tier_counts: dict[str, int] = {t: 0 for t in TIERS}
    unresolved_aliases: set[str] = set()
    deprecated_count = 0
    gradeable_count = 0
    written = 0

    for q in rows:
        year = int(q.paper_id.split("-")[1])
        if year < args.year_min:
            continue
        subj_slug = assign.get(q.question_id)
        if subj_slug is None:
            unresolved_aliases.add(f"{q.subject}/(no assign)")
            true_subject, slug = q.subject, "other"
            topic_id = subject_defaults.get(q.subject, "em.lin_alg")
        else:
            true_subject, slug = subj_slug.split("/", 1)
            topic_id = topic_overrides.get(subj_slug)
            if topic_id is None:
                unresolved_aliases.add(subj_slug)
                topic_id = subject_defaults.get(true_subject, "em.lin_alg")
        if topic_id not in valid_node_ids:
            raise ValueError(
                f"{q.question_id}: alias target {topic_id} not in syllabus DAG"
            )

        deprecated = compute_deprecated(q, true_subject, slug, syllabus)
        answer = parse_official_answer(q.question_type, q.official_answer)
        if (
            answer is None
            and q.official_answer is not None
            and not is_mta(q.official_answer)
        ):
            raise ValueError(
                f"{q.question_id}: official key {q.official_answer!r} failed parser"
            )
        tier = classify_tier(q, deprecated=deprecated, answer=answer)
        if args.official_only and tier != AnswerTier.OFFICIAL:
            continue

        gradeable = (
            tier == AnswerTier.OFFICIAL
            and not deprecated
            and q.question_type in GRADEABLE_TYPES
            and q.marks in (1, 2)
            and answer is not None
        )
        neg_marks = (
            (-1.0 / 3.0 if q.marks == 1 else -2.0 / 3.0)
            if (gradeable and q.question_type == "MCQ")
            else 0.0
        )
        expected_secs = 165 if (q.marks is not None and q.marks >= 2) else 90

        # Crop assets in deterministic manifest order, deduped by SHA-256 of file bytes.
        # Upstream `crop_sha256` is NOT the WebP byte hash, so compute it ourselves.
        crops: list[str] = []
        for crop in crop_manifest.get(q.question_id, []):
            filename = crop["file"]
            img_path = args.gate_pyq / "site-assets" / "q" / filename
            if not img_path.is_file():
                raise FileNotFoundError(f"missing crop image: {img_path}")
            digest = sha256_file(img_path)
            if digest not in assets:
                assets[digest] = {
                    "file": filename,
                    "mime_type": "image/webp",
                    "encoding": "raw",
                    "bytes": img_path.stat().st_size,
                }
            crops.append(digest)

        source_label = f"GATE {q.paper_id} Q{q.source_question_number}"
        search_title = (q.question_title or "").strip() or source_label
        repeat_of = repeat_map.get(q.question_id)

        record = {
            "id": q.question_id,
            "topic_id": topic_id,
            "q_type": q.question_type,
            "marks": q.marks,
            "neg_marks": neg_marks,
            "expected_secs": expected_secs,
            "difficulty": 3,
            "gradeable": gradeable,
            "source_label": source_label,
            "year": year,
            "deprecated_2027": deprecated,
            "answer_source": tier,
            "discrepancy_ids": q.discrepancy_ids,
            "answer_raw": q.official_answer,
            "answer": answer,
            "derived_answer": q.derived_answer,
            "crops": crops,
            "repeat_of": repeat_of,
            "search_title": search_title,
            "md_path": f"questions/{q.question_id}.md",
        }
        manifest_questions.append(record)
        tier_counts[tier] += 1
        deprecated_count += int(deprecated)
        gradeable_count += int(gradeable)

        frontmatter = {
            "id": q.question_id,
            "topic_id": topic_id,
            "q_type": q.question_type,
            "marks": q.marks,
            "neg_marks": neg_marks,
            "expected_secs": expected_secs,
            "difficulty": 3,
            "gradeable": gradeable,
            "source_label": source_label,
            "year": year,
            "deprecated_2027": deprecated,
            "answer_source": tier,
            "discrepancy_ids": q.discrepancy_ids,
            "answer_raw": q.official_answer,
            "answer": answer,
            "crops": crops,
        }
        if repeat_of:
            frontmatter["repeat_of"] = repeat_of
        fm = yaml.safe_dump(frontmatter, sort_keys=False, allow_unicode=True).strip()
        md = (
            f"---\n{fm}\n---\n\n"
            f"### Prompt\n\n{q.question_text.strip()}\n\n"
            f"### Solution\n\n{q.solution.strip()}\n"
        )
        rendered_md.append((q.question_id, md))
        written += 1

    # Deterministic checks BEFORE mutating output directory or writing manifest.
    if unresolved_aliases:
        raise RuntimeError(
            f"Unmapped subject/slug aliases ({len(unresolved_aliases)}): {sorted(unresolved_aliases)[:20]}"
        )
    if full_corpus:
        if written != len(rows):
            raise RuntimeError(f"Expected {len(rows)} questions, wrote {written}")
        if deprecated_count != 165:
            raise RuntimeError(
                f"Expected 165 syllabus exclusions, got {deprecated_count}"
            )
        if tier_counts[AnswerTier.OFFICIAL] != 1505:
            raise RuntimeError(
                f"Expected 1505 OFFICIAL, got {tier_counts[AnswerTier.OFFICIAL]}"
            )
    else:
        print("Filtered run: full-corpus count assertions skipped")

    manifest = {
        "schema_ver": 1,
        "source": {
            "questions_sha256": sha256_file(questions_path),
            "syllabus_sha256": sha256_file(syllabus_path),
            "topics_sha256": sha256_file(topics_path),
            "crop_manifest_sha256": sha256_file(crop_manifest_path),
            "repeats_sha256": sha256_file(repeats_path)
            if repeats_path.is_file()
            else None,
            "syllabus_yaml_sha256": sha256_file(args.repo / "syllabus.yaml"),
            "topic_aliases_sha256": sha256_file(args.repo / "topic_aliases.yaml"),
        },
        "counts": {
            "questions": written,
            "tiers": tier_counts,
            "deprecated_2027": deprecated_count,
            "gradeable": gradeable_count,
            "assets_unique": len(assets),
            "assets_total": sum(len(r["crops"]) for r in manifest_questions),
            "repeat_of": sum(1 for r in manifest_questions if r["repeat_of"]),
            "title_fallback": sum(
                1 for r in manifest_questions if r["search_title"] == r["source_label"]
            ),
        },
        "assets": assets,
        "questions": manifest_questions,
    }

    # Commit validated output non-destructively (stale cleanup happens only after checks pass).
    out_questions.mkdir(parents=True, exist_ok=True)
    for stale in out_questions.glob("CS-*.md"):
        stale.unlink()
    for qid, md in rendered_md:
        (out_questions / f"{qid}.md").write_text(md, encoding="utf-8")

    manifest_tmp = args.out / "manifest.json.tmp"
    manifest_tmp.write_text(
        json.dumps(manifest, ensure_ascii=False, indent=None, separators=(",", ":")),
        encoding="utf-8",
    )
    os.replace(manifest_tmp, args.out / "manifest.json")

    print(f"Wrote {written} question Markdown files to {out_questions}")
    print(
        f"Tiers: {tier_counts} | deprecated_2027={deprecated_count} | gradeable={gradeable_count}"
    )
    print(
        f"Assets: {len(assets)} unique / {manifest['counts']['assets_total']} refs | "
        f"repeat_of={manifest['counts']['repeat_of']} | title_fallback={manifest['counts']['title_fallback']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
