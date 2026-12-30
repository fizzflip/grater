#!/usr/bin/env python3
"""Read-only parity audit: local clean/ vs gate-pyq/ verified via datalab-to/indra OCR.

Strictly Option A:
- Never modifies gate-pyq/, content_repo/, or clean/.
- Writes all outputs under target/parity-report/ (gitignored).
- Caches Indra OCR output per unique WebP SHA-256 in indra_cache.jsonl so runs resume cleanly.

Usage (run with .indra-venv/bin/python for OCR; stdlib-only works with --no-ocr):
  HF_HOME="$PWD/.hf-cache" .indra-venv/bin/python tools/clean_parity.py --pilot 30
  HF_HOME="$PWD/.hf-cache" .indra-venv/bin/python tools/clean_parity.py --all
"""

from __future__ import annotations

import argparse
import collections
import json
import re
import sys
import time
from pathlib import Path
from typing import Any

try:
    import resource
except ImportError:  # Windows lacks POSIX resource module
    resource = None  # type: ignore[assignment]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "target" / "parity-report"
CACHE_PATH = OUT_DIR / "indra_cache.jsonl"
SHIFTED_GA_PAPERS = frozenset(
    {
        "gate-cs-2011",
        "gate-cs-2012",
        "gate-cs-2013",
        "gate-cs-2015-set-1",
        "gate-cs-2015-set-2",
        "gate-cs-2015-set-3",
        "gate-cs-2017-set-1",
        "gate-cs-2017-set-2",
    }
)
PERMUTED_2015_PAPERS = frozenset(
    {"gate-cs-2015-set-1", "gate-cs-2015-set-2", "gate-cs-2015-set-3"}
)
STOPWORDS = frozenset(
    {
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "into",
        "given",
        "find",
        "what",
        "which",
        "when",
        "have",
        "does",
        "will",
        "would",
        "following",
        "statement",
        "statements",
        "true",
        "false",
        "option",
        "options",
        "correct",
        "consider",
        "value",
        "values",
        "then",
    }
)


def norm_id(paper_slug: str, qnum: int, *, shift_ga: bool = False) -> str:
    if shift_ga:
        qnum = (qnum - 55) if qnum >= 56 else (qnum + 10)
    m = re.match(r"gate-cs-(\d{4})(?:-set-(\d+))?", paper_slug)
    if not m:
        return f"{paper_slug}-Q{qnum}"
    yr, st = m.group(1), m.group(2)
    return f"CS-{yr}-S{st}-Q{qnum}" if st else f"CS-{yr}-Q{qnum}"


def parse_ans(qt: str, raw: Any) -> tuple[str, tuple[Any, ...]]:
    if raw is None:
        return ("NONE", ())
    s = str(raw).strip().upper().replace("\u2212", "-")
    if not s:
        return ("MTA", ())
    s_norm = re.sub(r"\s+AND\s+", ", ", s)
    s_norm = re.sub(r"[–—]", "-", s_norm)
    parts = [p.strip() for p in re.split(r"\s+OR\s+", s_norm) if p.strip()]
    if any(p in ("MTA", "MARKS TO ALL") for p in parts):
        if len(parts) == 1:
            return ("MTA", ())
        return ("RAW", (s_norm,))
    if qt == "MCQ":
        alts = sorted(
            {
                tok.strip()
                for part in parts
                for tok in re.split(r"/", part)
                if tok.strip() in ("A", "B", "C", "D")
            }
        )
        return ("MCQ", tuple(alts)) if alts else ("RAW", (s_norm,))
    if qt == "MSQ":
        alts = []
        for part in parts:
            for sub in re.split(r"[;/]", part):
                toks = tuple(sorted(set(re.findall(r"\b[A-D]\b", sub))))
                if toks:
                    alts.append(toks)
        return ("MSQ", tuple(sorted(set(alts)))) if alts else ("RAW", (s_norm,))
    if qt == "NAT":
        ranges = []
        for part in parts:
            m = re.match(
                r"^(-?\d+(?:\.\d+)?)\s*(?:to|:|-)\s*(-?\d+(?:\.\d+)?)$",
                part,
                re.IGNORECASE,
            )
            if m:
                ranges.append(
                    (round(float(m.group(1)), 4), round(float(m.group(2)), 4))
                )
            elif re.match(r"^-?\d+(?:\.\d+)?$", part):
                v = round(float(part), 4)
                ranges.append((v, v))
            else:
                return ("RAW", (s_norm,))
        return ("NAT", tuple(sorted(set(ranges))))
    return ("RAW", (s_norm,))


