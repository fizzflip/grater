# 01 — MVRL specification

**MVRL = Minimum Viable Revision Loop.** The smallest app that closes `Learn → Test → Diagnose → Act` well enough to use daily for GATE CS 2027.

## Goal

Solve questions in our own app by the end of the first working week, with every attempt feeding FSRS-7 scheduling and honest diagnostics. Coding must not cannibalise revision time (D15).

## In scope

1. **Today screen** — exam countdown, time budget selector (30/60/90/120 min), daily action plan with item rationale, one "Start Sprint" CTA.
2. **Sprint runner** — question image as primary prompt + searchable paraphrased text; MCQ / MSQ / NAT input; hint; instant verdict; mandatory confidence tag (`SURE` / `FIFTY` / `GUESS`); 1-tap post-mistake error tag; worked solution.
3. **FSRS-7 scheduler** — auto-rating from `(correct, confidence, time_ratio)`; exam-countdown retention ratchet; exam clamping; question selection from decay rescue + ROI frontier + detox.
4. **Diagnostics** — negative-marking bleed, confidence calibration (with false-mastery count), ROI opportunity table, each row tappable to launch a drill.
5. **Offline content pack** — full 3,406-question corpus in `content.db`, lazily loaded; graded default pool = `OFFICIAL` tier (D7/D8).
6. **Persistence** — `user_state.db` with event log (`sync_events`) and materialized projections; survives restarts; no cloud required.

## Done criteria (T8 exit)

- `cargo test --workspace` and `flutter test` pass.
- `content.db` compiles with all 3,406 questions, FTS5 index, and question crops.
- On Linux desktop: launch app, select a budget, complete a sprint of ≥10 questions, see verdict + error tag + solution, view all three diagnostic panels, restart and see preserved state.
- Android APK builds and launches offline with the same content pack.
- All of the above with zero network and zero API keys.

## Explicit non-goals for February 2027

Full 3-hour CBT mock, parameterized NAT generators, vector scratchpad, mistake notebook UI, FTS5 library UI, R2 sync, iOS/macOS, TCS iON calculator, dual-paper CS+DA, online LLM doubt solver, Anki export, streaks/gamification. See `08-ROADMAP.md`.
