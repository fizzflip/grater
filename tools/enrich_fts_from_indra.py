#!/usr/bin/env python3
"""Enrich content_repo/ocr_fts_tokens.json from cached Indra OCR over gate-pyq crops.

Strictly Option 1 (public-safe, CC BY-NC-SA 4.0): reads ONLY gate-pyq-derived OCR
from target/parity-report/indra_cache.jsonl and content_repo/{manifest.json,questions/}.
Never reads clean/, never modifies WebP prompts or collapsible question transcripts.
"""

from __future__ import annotations

import argparse
import html
import importlib.metadata
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _common import atomic_write_text

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CACHE = ROOT / "target" / "parity-report" / "indra_cache.jsonl"
DEFAULT_REPO = ROOT / "content_repo"
DEFAULT_OUT = DEFAULT_REPO / "ocr_fts_tokens.json"

SCHEMA_VER = 1
MAX_TOKENS_PER_QUESTION = 120
MIN_CROP_CHARS = 15
MIN_ALPHA_WORDS = 3

_HTML_TAG_RE = re.compile(r"<[^>]+>")
_MD_HEADING_RE = re.compile(r"(?m)^#+\s*")
_Q_PREFIX_RE = re.compile(
    r"^\s*Q(?:\.\s*No\.?|\.)?\s*\d+\s*[:.)]?\s*", re.IGNORECASE | re.MULTILINE
)
_LATEX_CMD_RE = re.compile(r"\\[A-Za-z]+")
_RAW_WORD_RE = re.compile(r"[A-Za-z][A-Za-z0-9]{2,23}")
_TOKEN_OK_RE = re.compile(r"^(?:[a-z]{3,24}|[a-z]{2,5}[0-9]{1,2})$")
_SPLIT_PROMPT_RE = re.compile(r"^###\s+Prompt\s*$", re.MULTILINE)
_SPLIT_SOLUTION_RE = re.compile(r"^###\s+Solution\s*$", re.MULTILINE)

_STOPWORDS = frozenset(
    {
        "the",
        "and",
        "for",
        "that",
        "this",
        "with",
        "from",
        "are",
        "not",
        "which",
        "one",
        "following",
        "options",
        "option",
        "then",
        "into",
        "each",
        "such",
        "has",
        "have",
        "was",
        "were",
        "will",
        "can",
        "its",
        "but",
        "all",
        "any",
        "than",
        "also",
        "what",
        "when",
        "where",
        "who",
        "how",
        "why",
        "only",
        "both",
        "either",
        "neither",
        "none",
        "true",
        "false",
        "correct",
        "incorrect",
        "statement",
        "statements",
        "question",
        "questions",
        "given",
        "below",
        "above",
        "consider",
        "find",
        "value",
        "number",
        "let",
        "suppose",
        "assume",
        "marks",
        "mark",
        "note",
        "does",
        "must",
        "may",
        "would",
        "could",
        "should",
        "using",
        "used",
        "use",
        "between",
        "being",
        "been",
        "about",
        "over",
        "under",
        "after",
        "before",
        "other",
        "some",
        "more",
        "most",
        "same",
        "very",
        "here",
        "there",
        "these",
        "those",
        "they",
        "them",
        "their",
        "you",
        "your",
        "out",
        "off",
        "per",
        "via",
    }
)


def sanitize_ocr_text(raw: str) -> str:
    """Strip HTML/Markdown/LaTeX command noise and reject tiny/garbled OCR crops."""
    if not raw:
        return ""
    text = html.unescape(_HTML_TAG_RE.sub(" ", raw))
    text = _MD_HEADING_RE.sub(" ", text)
    text = _Q_PREFIX_RE.sub(" ", text)
    text = _LATEX_CMD_RE.sub(" ", text)
    text = re.sub(r"\s+", " ", text).strip()
    if len(text) < MIN_CROP_CHARS:
        return ""
    alpha_words = re.findall(r"[A-Za-z]{3,}", text)
    if len(alpha_words) < MIN_ALPHA_WORDS:
        return ""
    return text


def extract_novel_tokens(
    ocr_texts: list[str],
    existing_body: str,
    *,
    max_tokens: int = MAX_TOKENS_PER_QUESTION,
) -> list[str]:
    """Return deduplicated, filtered OCR tokens absent from `existing_body`."""
    existing = {t.lower() for t in _RAW_WORD_RE.findall(existing_body)}
    seen: set[str] = set()
    out: list[str] = []
    for raw in ocr_texts:
        cleaned = sanitize_ocr_text(raw)
        if not cleaned:
            continue
        for match in _RAW_WORD_RE.findall(cleaned):
            tok = match.lower()
            if tok in _STOPWORDS or tok in existing or tok in seen:
                continue
            if not _TOKEN_OK_RE.match(tok):
                continue
            seen.add(tok)
            out.append(tok)
            if len(out) >= max_tokens:
                return out
    return out