def tokens(text: str) -> set[str]:
    return {
        t
        for t in re.findall(r"[a-z0-9]{3,}", (text or "").lower())
        if t not in STOPWORDS
    }


def jaccard(a: set[str], b: set[str]) -> float:
    if not a or not b:
        return 0.0
    return len(a & b) / len(a | b)


_SAFE_TRIPLES = frozenset({"AAA", "III", "WWW"})


def is_katex_corrupted(text: str) -> bool:
    if not text:
        return False
    # Doubled/tripled inline math like `2322^{32}232`, `LLL`, or leaked LaTeX commands.
    if re.search(r"\\[a-zA-Z]+|\^\{|_\{|\u2061|\u200b", text):
        return True
    return any(m not in _SAFE_TRIPLES for m in re.findall(r"\b([A-Z])\1\1\b", text))


def strip_katex_noise(text: str) -> str:
    """Best-effort audit normalizer (never used to write production prose)."""
    s = (text or "").replace("\u2212", "-").replace("\u2061", "").replace("\u200b", "")

    def _collapse_triple(match: re.Match[str]) -> str:
        tok = match.group(0)
        return tok if tok.upper() in _SAFE_TRIPLES else match.group(1)

    s = re.sub(r"\b([A-Za-z])\1\1\b", _collapse_triple, s)
    return re.sub(r"\s+", " ", s).strip()


def peak_rss_mb() -> float:
    if resource is None:
        return 0.0
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    # macOS reports bytes; Linux reports KiB.
    divisor = (1024.0 * 1024.0) if sys.platform == "darwin" else 1024.0
    return rss / divisor


def load_cache(path: Path) -> dict[str, dict[str, Any]]:
    out: dict[str, dict[str, Any]] = {}
    if not path.is_file():
        return out
    bad_lines = 0
    with path.open(encoding="utf-8") as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            try:
                rec = json.loads(line)
                out[rec["sha256"]] = rec
            except (KeyError, json.JSONDecodeError):
                bad_lines += 1
    if bad_lines:
        print(
            f"WARN: skipped {bad_lines} malformed cache line(s) in {path}",
            file=sys.stderr,
        )
    return out


def run_indra_on_assets(
    asset_items: list[tuple[str, Path]],
    cache_path: Path,
    *,
    threads: int,
    limit: int | None,
) -> tuple[dict[str, dict[str, Any]], dict[str, float]]:
    import indra_ocr

    cache = load_cache(cache_path)
    pending = [(sha, p) for sha, p in asset_items if sha not in cache]
    if limit is not None:
        pending = pending[:limit]
    if not pending:
        return cache, {
            "processed": 0,
            "elapsed_s": 0.0,
            "s_per_crop": 0.0,
            "peak_rss_mb": peak_rss_mb(),
        }

    t_load = time.perf_counter()
    conv = indra_ocr.load(threads=threads, math=True)
    load_s = time.perf_counter() - t_load
    print(
        f"Indra loaded (threads={threads}, math=True) in {load_s:.2f}s | "
        f"pending={len(pending)} cached={len(cache)} rss={peak_rss_mb():.1f} MiB",
        flush=True,
    )

    cache_path.parent.mkdir(parents=True, exist_ok=True)
    t0 = time.perf_counter()
    done = 0
    errors = 0
    with cache_path.open("a", encoding="utf-8") as out:
        for sha, path in pending:
            ts = time.perf_counter()
            try:
                pages = list(conv.convert(str(path)))
                parts = []
                errs = []
                for _pg_idx, pg in pages:
                    if getattr(pg, "source", "") == "error":
                        errs.append(getattr(pg, "note", "") or "page error")
                    else:
                        txt = (
                            pg.markdown if pg.markdown is not None else (pg.text or "")
                        )
                        if txt:
                            parts.append(txt)
                md = "\n\n".join(parts).strip()
                rec = {
                    "sha256": sha,
                    "file": path.name,
                    "chars": len(md),
                    "secs": round(time.perf_counter() - ts, 3),
                    "text": md,
                }
                if errs and not md:
                    errors += 1
                    rec["error"] = "; ".join(errs)
            except Exception as exc:  # noqa: BLE001 - record failed crop without aborting batch
                errors += 1
                rec = {
                    "sha256": sha,
                    "file": path.name,
                    "chars": 0,
                    "secs": round(time.perf_counter() - ts, 3),
                    "text": "",
                    "error": f"{type(exc).__name__}: {exc}",
                }
            out.write(json.dumps(rec, ensure_ascii=False) + "\n")
            cache[sha] = rec
            done += 1
            if done % 25 == 0 or done == len(pending):
                out.flush()
                elapsed = time.perf_counter() - t0
                rate = elapsed / done
                eta = rate * (len(pending) - done)
                print(
                    f"  [{done}/{len(pending)}] {rate:.2f}s/crop | eta={eta / 60:.1f}m | "
                    f"err={errors} | rss={peak_rss_mb():.1f} MiB",
                    flush=True,
                )

    elapsed = time.perf_counter() - t0
    stats = {
        "load_s": round(load_s, 2),
        "processed": done,
        "errors": errors,
        "elapsed_s": round(elapsed, 2),
        "s_per_crop": round(elapsed / max(done, 1), 3),
        "peak_rss_mb": round(peak_rss_mb(), 1),
    }
    return cache, stats


