# Handoff: import step 5 ADR

## Goal
Propose ADR 0036 for step 5 of the import track (advanced review and binary
sources) for Paulo's approval. Docs only; no code before approval.

## Done
- Branch from `origin/main`.

## Next
1. Write `docs/adr/0036-import-step-5-review-and-binary-sources.md`.
2. Run `cargo xtask check-english`, open the draft PR.
3. Delete this file in the last commit.

## Decisions
- One delivery per subject; binary formats only with a layout and an oracle.

## Dead ends
- None.

## How to check
`cargo xtask check-english`.