def _load_cache(path: Path) -> tuple[dict[str, str], int]:
    cache: dict[str, str] = {}
    bad_lines = 0
    with path.open("r", encoding="utf-8") as fh:
        for line in fh:
            stripped = line.strip()
            if not stripped:
                continue
            try:
                row = json.loads(stripped)
            except json.JSONDecodeError:
                bad_lines += 1
                continue
            if not isinstance(row, dict):
                bad_lines += 1
                continue
            sha = row.get("sha256")
            text = row.get("text")
            if isinstance(sha, str) and isinstance(text, str):
                cache[sha] = text
            else:
                bad_lines += 1
    return cache, bad_lines


def _read_question_body(md_path: Path) -> str:
    raw = md_path.read_text(encoding="utf-8")
    p_match = _SPLIT_PROMPT_RE.search(raw)
    s_match = _SPLIT_SOLUTION_RE.search(raw)
    if p_match and s_match and p_match.start() < s_match.start():
        prompt = raw[p_match.end() : s_match.start()].strip()
        solution = raw[s_match.end() :].strip()
        return f"{prompt}\n{solution}"
    return raw


def build_ocr_fts_payload(
    repo: Path,
    cache_path: Path,
) -> tuple[dict[str, object], dict[str, int]]:
    manifest = json.loads((repo / "manifest.json").read_text(encoding="utf-8"))
    cache, bad_lines = _load_cache(cache_path)
    if bad_lines:
        print(
            f"WARN: skipped {bad_lines} malformed cache line(s) in {cache_path}",
            file=sys.stderr,
        )

    tokens_by_question: dict[str, str] = {}
    crops_matched = 0
    crops_kept = 0
    crops_dropped = 0
    total_tokens = 0

    for q in sorted(manifest["questions"], key=lambda x: x["id"]):
        crops = q.get("crops") or []
        ocr_texts: list[str] = []
        for sha in crops:
            if sha not in cache:
                continue
            crops_matched += 1
            raw_text = cache[sha]
            if sanitize_ocr_text(raw_text):
                crops_kept += 1
                ocr_texts.append(raw_text)
            else:
                crops_dropped += 1
        if not ocr_texts:
            continue
        existing = _read_question_body(repo / q["md_path"])
        novel = extract_novel_tokens(ocr_texts, existing)
        if novel:
            tokens_by_question[q["id"]] = " ".join(novel)
            total_tokens += len(novel)

    try:
        indra_ver = importlib.metadata.version("indra-ocr")
        source_label = (
            f"indra-ocr {indra_ver} on gate-pyq/site-assets/q/*.webp (CC BY-NC-SA 4.0)"
        )
    except importlib.metadata.PackageNotFoundError:
        source_label = "indra-ocr on gate-pyq/site-assets/q/*.webp (CC BY-NC-SA 4.0)"
    payload: dict[str, object] = {
        "schema_ver": SCHEMA_VER,
        "source": source_label,
        "tokens_by_question": tokens_by_question,
    }
    stats = {
        "cache_entries": len(cache),
        "bad_lines": bad_lines,
        "crops_matched": crops_matched,
        "crops_kept": crops_kept,
        "crops_dropped": crops_dropped,
        "questions_enriched": len(tokens_by_question),
        "total_tokens": total_tokens,
    }
    return payload, stats


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=DEFAULT_REPO)
    parser.add_argument("--cache", type=Path, default=DEFAULT_CACHE)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args(argv)

    if not args.cache.is_file():
        print(f"FAIL: missing OCR cache: {args.cache}", file=sys.stderr)
        return 1
    if not (args.repo / "manifest.json").is_file():
        print(f"FAIL: missing manifest: {args.repo / 'manifest.json'}", file=sys.stderr)
        return 1

    payload, stats = build_ocr_fts_payload(args.repo, args.cache)
    atomic_write_text(
        args.out,
        json.dumps(payload, indent=2, sort_keys=True, ensure_ascii=True) + "\n",
    )
    size_kb = args.out.stat().st_size / 1024
    print(
        f"OK: wrote {args.out} ({size_kb:.1f} KiB) | "
        f"cache={stats['cache_entries']} matched={stats['crops_matched']} "
        f"kept={stats['crops_kept']} dropped={stats['crops_dropped']} "
        f"enriched_q={stats['questions_enriched']} tokens={stats['total_tokens']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
