# 03 — Content pipeline (`gate-pyq` → `content.db`)

Build-time only, on desktop. **No LLM, no API keys, no PDF parsing, no network.**

## Inputs (read-only, inside `gate-pyq/`)

| File | Role |
|---|---|
| `data/questions.json` | 3,406 records, 1991–2026, 46 papers; `question_text`, `solution`, `official_answer`, `derived_answer`, `verification_status`, `discrepancy_ids`. Note: `question_title` is empty/null on 1,040 records (`974` of `official_key_matched`). |
| `data/topics.json` | Nested per subject: `topics.json[subject]["assign"]` maps `question_id -> topic_slug`. **4 slugs collide across subjects** (`other`, `arithmetic`, `hashing`, `complexity`). |
| `data/syllabus.json` | GATE 2027 syllabus classification: topic-level `not_listed[subject][slug]` (114 Qs) + per-question `questions.not_listed` (52 Qs) / `questions.borderline` (8 Qs) / `questions.listed` (1 override: `CS-2025-S1-Q13`). |
| `data/repeats.json` | 70 source-reviewed repeated-question pairs (ingested as optional `repeat_of` frontmatter/manifest metadata; 36 later→earlier links in T2). |
| `data/display-answers.json`, `papers.json`, `problem-patterns.json`, `DISCREPANCIES.md` | Optional local extras (54 display answers, 46 paper records, 376 pattern groups, 145 KB discrepancy notes). |
| `site-assets/q/` | 4,351 `.webp` crops (~122.6 MB; 3,871 unique SHA-256 → 480 duplicates auto-deduped) + `manifest.json`. Zero missing crops across 3,406 Qs; 731 Qs have 2–5 crops. |

## Field mapping

| `content.db` | Upstream |
|---|---|
| `questions.id` | `question_id` |
| `questions.year`, `source_label` | `paper_id`, `source_question_number` |
| `questions.topic_id` | `subject` + `topics.json[subject]["assign"]` via subject-qualified `topic_aliases.yaml` (`subject/slug`) → 54-node active DAG (+2 deprecated) |
| `questions.q_type` | `question_type`: `MCQ`/`MSQ`/`NAT` kept; legacy descriptive/fill-in/matching marked non-graded |
| `questions.marks`, `neg_marks` | `marks` (1/2 for graded pool); `-1/3` or `-2/3` for MCQ, `0` otherwise |
| `questions.answer_json` | Parsed `official_answer` (or `derived_answer` for `DERIVED` tier) |
| `questions.prompt_ast` | All `AssetImage{crop_id}` entries in `site-assets/q/manifest.json` order, then `Paragraph{question_text}` — images primary |
| `questions.solution_ast` | `solution` compiled to AST blocks (upstream has zero LaTeX; only 12 code blocks and 2 tables) |
| `questions.deprecated_2027` | `(qid in questions.not_listed OR (subject, slug) in syllabus.json.not_listed) AND qid not in questions.listed` (`165` Qs). **Do NOT use `subject == "excluded"`** (that equals all 238 `13-other-topics` Qs, trapping 176 in-syllabus Engineering Math Qs!). |
| `questions.answer_source` | Tier (see below); `questions.gradeable` is 1 only for `OFFICIAL` MCQ/MSQ/NAT with marks 1/2, 0 otherwise. Legacy upstream types (descriptive, fill-in, matching, etc.) and NULL marks are retained per D10 via relaxed `content.questions` CHECKs. |
| `assets` | `site-assets/q/` WebP crops referenced by `manifest.json`, SHA-256 addressed; store `.webp` as `encoding = 'raw'` (`gzip-6` only achieves ~99.1% on sample WebPs) and reserve `zstd` for compressible future assets. **Compute SHA-256 from WebP file bytes** — upstream `crop_sha256` is not the byte hash (3,917 distinct vs 3,871 real duplicates). |
| `search_fts` | `question_text`, `solution`, `question_title` (fallback: `source_label` / `question_id` when empty), source label |

