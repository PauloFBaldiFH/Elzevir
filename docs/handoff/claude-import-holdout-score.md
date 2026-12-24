# Handoff: step 4p blind run, score

## Goal
Score the committed blind-run predictions (PR 1854) against the answer key
and record key and relation precision and recall, labor saved and the
orphan bands in `holdout.md`. Stacked on PR 1854. No engine change.

## Done
- Branch from `claude/import-holdout-predictions` (`8ddc90dee`).

## Next
1. Commit `blind-1/gabarito.json` and an evaluation script that restores the
   composite column names the frozen `keys.py predict` drops.
2. Score, write the results section, open the draft PR.
3. Delete this file in the last commit.

## Decisions
- Frozen scripts and engine stay untouched; the new script only re-reads the
  same engine output and proves its projection equals the committed file.

## Dead ends
- Scoring the committed file directly: composite pairs collide with
  single-column pairs of the same first columns.

## How to check
Commands in the "Blind run 1: score" section of `holdout.md`.
