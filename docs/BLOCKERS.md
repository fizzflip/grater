# Blockers log

Any task exceeding its timebox or hitting an unresolved issue is recorded here, then
execution moves to the next independent task.

## T2 readiness findings (logged during T0–T1 verification)

These do not block T0 or T1, but T2 (`tools/import_nlplug.py`) and `docs/03-CONTENT-PIPELINE.md` must handle them before exit:

1. **`topic_aliases.yaml` slug coverage is 23.6% (target ≥95%):** Only 20 of 106 slugs used in `gate-pyq/data/topics.json` match `topic_overrides` (804/3,406 questions). The remaining 86 slugs need alias entries before T2 passes.
2. **`gate-pyq/data/topics.json` nesting:** `assign` is nested per subject (`topics.json[subject]["assign"]`), not at the top level as phrased in `docs/03-CONTENT-PIPELINE.md`.
3. **`CS-2023-Q2` is `official_key_matched` + `MTA`:** `tools/import_nlplug.py:classify_tier` currently labels it `OFFICIAL` even though `gate_domain::is_mta("MTA")` is true and it cannot be graded.
4. **`official_key_matched` overlaps (1,580 total):** 10 rows also carry non-empty `discrepancy_ids` (e.g. `CS-2012-Q8`, `CS-2026-S1-Q56`), 133 rows have `subject == "excluded"`, and 1 row is `CS-2023-Q2` (`MTA`). Consequently, `classify_tier` currently outputs `OFFICIAL: 1438`, `DERIVED: 1259`, `DISCREPANCY: 471`, `EXCLUDED: 238` (not `1,580 OFFICIAL`).
5. **`gate-pyq/data/syllabus.json` shape:** Top-level `not_listed` has 6 subject dicts (10 excluded topic slugs), while per-question overrides live under `questions.not_listed` (52 IDs), `questions.borderline` (8 IDs), and `questions.listed` (1 ID: `CS-2025-S1-Q13`).
6. **Non-interactive toolchain note:** `devenv` is not on `PATH` in non-interactive shells, though `.devenv/profile/bin` is already materialized locally with Rust 1.99.1, `cargo-nextest`, `taplo`, `ruff`, `yamllint`, `markdownlint-cli2`, `lefthook`, `sqlite3`, and `sccache`.
