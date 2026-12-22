#!/usr/bin/env python3
"""Unit, contract, determinism, and fault-injection tests for T2 (`import_nlplug.py`).

Runs everywhere with PyYAML:
  - Unit + committed `content_repo/` contract tests always run (including CI).
  - Corpus-coupled regression, determinism, asset, and YAML parity tests run
    automatically when `gate-pyq/` is present and skip cleanly otherwise.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from pathlib import Path

import yaml

TOOLS_DIR = Path(__file__).resolve().parent
ROOT = TOOLS_DIR.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import import_nlplug as imp

GATE_PYQ = ROOT / "gate-pyq"
CONTENT_REPO = ROOT / "content_repo"
HAS_CORPUS = (GATE_PYQ / "data" / "questions.json").is_file()


def _make_q(
    qid: str = "CS-2025-S1-Q1",
    *,
    subject: str = "01-digital-logic",
    q_type: str = "MCQ",
    marks: int | None = 1,
    official_answer: str | None = "A",
    verification_status: str = "official_key_matched",
    discrepancy_ids: list[str] | None = None,
) -> imp.UpstreamQuestion:
    return imp.UpstreamQuestion(
        question_id=qid,
        paper_id="CS-2025-S1",
        source_question_number="1",
        subject=subject,
        question_text="Sample prompt",
        question_type=q_type,
        marks=marks,
        solution="Sample solution",
        official_answer=official_answer,
        verification_status=verification_status,
        discrepancy_ids=discrepancy_ids or [],
    )


class TestImportUnit(unittest.TestCase):
    def test_is_mta(self) -> None:
        for raw in (None, "", "  ", "MTA", "mta", "Marks to All", "MARKS TO ALL"):
            self.assertTrue(imp.is_mta(raw), f"expected MTA for {raw!r}")
        for raw in ("A", "C OR D", "13.3 to 13.3", "0"):
            self.assertFalse(imp.is_mta(raw), f"unexpected MTA for {raw!r}")

    def test_parse_official_answer_valid(self) -> None:
        self.assertEqual(
            imp.parse_official_answer("MCQ", "c or d"),
            {"mode": "mcq", "alternatives": [2, 3]},
        )
        self.assertEqual(
            imp.parse_official_answer("MSQ", "A;C"),
            {"mode": "msq", "alternatives": [5]},
        )
        self.assertEqual(
            imp.parse_official_answer("MSQ", "A, C, D or C, D"),
            {"mode": "msq", "alternatives": [12, 13]},
        )
        self.assertEqual(
            imp.parse_official_answer("MSQ", "A; A"),
            {"mode": "msq", "alternatives": [1]},
        )
        self.assertEqual(
            imp.parse_official_answer("NAT", "13.3 to 13.3 OR 13.5 to 13.5"),
            {"mode": "nat", "ranges": [[13.3, 13.3], [13.5, 13.5]]},
        )
        self.assertEqual(
            imp.parse_official_answer("NAT", "11.0 : 11.0"),
            {"mode": "nat", "ranges": [[11.0, 11.0]]},
        )
        self.assertEqual(
            imp.parse_official_answer("NAT", "-11.0 : -11.0"),
            {"mode": "nat", "ranges": [[-11.0, -11.0]]},
        )
        self.assertEqual(
            imp.parse_official_answer("NAT", "26 to26"),
            {"mode": "nat", "ranges": [[26.0, 26.0]]},
        )
        self.assertEqual(
            imp.parse_official_answer("NAT", "1e-3 to 2e-3"),
            {"mode": "nat", "ranges": [[1e-3, 2e-3]]},
        )

    def test_parse_official_answer_rejects_malformed(self) -> None:
        cases = [
            ("MCQ", "E"),
            ("MCQ", "A, B"),
            ("MCQ", "MTA"),
            ("MSQ", "AB"),
            ("MSQ", "A; E"),
            ("MSQ", "A; BOGUS"),
            ("MSQ", "APPLE"),
            ("MSQ", "A, C OR "),
            ("MSQ", "OR A"),
            ("MSQ", "A/B"),
            ("NAT", "9 to 2"),
            ("NAT", "-2 to -5"),
            ("NAT", "10 to 5 OR 1 to 2"),
            ("NAT", "NaN"),
            ("NAT", "inf"),
            ("NAT", "-inf to 0"),
            ("NAT", "1 to 2 to 3"),
            ("NAT", "abc"),
            ("descriptive", "A"),
        ]
        for q_type, raw in cases:
            self.assertIsNone(
                imp.parse_official_answer(q_type, raw),
                f"expected None for ({q_type!r}, {raw!r})",
            )

    def test_compute_deprecated_and_listed_override(self) -> None:
        syllabus = {
            "not_listed": {
                "13-other-topics": {"numerical": "not named"},
                "07-compiler-design": {"code-generation": "not named"},
            },
            "questions": {
                "not_listed": {"CS-2025-S2-Q18": "ICMP"},
                "listed": {"CS-2025-S1-Q13": "liveness override"},
            },
        }
        # In-syllabus Engineering Math whose questions.json subject is "excluded".
        em = _make_q("CS-2026-S1-Q20", subject="excluded")
        self.assertFalse(
            imp.compute_deprecated(em, "13-other-topics", "linear-algebra", syllabus)
        )
        # Truly excluded 13-other-topics slug.
        num = _make_q("CS-2000-Q1", subject="excluded")
        self.assertTrue(
            imp.compute_deprecated(num, "13-other-topics", "numerical", syllabus)
        )
        # Question-level exclusion.
        icmp = _make_q("CS-2025-S2-Q18", subject="10-computer-networks")
        self.assertTrue(
            imp.compute_deprecated(icmp, "10-computer-networks", "network-ip", syllabus)
        )
        # Listed override beats topic-level not_listed.
        override = _make_q("CS-2025-S1-Q13", subject="07-compiler-design")
        self.assertFalse(
            imp.compute_deprecated(
                override, "07-compiler-design", "code-generation", syllabus
            )
        )

    def test_classify_tier_priority(self) -> None:
        ans = {"mode": "mcq", "alternatives": [0]}
        self.assertEqual(
            imp.classify_tier(
                _make_q(discrepancy_ids=["D1"]), deprecated=True, answer=ans
            ),
            imp.AnswerTier.EXCLUDED,
        )
        self.assertEqual(
            imp.classify_tier(
                _make_q(discrepancy_ids=["D1"]), deprecated=False, answer=ans
            ),
            imp.AnswerTier.DISCREPANCY,
        )
        self.assertEqual(
            imp.classify_tier(_make_q(), deprecated=False, answer=ans),
            imp.AnswerTier.OFFICIAL,
        )
        # CS-2023-Q2: official_key_matched + MTA must never be OFFICIAL.
        self.assertEqual(
            imp.classify_tier(
                _make_q("CS-2023-Q2", official_answer="MTA"),
                deprecated=False,
                answer=None,
            ),
            imp.AnswerTier.DERIVED,
        )

    def test_load_repeat_map_numeric_sort_and_duplicate_guard(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "repeats.json"
            p.write_text(
                json.dumps(
                    {
                        "pairs": [
                            {
                                "a": "CS-2025-S1-Q10",
                                "b": "CS-2025-S1-Q9",
                                "status": "reviewed",
                            },
                            {
                                "a": "CS-2020-Q1",
                                "b": "CS-2021-S1-Q1",
                                "status": "rejected",
                            },
                        ]
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(
                imp.load_repeat_map(p),
                {"CS-2025-S1-Q10": "CS-2025-S1-Q9"},
            )

            dup = Path(td) / "dup.json"
            dup.write_text(
                json.dumps(
                    {
                        "pairs": [
                            {
                                "a": "CS-2020-Q1",
                                "b": "CS-2025-S1-Q10",
                                "status": "reviewed",
                            },
                            {
                                "a": "CS-2021-S1-Q1",
                                "b": "CS-2025-S1-Q10",
                                "status": "reviewed",
                            },
                        ]
                    }
                ),
                encoding="utf-8",
            )
            with self.assertRaises(ValueError):
                imp.load_repeat_map(dup)


class TestCommittedManifestContract(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = imp.load_json(CONTENT_REPO / "manifest.json")
        cls.syllabus = yaml.safe_load(
            (CONTENT_REPO / "syllabus.yaml").read_text(encoding="utf-8")
        )
        cls.valid_nodes = {t["id"] for t in cls.syllabus["topics"]}
        cls.deprecated_nodes = {
            t["id"] for t in cls.syllabus["topics"] if t.get("deprecated_2027")
        }

    def test_source_provenance_keys_present(self) -> None:
        src = self.manifest["source"]
        for key in (
            "questions_sha256",
            "syllabus_sha256",
            "topics_sha256",
            "crop_manifest_sha256",
            "repeats_sha256",
            "syllabus_yaml_sha256",
            "topic_aliases_sha256",
        ):
            self.assertIn(key, src)
            self.assertRegex(src[key], r"^[0-9a-f]{64}$")
        self.assertEqual(
            src["syllabus_yaml_sha256"],
            imp.sha256_file(CONTENT_REPO / "syllabus.yaml"),
        )
        self.assertEqual(
            src["topic_aliases_sha256"],
            imp.sha256_file(CONTENT_REPO / "topic_aliases.yaml"),
        )

    def test_counts_tiers_neg_marks_and_dag_coverage(self) -> None:
        counts = self.manifest["counts"]
        qs = self.manifest["questions"]
        self.assertEqual(self.manifest["schema_ver"], 1)
        self.assertEqual(len(qs), 3406)
        self.assertEqual(len({q["id"] for q in qs}), 3406)
        self.assertEqual(
            counts["tiers"],
            {"OFFICIAL": 1505, "DERIVED": 1269, "DISCREPANCY": 467, "EXCLUDED": 165},
        )
        self.assertEqual(counts["deprecated_2027"], 165)
        self.assertEqual(counts["gradeable"], 1505)
        self.assertEqual(counts["assets_unique"], 3871)
        self.assertEqual(counts["assets_total"], 4351)
        self.assertEqual(counts["repeat_of"], 36)
        self.assertEqual(counts["title_fallback"], 1040)

        gradeable_2020 = sum(1 for q in qs if q["gradeable"] and q["year"] >= 2020)
        self.assertEqual(gradeable_2020, 664)

        referenced: set[str] = set()
        gradeable_by_node: Counter[str] = Counter()
        for q in qs:
            self.assertIn(q["topic_id"], self.valid_nodes)
            self.assertTrue(q["crops"], f"{q['id']} has no crops")
            referenced.update(q["crops"])
            self.assertLessEqual(q["neg_marks"], 0.0, f"{q['id']} positive neg_marks")
            if q["gradeable"]:
                self.assertEqual(q["answer_source"], "OFFICIAL")
                self.assertFalse(q["deprecated_2027"])
                self.assertIn(q["q_type"], imp.GRADEABLE_TYPES)
                self.assertIn(q["marks"], (1, 2))
                self.assertIsNotNone(q["answer"])
                gradeable_by_node[q["topic_id"]] += 1
                if q["q_type"] == "MCQ":
                    exp_neg = -1.0 / 3.0 if q["marks"] == 1 else -2.0 / 3.0
                    self.assertAlmostEqual(q["neg_marks"], exp_neg, places=9)
                else:
                    self.assertEqual(q["neg_marks"], 0.0)
            else:
                self.assertEqual(q["neg_marks"], 0.0)
                self.assertNotEqual(q["answer_source"], "OFFICIAL")
            if not q["deprecated_2027"]:
                self.assertNotIn(q["topic_id"], self.deprecated_nodes)

        self.assertEqual(referenced, set(self.manifest["assets"].keys()))
        active_nodes = self.valid_nodes - self.deprecated_nodes
        self.assertEqual(len(active_nodes), 54)
        for node in active_nodes:
            self.assertGreater(
                gradeable_by_node[node],
                0,
                f"active node {node} has zero gradeable OFFICIAL questions",
            )

    def test_all_markdown_frontmatters_match_manifest(self) -> None:
        md_files = sorted((CONTENT_REPO / "questions").glob("CS-*.md"))
        self.assertEqual(len(md_files), 3406)
        keys = (
            "id",
            "topic_id",
            "q_type",
            "marks",
            "neg_marks",
            "expected_secs",
            "difficulty",
            "gradeable",
            "source_label",
            "year",
            "deprecated_2027",
            "answer_source",
            "discrepancy_ids",
            "answer_raw",
            "answer",
            "crops",
        )
        for q in self.manifest["questions"]:
            md = (CONTENT_REPO / q["md_path"]).read_text(encoding="utf-8")
            m = re.match(
                r"^---\n(.*?)\n---\n\n### Prompt\n\n(.*)\n\n### Solution\n\n(.*)\n$",
                md,
                re.DOTALL,
            )
            self.assertIsNotNone(m, f"bad markdown layout: {q['id']}")
            fm = yaml.safe_load(m.group(1))
            for k in keys:
                self.assertEqual(fm.get(k), q.get(k), f"{q['id']} mismatch on {k}")
            if q["repeat_of"]:
                self.assertEqual(fm.get("repeat_of"), q["repeat_of"])
            else:
                self.assertNotIn("repeat_of", fm)


@unittest.skipUnless(HAS_CORPUS, "gate-pyq/ absent (gitignored local corpus)")
class TestImportWithCorpus(unittest.TestCase):
    def _run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(TOOLS_DIR / "import_nlplug.py"), *args],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )

    def test_determinism_and_canonical_match_with_content_repo(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out_a = Path(td) / "a"
            out_b = Path(td) / "b"
            for out in (out_a, out_b):
                res = self._run_cli(
                    "--gate-pyq",
                    str(GATE_PYQ),
                    "--repo",
                    str(CONTENT_REPO),
                    "--out",
                    str(out),
                )
                self.assertEqual(res.returncode, 0, res.stderr)

            man_a = (out_a / "manifest.json").read_bytes()
            man_b = (out_b / "manifest.json").read_bytes()
            man_repo = (CONTENT_REPO / "manifest.json").read_bytes()
            self.assertEqual(man_a, man_b)
            self.assertEqual(man_a, man_repo)

            files_a = sorted(p.name for p in (out_a / "questions").glob("CS-*.md"))
            files_b = sorted(p.name for p in (out_b / "questions").glob("CS-*.md"))
            self.assertEqual(files_a, files_b)
            self.assertEqual(len(files_a), 3406)
            for name in files_a:
                ba = (out_a / "questions" / name).read_bytes()
                bb = (out_b / "questions" / name).read_bytes()
                br = (CONTENT_REPO / "questions" / name).read_bytes()
                self.assertEqual(ba, bb, f"non-deterministic {name}")
                self.assertEqual(ba, br, f"drift vs committed {name}")

    def test_filtered_run_removes_stale_and_matches_pool(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "filtered"
            (out / "questions").mkdir(parents=True)
            stale = out / "questions" / "CS-1991-Q1.md"
            stale.write_text("stale", encoding="utf-8")

            res = self._run_cli(
                "--gate-pyq",
                str(GATE_PYQ),
                "--repo",
                str(CONTENT_REPO),
                "--out",
                str(out),
                "--year-min",
                "2020",
                "--official-only",
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertFalse(stale.exists())
            files = sorted((out / "questions").glob("CS-*.md"))
            self.assertEqual(len(files), 664)
            manifest = imp.load_json(out / "manifest.json")
            self.assertEqual(manifest["counts"]["questions"], 664)
            for q in manifest["questions"]:
                self.assertGreaterEqual(q["year"], 2020)
                self.assertEqual(q["answer_source"], "OFFICIAL")
                self.assertTrue(q["gradeable"])
                self.assertFalse(q["deprecated_2027"])

    def test_failure_is_non_destructive(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake = Path(td) / "fake_pyq"
            (fake / "data").mkdir(parents=True)
            (fake / "site-assets" / "q").mkdir(parents=True)
            (fake / "data" / "questions.json").write_text(
                json.dumps(
                    [
                        {
                            "question_id": "CS-2025-S1-Q1",
                            "paper_id": "CS-2025-S1",
                            "source_question_number": "1",
                            "subject": "01-digital-logic",
                            "question_text": "p",
                            "question_type": "MCQ",
                            "marks": 1,
                            "solution": "s",
                            "official_answer": "A",
                            "verification_status": "official_key_matched",
                        }
                    ]
                ),
                encoding="utf-8",
            )
            (fake / "data" / "topics.json").write_text(
                json.dumps(
                    {"01-digital-logic": {"assign": {"CS-2025-S1-Q1": "no-such-slug"}}}
                ),
                encoding="utf-8",
            )
            (fake / "data" / "syllabus.json").write_text("{}", encoding="utf-8")
            (fake / "site-assets" / "q" / "manifest.json").write_text(
                "{}", encoding="utf-8"
            )

            out = Path(td) / "out"
            (out / "questions").mkdir(parents=True)
            sentinel = out / "questions" / "CS-1991-Q1.md"
            sentinel.write_text("keep-me", encoding="utf-8")

            res = self._run_cli(
                "--gate-pyq",
                str(fake),
                "--repo",
                str(CONTENT_REPO),
                "--out",
                str(out),
                "--skip-corpus-assertions",
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertTrue(sentinel.is_file())
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep-me")

    def test_synthetic_fixture_collisions_multicrop_and_override(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake = Path(td) / "syn"
            (fake / "data").mkdir(parents=True)
            img_dir = fake / "site-assets" / "q"
            img_dir.mkdir(parents=True)
            b1 = b"RIFF\x04\x00\x00\x00WEBP1"
            b2 = b"RIFF\x04\x00\x00\x00WEBP2"
            (img_dir / "q1-1.webp").write_bytes(b1)
            (img_dir / "q1-2.webp").write_bytes(b2)

            rows = [
                {
                    "question_id": "CS-2025-S1-Q9",
                    "paper_id": "CS-2025-S1",
                    "source_question_number": "9",
                    "subject": "04-data-structures",
                    "question_text": "ds hash",
                    "question_type": "MCQ",
                    "marks": 2,
                    "solution": "sol",
                    "official_answer": "B",
                    "verification_status": "official_key_matched",
                    "question_title": None,
                },
                {
                    "question_id": "CS-2025-S1-Q10",
                    "paper_id": "CS-2025-S1",
                    "source_question_number": "10",
                    "subject": "07-compiler-design",
                    "question_text": "liveness",
                    "question_type": "MSQ",
                    "marks": 1,
                    "solution": "sol",
                    "official_answer": "A; C",
                    "verification_status": "official_key_matched",
                    "question_title": "Liveness",
                },
            ]
            (fake / "data" / "questions.json").write_text(
                json.dumps(rows), encoding="utf-8"
            )
            (fake / "data" / "topics.json").write_text(
                json.dumps(
                    {
                        "04-data-structures": {"assign": {"CS-2025-S1-Q9": "hashing"}},
                        "07-compiler-design": {
                            "assign": {"CS-2025-S1-Q10": "code-generation"}
                        },
                    }
                ),
                encoding="utf-8",
            )
            (fake / "data" / "syllabus.json").write_text(
                json.dumps(
                    {
                        "not_listed": {"07-compiler-design": {"code-generation": "x"}},
                        "questions": {"listed": {"CS-2025-S1-Q10": "override"}},
                    }
                ),
                encoding="utf-8",
            )
            (fake / "data" / "repeats.json").write_text(
                json.dumps(
                    {
                        "pairs": [
                            {
                                "a": "CS-2025-S1-Q10",
                                "b": "CS-2025-S1-Q9",
                                "status": "reviewed",
                            }
                        ]
                    }
                ),
                encoding="utf-8",
            )
            (img_dir / "manifest.json").write_text(
                json.dumps(
                    {
                        "CS-2025-S1-Q9": [{"file": "q1-2.webp"}, {"file": "q1-1.webp"}],
                        "CS-2025-S1-Q10": [{"file": "q1-1.webp"}],
                    }
                ),
                encoding="utf-8",
            )

            out = Path(td) / "out"
            res = self._run_cli(
                "--gate-pyq",
                str(fake),
                "--repo",
                str(CONTENT_REPO),
                "--out",
                str(out),
                "--skip-corpus-assertions",
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            m = imp.load_json(out / "manifest.json")
            by_id = {q["id"]: q for q in m["questions"]}
            self.assertEqual(
                by_id["CS-2025-S1-Q9"]["search_title"], "GATE CS-2025-S1 Q9"
            )
            self.assertAlmostEqual(
                by_id["CS-2025-S1-Q9"]["neg_marks"], -2.0 / 3.0, places=9
            )
            self.assertEqual(
                by_id["CS-2025-S1-Q9"]["crops"],
                [hashlib.sha256(b2).hexdigest(), hashlib.sha256(b1).hexdigest()],
            )
            self.assertFalse(by_id["CS-2025-S1-Q10"]["deprecated_2027"])
            self.assertEqual(by_id["CS-2025-S1-Q10"]["repeat_of"], "CS-2025-S1-Q9")

    def test_all_assets_webp_magic_hash_and_upstream_bodies(self) -> None:
        m = imp.load_json(CONTENT_REPO / "manifest.json")
        crop_dir = GATE_PYQ / "site-assets" / "q"
        for digest, meta in m["assets"].items():
            raw = (crop_dir / meta["file"]).read_bytes()
            self.assertEqual(len(raw), meta["bytes"])
            self.assertEqual(hashlib.sha256(raw).hexdigest(), digest)
            self.assertEqual(raw[:4], b"RIFF", f"{meta['file']} not RIFF")
            self.assertEqual(raw[8:12], b"WEBP", f"{meta['file']} not WEBP")

        upstream = {
            r["question_id"]: r
            for r in imp.load_json(GATE_PYQ / "data" / "questions.json")
        }
        crop_manifest = imp.load_json(crop_dir / "manifest.json")
        for q in m["questions"]:
            up = upstream[q["id"]]
            expected_crops = [
                hashlib.sha256((crop_dir / c["file"]).read_bytes()).hexdigest()
                for c in crop_manifest.get(q["id"], [])
            ]
            self.assertEqual(q["crops"], expected_crops)
            md = (CONTENT_REPO / q["md_path"]).read_text(encoding="utf-8")
            match = re.match(
                r"^---\n.*?\n---\n\n### Prompt\n\n(.*)\n\n### Solution\n\n(.*)\n$",
                md,
                re.DOTALL,
            )
            self.assertIsNotNone(match)
            self.assertEqual(match.group(1), up["question_text"].strip())
            self.assertEqual(match.group(2), up["solution"].strip())


if __name__ == "__main__":
    unittest.main()
