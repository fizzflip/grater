#!/usr/bin/env python3
"""Build-time importer: gate-pyq/data/questions.json -> content_repo/questions/*.md.

T0 skeleton. Implemented in T2 per docs/03-CONTENT-PIPELINE.md.
No network calls, no LLM, no PDF parsing. Stdlib-only at import time.
"""

from __future__ import annotations

import argparse
import json
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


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


@dataclass
class AnswerTier:
    """Grading provenance tier recorded on each compiled question."""

    OFFICIAL = "OFFICIAL"  # official_answer + official_key_matched
    DERIVED = "DERIVED"  # 1991-2010 derived answers only
    DISCREPANCY = "DISCREPANCY"  # catalogued key/solution conflict; never graded
    EXCLUDED = "EXCLUDED"  # out of GATE 2027 syllabus


def load_upstream(path: Path) -> list[UpstreamQuestion]:
    """Load and minimally validate the upstream corpus."""
    raw = json.loads(path.read_text(encoding="utf-8"))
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


def classify_tier(q: UpstreamQuestion) -> str:
    """TODO(T2): implement tiering + year/discrepancy rules (docs/03-CONTENT-PIPELINE.md)."""
    if q.subject == "excluded":
        return AnswerTier.EXCLUDED
    if q.discrepancy_ids or q.verification_status == "discrepancy_open":
        return AnswerTier.DISCREPANCY
    if (
        q.official_answer is not None
        and q.verification_status == "official_key_matched"
    ):
        return AnswerTier.OFFICIAL
    return AnswerTier.DERIVED


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--gate-pyq", type=Path, default=ROOT / "gate-pyq")
    ap.add_argument("--out", type=Path, default=ROOT / "content_repo")
    ap.add_argument("--year-min", type=int, default=1991)
    ap.add_argument("--official-only", action="store_true")
    args = ap.parse_args()

    questions_path = args.gate_pyq / "data" / "questions.json"
    if not questions_path.is_file():
        ap.error(f"upstream corpus not found: {questions_path}")

    rows = load_upstream(questions_path)
    print(f"Loaded {len(rows)} upstream questions from {questions_path}")
    print(
        "TODO(T2): map topics, tier answers, emit Markdown into", args.out / "questions"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
