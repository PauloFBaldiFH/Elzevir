# Handoff: import holdout freeze (step 4p)

## Goal
Freeze the engine, thresholds and tooling for the step 4p holdout, and record
a non-blind baseline on the development samples, before the holdout data
arrives. Done when the protocol, scripts and baseline are on a draft PR.

## Done
- Branch created from `origin/main` 4f3ac3ac7.

## Next
1. Add `docs/evidence/import-v4/holdout/` with the conversion and scoring
   scripts and the hand-labelled oracles.
2. Add `docs/evidence/import-v4/holdout.md` with the protocol and baseline.
3. Link it from the evidence README, run `cargo xtask ci`, open the draft PR.
4. Delete this file in the last commit.

## Decisions
- Key discovery runs on CSV conversions of SQL dumps, because `sql-values`
  only counts and has no key discovery.
- Every profile disabled; predictions are committed before the answer key
  is revealed.

## Dead ends
- None yet.

## How to check
`python3 -I docs/evidence/import-v4/holdout/score.py --help` and the commands
in `docs/evidence/import-v4/holdout.md`.
