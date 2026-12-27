# 04 — Data sources, provenance and licensing

## Primary corpus: `gate-pyq/` (nlplug / GATE CS Archive)

- Site: <https://gate.nlplug.com/>
- Repository: <https://github.com/SathiyarajS/gate-pyq> (copied locally as `gate-pyq/`, **read-only**)
- Coverage: 3,406 GATE CS questions, 1991–2026, 46 papers, 13 subjects.
- Official keys: 1,690 records with `official_answer` (all 2011–2026); 1,580 `official_key_matched`.
- Solutions: all 3,406 records; independently derived, not yet formally `reviewed` (upstream README: all papers remain pending).
- Discrepancies: 490 records catalogued in `DISCREPANCIES.md` (23 overlap `EXCLUDED`, leaving **467** in the `DISCREPANCY` tier); never graded by default.
- 2027 syllabus flags: `data/syllabus.json` holds the real exclusions — topic-level `not_listed` (114 Qs), per-question `questions.not_listed` (52 Qs), `borderline` (8 Qs), and `listed` override (`CS-2025-S1-Q13`), yielding **165 excluded questions**. Note: `subject: excluded` (238 Qs) is identical to `13-other-topics` and includes **176 in-syllabus Engineering Math questions** (`linear-algebra`, `calculus`, `probability-statistics`, `other`).

## Licensing

- Upstream code: MIT.
- Upstream data, solutions, explanations, topic groupings, discrepancy notes, paraphrases, redrawn figures: **CC BY-NC-SA 4.0** (non-commercial, attribution, share-alike).
- GATE question papers, official answer keys, and cropped question images: **not covered** by either licence; original setters are the IITs/IISc organising GATE, reproduced for student study with source and year cited.

`grater` is personal and non-commercial. Credit is in `ATTRIBUTION.md`. If adapted data is ever distributed, it must carry CC BY-NC-SA 4.0.

## Why not other sources (research closed)

| Source | Finding |
|---|---|
| `GATEOverflow/GO-PDFs` | PDFs only; no JSON. |
| `khushit-shah/gater-frontend` `questions-filtered.json` | 2.49 MB, 3,161 Qs, 1987–2023, prompts/tags only, **no answers**, HTML with `\(...\)`/`\[...\]`. |
| `Dannavv/Extract-Gate-CSE-Questions` | 20 MB community scrape with `correct_option`; superseded by nlplug's curated keys + discrepancies. |
| Official IIT key PDFs | Available at `gate2027.iitm.ac.in/download` (2021–2026) and mirrored in `tglevelsmit-lab/gate-2027-prep`; superseded by nlplug's parsed keys. |
| `gate.nlplug.com` | Source of the chosen corpus; its custom paper generator is HTML/JS in the copied repo, useful as a later CBT reference. |

## Important quality caveat

`question_text` is frequently a **self-contained paraphrase**, not verbatim exam wording, and only 279 records have `source_transcription_verified: true`. We mitigate by rendering the original cropped question image as the primary prompt and using the paraphrase only for FTS5 search and accessibility fallback.
