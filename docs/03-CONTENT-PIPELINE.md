# 03 — Content pipeline (`gate-pyq` → `content.db`)

Build-time only, on desktop. **No LLM, no API keys, no PDF parsing, no network.**

## Inputs (read-only, inside `gate-pyq/`)

| File | Role |
|---|---|
| `data/questions.json` | 3,406 records, 1991–2026, 46 papers; `question_text`, `solution`, `official_answer`, `derived_answer`, `verification_status`, `discrepancy_ids`. |
| `data/topics.json` | Per-subject topic slugs and `assign` map: `question_id -> topic_slug`. |
| `data/syllabus.json` | GATE 2027 syllabus classification (`listed` / `borderline` / `not_listed`). |
| `site-assets/q/` | 4,352 cropped question images (~122.6 MB). |

## Field mapping

| `content.db` | Upstream |
|---|---|
| `questions.id` | `question_id` |
| `questions.year`, `source_label` | `paper_id`, `source_question_number` |
| `questions.topic_id` | `subject` + `topics.json:assign` via `topic_aliases.yaml` → 54-node DAG |
| `questions.q_type` | `question_type`: `MCQ`/`MSQ`/`NAT` kept; legacy descriptive/fill-in/matching marked non-graded |
| `questions.marks`, `neg_marks` | `marks` (1/2 for graded pool); `-1/3` or `-2/3` for MCQ, `0` otherwise |
| `questions.answer_json` | Parsed `official_answer` (or `derived_answer` for `DERIVED` tier) |
| `questions.prompt_ast` | `[AssetImage{crop_id}, Paragraph{question_text}]` — image primary |
| `questions.solution_ast` | `solution` compiled to AST blocks |
| `questions.deprecated_2027` | `subject == 'excluded'` OR syllabus `not_listed` OR DAG deprecated node |
| `questions.answer_source` | Tier (see below) |
| `assets` | `site-assets/q/{question_id}*` zstd-compressed, SHA-256 addressed |
| `search_fts` | `question_text`, `solution`, `question_title`, source label |

## Answer tiers

| Tier | Rule | Graded by default? |
|---|---|---|
| `OFFICIAL` | `official_answer != null` AND `verification_status == 'official_key_matched'` (1,580 Qs; 2020–2026 ≈ 680) | Yes |
| `DERIVED` | `derived_answer` only (mostly 1991–2010) | Opt-in, badge shown |
| `DISCREPANCY` | `discrepancy_ids` non-empty or `verification_status == 'discrepancy_open'` (≈490 Qs) | No — show official key + derivation side by side |
| `EXCLUDED` | `subject == 'excluded'` or `not_listed` (238 Qs) | No — deprecated_2027 = true |

## Answer parsing

- **MCQ**: `A`–`D` or dual key `C OR D` → `{"mode":"mcq","alternatives":[idx,...]}`; `MTA` / `Marks to All` → skip from graded pool (`gate_domain::is_mta`).
- **MSQ**: `A;C` or `A, C, D or C, D` → `{"mode":"msq","alternatives":[mask,...]}`.
- **NAT**: `13.3 to 13.3 OR 13.5 to 13.5`, `11.0 : 11.0`, `26 to26`, `-11.0 : -11.0` → `{"mode":"nat","ranges":[[lo,hi],...]}`.

`gate_domain::parse_official_answer` is regression-tested against all 1,690 upstream official answers (1,680 gradeable + 10 MTA).

## Compilation

`gate-pack` enforces: DAG cycle-free (`petgraph::algo::toposort`), active weights sum 100, answer spec matches `q_type`, every asset resolves, FTS5 populated, `pack_manifest.json` with SHA-256.