## Answer tiers

| Tier | Rule | Graded by default? |
|---|---|---|
| `EXCLUDED` | `deprecated_2027 == true` via `syllabus.json` (`165` Qs; `64` overlap `official_key_matched`, `6` in 2020–2026) | No — `deprecated_2027 = true` |
| `DISCREPANCY` | `discrepancy_ids` non-empty or `verification_status == 'discrepancy_open'` (`490` catalogued upstream; `23` overlap `EXCLUDED`, leaving **`467`** in the `DISCREPANCY` tier; `10` overlap `official_key_matched`, `9` in 2020–2026) | No — show official key + derivation side by side |
| `OFFICIAL` | `official_answer != null` AND `!is_mta(official_answer)` AND `verification_status == 'official_key_matched'` (`1,505` clean Qs; `664` in 2020–2026; excludes `CS-2023-Q2` which is `MTA`) | Yes |
| `DERIVED` | `derived_answer` only (mostly 1991–2010) | Opt-in, badge shown |

## Answer parsing

- **MCQ**: `A`–`D` or dual key `C OR D` → `{"mode":"mcq","alternatives":[idx,...]}`; `MTA` / `Marks to All` → skip from graded pool (`gate_domain::is_mta`).
- **MSQ**: `A;C` or `A, C, D or C, D` → `{"mode":"msq","alternatives":[mask,...]}`.
- **NAT**: `13.3 to 13.3 OR 13.5 to 13.5`, `11.0 : 11.0`, `26 to26`, `-11.0 : -11.0` → `{"mode":"nat","ranges":[[lo,hi],...]}`.

`gate_domain::parse_official_answer` is regression-tested against all 1,690 upstream official answers (1,680 gradeable + 10 MTA).

## T2 output contract

- `content_repo/questions/<question_id>.md` (3,406 files): YAML frontmatter with all fields above + `### Prompt` and `### Solution` sections. Human-readable mirror; generated files are excluded from markdownlint.
- `content_repo/manifest.json` (2.4 MB): machine-readable index consumed by `gate_pack` (T3) with `schema_ver`, `source` SHA-256 fingerprints (`questions`, `syllabus`, `topics`, `crop_manifest`, `repeats`, `syllabus.yaml`, `topic_aliases.yaml`), `counts`, `assets` (`sha256 -> {file, mime_type, encoding, bytes}`), and `questions` array (including `crops` SHA-256 list in manifest order, `answer`, `derived_answer`, `repeat_of`, `search_title`, `md_path`).
- `content_repo/ocr_fts_tokens.json` (`115.8 KiB`, optional, generated by `tools/enrich_fts_from_indra.py`): deduplicated, sanitized novel searchable tokens derived strictly from local `indra-ocr` output over `gate-pyq/site-assets/q/*.webp` (`1,500` `2011–2026` questions, `10,472` tokens; zero `clean/` data). Appended solely to `search_fts.body` and hashed into `content_ver`; WebP prompts and collapsible transcripts remain untouched.

Run `python3 tools/import_nlplug.py` (requires PyYAML; full corpus, deterministic/idempotent, validates before replacing output). `--repo` sets the schema YAML input directory (default `content_repo`), `--out` sets generated output directory; `--year-min`, `--official-only`, and `--skip-corpus-assertions` filter or test the importer safely. Each new `CS-*.md` file in `--out/questions` is written atomically via temp file + `fsync` + `os.replace` first, and stale `CS-*.md` files not in the new set are removed only afterward; `manifest.json` is also written atomically. `content_repo/questions/**` is excluded from markdownlint so generated output stays canonical.

## Compilation

`gate-pack` enforces: DAG cycle-free (`petgraph::algo::toposort`), active weights sum 100, answer spec matches `q_type`, every asset resolves, FTS5 populated, `pack_manifest.json` with SHA-256.