def build_alignment(
    clean_qs: list[dict[str, Any]],
    gp_by_id: dict[str, dict[str, Any]],
    gp_by_paper: dict[str, list[dict[str, Any]]],
    ocr_by_qid: dict[str, str],
) -> tuple[dict[str, dict[str, Any]], list[dict[str, Any]]]:
    """Aligns all 1,690 clean PYQs to gate-pyq IDs (GA-offset + 2015 greedy bipartite)."""
    aligned: dict[str, dict[str, Any]] = {}
    unmatched_2015: list[dict[str, Any]] = []

    # First handle all non-2015 papers deterministically via exact/GA-offset IDs.
    by_paper_clean: dict[str, list[dict[str, Any]]] = collections.defaultdict(list)
    for q in clean_qs:
        by_paper_clean[q["paper_slug"]].append(q)

    for ps, items in sorted(by_paper_clean.items()):
        if ps not in PERMUTED_2015_PAPERS:
            for q in items:
                gid = norm_id(
                    ps, q["question_number"], shift_ga=(ps in SHIFTED_GA_PAPERS)
                )
                if gid not in gp_by_id:
                    raise ValueError(f"mapped ID {gid} not found in gate-pyq")
                if gid in aligned:
                    raise ValueError(f"duplicate mapped ID {gid} in {ps}")
                aligned[gid] = q
            continue

        # 2015 papers: deterministic greedy bipartite match on (type, stem tokens, answer, marks).
        paper_id = norm_id(ps, 1).rsplit("-Q", 1)[0]
        candidates = list(gp_by_paper[paper_id])
        pairs: list[tuple[float, str, int, str]] = []
        for idx, q in enumerate(items):
            qt = tokens(strip_katex_noise(q.get("stem") or ""))
            qans = parse_ans(q["type"], q.get("official_answer"))
            for g in candidates:
                if g["question_type"] != q["type"]:
                    continue
                gid = g["question_id"]
                gtext = (g.get("question_text") or "") + " " + ocr_by_qid.get(gid, "")
                gt = tokens(gtext)
                score = jaccard(qt, gt)
                gans = parse_ans(g["question_type"], g.get("official_answer"))
                if qans[0] != "NONE" and qans == gans:
                    score += 0.25
                if (q.get("marks") or 0) == (g.get("marks") or 0):
                    score += 0.05
                pairs.append((score, gid, idx, str(q["question_number"])))
        pairs.sort(key=lambda x: (-x[0], x[1], int(x[3])))
        used_c: set[int] = set()
        used_g: set[str] = set()
        for score, gid, idx, _qnum in pairs:
            if score < 0.05 or idx in used_c or gid in used_g:
                continue
            used_c.add(idx)
            used_g.add(gid)
            aligned[gid] = items[idx]
        for idx, q in enumerate(items):
            if idx not in used_c:
                unmatched_2015.append(
                    {
                        "paper_slug": ps,
                        "clean_qnum": q["question_number"],
                        "type": q["type"],
                        "stem_preview": (q.get("stem") or "")[:100],
                    }
                )
    return aligned, unmatched_2015


