from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from enrich_fts_from_indra import (
    SCHEMA_VER,
    build_ocr_fts_payload,
    extract_novel_tokens,
    sanitize_ocr_text,
)


class TestEnrichFtsFromIndra(unittest.TestCase):
    def test_sanitize_strips_html_latex_and_rejects_short_noise(self) -> None:
        self.assertEqual(sanitize_ocr_text(""), "")
        self.assertEqual(sanitize_ocr_text("Q.3\n\nlim"), "")
        self.assertEqual(sanitize_ocr_text("99\n\n{x}(+1)"), "")

        cleaned = sanitize_ocr_text(
            "## Q.14\n<table><tr><td>Context-free</td><td>\\frac{a}{b} grammar &amp; "
            "\\textit{pushdown} automaton</td></tr></table>"
        )
        self.assertIn("Context-free", cleaned)
        self.assertIn("grammar &", cleaned)
        self.assertIn("pushdown", cleaned)
        self.assertNotIn("<table", cleaned)
        self.assertNotIn("frac", cleaned)
        self.assertNotIn("textit", cleaned)

    def test_extract_novel_tokens_filters_stopwords_hex_and_duplicates(self) -> None:
        raw = [
            (
                "Consider a subnet using IPv4 addresses and MD5 checksums with "
                "c00000 c1640000h context free grammar lr1 table and existing cache."
            ),
            "SUBNET deadlock deadlock",
        ]
        novel = extract_novel_tokens(raw, "Existing cache hierarchy question.")
        self.assertIn("subnet", novel)
        self.assertIn("ipv4", novel)
        self.assertIn("md5", novel)
        self.assertIn("context", novel)
        self.assertIn("free", novel)
        self.assertIn("grammar", novel)
        self.assertIn("lr1", novel)
        self.assertIn("deadlock", novel)
        self.assertNotIn("cache", novel)
        self.assertNotIn("existing", novel)
        self.assertNotIn("consider", novel)
        self.assertNotIn("c00000", novel)
        self.assertNotIn("c1640000h", novel)
        self.assertEqual(novel.count("subnet"), 1)
        self.assertEqual(novel.count("deadlock"), 1)

    def test_build_ocr_fts_payload_is_deterministic_and_handles_bad_lines(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            repo = root / "repo"
            (repo / "questions").mkdir(parents=True)
            (repo / "questions" / "q1.md").write_text(
                "---\nid: Q1\n---\n\n### Prompt\n\nCache question.\n\n### Solution\n\nUse tag bits.\n",
                encoding="utf-8",
            )
            (repo / "manifest.json").write_text(
                json.dumps(
                    {
                        "questions": [
                            {
                                "id": "Q1",
                                "crops": ["sha1", "sha_short"],
                                "md_path": "questions/q1.md",
                            },
                            {
                                "id": "Q2",
                                "crops": ["sha_missing"],
                                "md_path": "questions/q2.md",
                            },
                        ]
                    }
                ),
                encoding="utf-8",
            )
            cache = root / "indra_cache.jsonl"
            cache.write_text(
                "\n".join(
                    [
                        json.dumps(
                            {
                                "sha256": "sha1",
                                "text": "Direct mapped cache associativity subnet",
                            }
                        ),
                        json.dumps({"sha256": "sha_short", "text": "Q.1 lim"}),
                        "{corrupt json line",
                        json.dumps({"sha256": 123, "text": "bad"}),
                    ]
                )
                + "\n",
                encoding="utf-8",
            )
            p1, stats1 = build_ocr_fts_payload(repo, cache)
            p2, _ = build_ocr_fts_payload(repo, cache)
            self.assertEqual(p1, p2)
            self.assertEqual(p1["schema_ver"], SCHEMA_VER)
            self.assertEqual(stats1["bad_lines"], 2)
            self.assertEqual(stats1["crops_kept"], 1)
            self.assertEqual(stats1["crops_dropped"], 1)
            self.assertEqual(stats1["questions_enriched"], 1)
            self.assertEqual(
                p1["tokens_by_question"],
                {"Q1": "direct mapped associativity subnet"},
            )


if __name__ == "__main__":
    unittest.main()
