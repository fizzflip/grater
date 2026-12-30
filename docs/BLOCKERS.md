# Blockers log

Any task exceeding its timebox or hitting an unresolved issue is recorded here, then
execution moves to the next independent task.

## Resolved T2/T3 readiness notes (logged during T0–T1 verification & repo audit)

All items below were resolved in T2 (`0670f0e`) and T3 (`fe9af03`); kept here as historical corpus invariants so future changes do not regress them:

1. **CRITICAL — `subject == "excluded"` traps 176 in-syllabus Engineering Math questions:** `subject == "excluded"` (238 Qs) is identical to `topics.json["13-other-topics"]` (symmetric diff = 0). It contains `linear-algebra` (79), `calculus` (60), `probability-statistics` (32), and `other` (5) — 108 `official_key_matched`, 53 from 2020–2026 (~5.5 marks of GATE CS 2027). Use `gate-pyq/data/syllabus.json` instead: `(topic_not_listed [114] ∪ questions.not_listed [52]) \ questions.listed [1: CS-2025-S1-Q13]` = **165** truly excluded questions.
2. **4 colliding topic slugs across subjects:** `other` (11 subjects), `arithmetic` (`02-coa` vs `11-ga`), `hashing` (`04-ds` vs `05-alg`), and `complexity` (`05-alg` vs `06-toc`). Resolved in `topic_aliases.yaml` using subject-qualified `subject/slug` keys (**119** `topic_overrides`, **100% coverage**; `13` `subject_defaults` entries remain unused).
3. **`gate-pyq/data/topics.json` nesting:** `assign` is nested per subject (`topics.json[subject]["assign"]`), not top-level.
4. **`CS-2023-Q2` is `official_key_matched` + `MTA`:** `classify_tier` must check `is_mta` before assigning `OFFICIAL`.
5. **`official_key_matched` overlaps (1,580 total; 680 in 2020–2026):** 64 overlap `syllabus.json` exclusions (6 in 2020–2026), 10 overlap `discrepancy_ids` (9 in 2020–2026), and 1 is `CS-2023-Q2` (`MTA`), leaving **1,505** clean overall (**664** clean in 2020–2026). Separately, `490` upstream discrepancy records minus `23` overlapping `EXCLUDED` yields **`467`** in the `DISCREPANCY` tier.
6. **Multi-crop `.webp` assets + `manifest.json`:** All 4,351 upstream crop files are `.webp` (122.6 MB raw; 3,871 unique SHA-256 → 480 duplicates auto-deduped; gzip-6 yields ~99.1%, so store as `encoding='raw'` in the compiled pack). Zero questions lack a crop; 731 questions have 2–5 crops (`2:545, 3:162, 4:20, 5:4`). Use `site-assets/q/manifest.json` for deterministic crop order and emit all crops in `prompt_ast`. (The compiled `hybrid_gray_l15_86_p6_vp8l` pack is `61.3 MB` split: `14.30 MB` `content.db` + `47.05 MB` `assets.bin`.)
7. **Empty `question_title` fallback:** 1,040 of 3,406 questions (974 of `official_key_matched`) have null/empty `question_title`; fall back to `source_label` / `question_id` in `search_fts`.
8. **`repeats.json` ingested in T2:** `gate-pyq/data/repeats.json` contains 70 source-reviewed repeated-question pairs; T2 emits optional `repeat_of` metadata (`36` later→earlier links in `content_repo/manifest.json`).
9. **Zero LaTeX in upstream corpus:** `gate-pyq/data/questions.json` has 0 occurrences of `\begin{array}`, `\[`, `\(`, `$$`, HTML, or Markdown images (only 12 fenced code blocks and 2 tables). `flutter_svg` was trimmed for MVRL; `flutter_math_fork` was later added strictly for authored `concept_cards` LaTeX formulas.
10. **Non-interactive toolchain note:** `devenv` is not on `PATH` in non-interactive shells; use `PATH="$PWD/.devenv/profile/bin:$PATH"` and `TMPDIR="$PWD/target/test-tmp"`.
