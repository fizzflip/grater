# 08 — Post-MVRL roadmap (parked until after Feb 2027)

Nothing here starts before T8 completes and the February exam is over. Each item is a separate task with its own spec.

1. **Full 3-Hour CBT Mock Runner** — 65-question GA + Core CS paper, 5-state IITM palette, accumulated per-question time, resumable `state_json`. Reference: `gate-pyq` site's mock generator (`templates/site/page.html`) and the design doc §7 Part 2.
2. **Parameterized Offline NAT Generators** — 5–15 seeded `ChaCha8Rng` templates (cache mapping, pipeline CPI, paging/SRTF, CIDR/window, eigenvalues); wire `gen:` items into grading + FSRS (design doc §7 Part 1).
3. **Vector Scratchpad** — `perfect_freehand` + 0..4095 delta-varint + zstd in a dedicated `attempt_scratchpads` table, isolated from sync replay (design doc §8 Part 1).
4. **Mistake Notebook Extensions** — saved rough-work vector replay (basic Mistakes & History screen with error-tag filters, `Due now` filter, and 1-tap re-drill already shipped in v0.1.0–v0.2.0; design doc §8 Part 2/4).
5. **Question Hints UI** — author/populate `questions.hints_ast` (currently `NULL` across all 3,406 upstream questions) and add hint reveal UI in `SprintRunnerScreen`.
6. **Cloudflare R2 Chunk Sync** — SigV4 `ChunkStore`, `.jsonl.zst` batches, deterministic replay with `fsrs_states` convergence test (design doc §6 Part 2). Alternative: private GitHub repo behind the same `ChunkStore` trait.
7. **Remaining Concept Cards + Cloze Formulas** — expand beyond the initial top-10 high-weight CS topics in `content_repo/cards/` to all 54 active topics (2-hop prerequisite remediation and live-data quick-revision drawer already shipped).
8. **FSRS-7 Personal Parameter Optimization** — `CardPrefixes` optimizer after ~400 reviews, stored in `user_prefs`.
9. **Second Paper (DA) / Multi-branch** — reintroduce `scope`, `da_weight`, `papers_mask`, `code_py`; shared-topic credit propagation.
10. **Optional Online AI / Anki `.apkg` Export / Additional platforms (macOS, iOS)** (portable Windows x64 EXE bundle already ships via CI).
11. **Printable / Exportable Last-Day Revision Sheet (A4 HTML / Markdown)** — deferred deliverable combining weak topics, false-mastery watchlist, bookmarks/notes, and `concept_cards` into a print-ready A4 sheet.
12. **Empirical Question Difficulty Tags** — replace uniform upstream `difficulty = 3` with accuracy/speed-derived bands once enough personal/aggregate attempts exist.
