# Handoff: step 4p blind run, predictions

## Goal
Commit the predictions of the frozen engine on the blind holdout dump before
the answer key is requested. Done when the predictions, the conversion counts
and the input digest are on a draft PR.

## Done
- Engine check: key path unchanged since `335f0408a`; baseline reproduces the
  "After ADR 0022" numbers on a build of `31d0b7ab0`.

## Next
1. Commit `holdout/blind-1/` (predictions, conversion counts) and the section
   in `holdout.md`; open the draft PR.
2. After the PR exists, ask for `gabarito.json` (through the main chat).
3. Score in a later PR; do not change the engine or scripts in between.
4. Delete this file in the last commit.

## Decisions
- The dump itself is not committed; its SHA-256 is.
- No profile, no tuning, no manual reading of relations.

## Dead ends
- None.

## How to check
`sha256sum dump.sql`, then the commands in the new `holdout.md` section.