def main() -> int:
    ap = argparse.ArgumentParser()
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--pilot", type=int, help="Run Indra OCR on N stratified crops")
    mode.add_argument(
        "--all", action="store_true", help="Run Indra OCR on all 2011-2026 crops"
    )
    mode.add_argument(
        "--no-ocr", action="store_true", help="Report using existing cache only"
    )
    ap.add_argument("--threads", type=int, default=4)
    args = ap.parse_args()

    manifest = json.loads(
        (ROOT / "content_repo/manifest.json").read_text(encoding="utf-8")
    )
    gp_rows = json.loads(
        (ROOT / "gate-pyq/data/questions.json").read_text(encoding="utf-8")
    )
    clean_qs = json.loads(
        (ROOT / "clean/pyq_questions.json").read_text(encoding="utf-8")
    )["questions"]

    gp_by_id = {r["question_id"]: r for r in gp_rows}
    gp_by_paper: dict[str, list[dict[str, Any]]] = collections.defaultdict(list)
    for r in gp_rows:
        gp_by_paper[r["paper_id"]].append(r)

    qs_2011 = [q for q in manifest["questions"] if (q.get("year") or 0) >= 2011]
    assets = manifest["assets"]
    unique_shas = sorted({sha for q in qs_2011 for sha in q.get("crops", [])})
    asset_items = [
        (sha, ROOT / "gate-pyq/site-assets/q" / assets[sha]["file"])
        for sha in unique_shas
    ]

    # Uniform-stride sample across SHA-256-sorted crop assets for timing/RSS pilot.
    pilot_items: list[tuple[str, Path]] = []
    if args.pilot:
        step = max(len(asset_items) // args.pilot, 1)
        pilot_items = asset_items[::step][: args.pilot]

    if args.no_ocr:
        cache = load_cache(CACHE_PATH)
        ocr_stats = {
            "processed": 0,
            "cached": len(cache),
            "peak_rss_mb": round(peak_rss_mb(), 1),
        }
    elif args.pilot:
        cache, ocr_stats = run_indra_on_assets(
            pilot_items, CACHE_PATH, threads=args.threads, limit=args.pilot
        )
    else:
        cache, ocr_stats = run_indra_on_assets(
            asset_items, CACHE_PATH, threads=args.threads, limit=None
        )

    ocr_by_qid: dict[str, str] = {}
    for q in qs_2011:
        parts = [cache[sha]["text"] for sha in q.get("crops", []) if sha in cache]
        if parts:
            ocr_by_qid[q["id"]] = "\n".join(parts)

    aligned, unmatched_2015 = build_alignment(
        clean_qs, gp_by_id, gp_by_paper, ocr_by_qid
    )

    ans_ok = 0
    ans_clean_none = 0
    ans_diffs: list[dict[str, Any]] = []
    sim_gp_vs_ocr: list[float] = []
    sim_cl_vs_ocr: list[float] = []
    low_ocr_matches: list[dict[str, Any]] = []
    katex_stem_bad = 0
    katex_callout_bad = 0

    for q in qs_2011:
        qid = q["id"]
        g = aligned.get(qid)
        gr = gp_by_id[qid]
        if not g:
            continue
        if is_katex_corrupted(g.get("stem") or ""):
            katex_stem_bad += 1
        if any(
            is_katex_corrupted(c.get("text") or "")
            for c in (g.get("solution_callouts") or [])
        ):
            katex_callout_bad += 1

        ca = parse_ans(g["type"], g.get("official_answer"))
        ga = parse_ans(gr["question_type"], gr.get("official_answer"))
        if ca == ga:
            ans_ok += 1
        elif ca[0] == "NONE":
            ans_clean_none += 1
        else:
            ans_diffs.append(
                {
                    "id": qid,
                    "clean_qnum": g["question_number"],
                    "clean_type": g["type"],
                    "gp_type": gr["question_type"],
                    "clean_ans": g.get("official_answer"),
                    "gp_ans": gr.get("official_answer"),
                    "gp_status": gr.get("verification_status"),
                }
            )

        ocr_txt = ocr_by_qid.get(qid, "")
        if ocr_txt:
            ot = tokens(ocr_txt)
            gpt = tokens(gr.get("question_text") or "")
            clt = tokens(strip_katex_noise(g.get("stem") or ""))
            sg = jaccard(gpt, ot)
            sc = jaccard(clt, ot)
            sim_gp_vs_ocr.append(sg)
            sim_cl_vs_ocr.append(sc)
            if max(sg, sc) < 0.25:
                low_ocr_matches.append(
                    {
                        "id": qid,
                        "gp_vs_ocr": round(sg, 3),
                        "clean_vs_ocr": round(sc, 3),
                        "ocr_chars": len(ocr_txt),
                        "ocr_preview": ocr_txt[:140].replace("\n", " "),
                    }
                )

    low_ocr_matches.sort(key=lambda x: max(x["gp_vs_ocr"], x["clean_vs_ocr"]))
    low_ocr_matches = low_ocr_matches[:40]

    def avg(xs: list[float]) -> float:
        return round(sum(xs) / len(xs), 4) if xs else 0.0

    report = {
        "total_2011_2026_questions": len(qs_2011),
        "unique_crop_assets": len(unique_shas),
        "ocr_cached_assets": len(cache),
        "ocr_stats": ocr_stats,
        "aligned_questions": len(aligned),
        "unmatched_2015": unmatched_2015,
        "answer_parity": {
            "exact_semantic_match": ans_ok,
            "clean_missing_official_answer": ans_clean_none,
            "remaining_disagreements": len(ans_diffs),
            "disagreements": ans_diffs[:50],
        },
        "katex_defects": {
            "stems_corrupted": katex_stem_bad,
            "callouts_corrupted": katex_callout_bad,
        },
        "ocr_similarity": {
            "questions_with_ocr": len(sim_gp_vs_ocr),
            "mean_jaccard_gate_pyq_vs_ocr": avg(sim_gp_vs_ocr),
            "mean_jaccard_clean_vs_ocr": avg(sim_cl_vs_ocr),
            "low_similarity_samples": low_ocr_matches,
        },
    }

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / "report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    md_lines = [
        "# `clean/` vs `gate-pyq/` Parity Report (Indra OCR)",
        "",
        f"- Questions (2011–2026): **{len(qs_2011)}** | Aligned: **{len(aligned)}** | Unmatched 2015: **{len(unmatched_2015)}**",
        f"- Unique crop assets: **{len(unique_shas)}** | Cached OCR assets: **{len(cache)}**",
        f"- Indra stats: `{json.dumps(ocr_stats)}`",
        f"- Answer parity: exact **{ans_ok}**, missing in `clean/` **{ans_clean_none}**, disagreements **{len(ans_diffs)}**",
        f"- KaTeX defects in `clean/`: stems **{katex_stem_bad}**, callouts **{katex_callout_bad}**",
        f"- Mean Jaccard vs Indra OCR ({len(sim_gp_vs_ocr)} Qs): `gate-pyq` **{avg(sim_gp_vs_ocr)}** vs `clean/` **{avg(sim_cl_vs_ocr)}**",
        "",
        "## Remaining Answer Disagreements (up to 25)",
        "",
    ]
    if ans_diffs:
        for d in ans_diffs[:25]:
            md_lines.append(
                f"- `{d['id']}` (clean Q{d['clean_qnum']}): clean `{d['clean_type']}`={d['clean_ans']!r} vs gate-pyq `{d['gp_type']}`={d['gp_ans']!r} ({d['gp_status']})"
            )
    else:
        md_lines.append("- None (0 disagreements).")
    md_lines += ["", "## Low OCR Similarity Samples (< 0.25, up to 20)", ""]
    for item in low_ocr_matches[:20]:
        md_lines.append(
            f"- `{item['id']}`: gp={item['gp_vs_ocr']} clean={item['clean_vs_ocr']} ({item['ocr_chars']} chars): `{item['ocr_preview']}`"
        )
    (OUT_DIR / "report.md").write_text("\n".join(md_lines) + "\n", encoding="utf-8")
    print("\n".join(md_lines[:12]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
