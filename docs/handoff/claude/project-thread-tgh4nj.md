# Handoff: lane B of evolution wave 2 (W2-06 first)

## Goal

Evolution wave 2, lane B: W2-06 (permissions by verb, domain and reach), then W2-07,
W2-08, W2-11, W2-12, W2-13, W2-28, W2-33, W2-35. One pull request at a time; this lane
owns the database migrations of wave 2. Done for W2-06: items 40 to 49 of
`docs/specs/operations/staff-profiles.md` run, and no profile loses a screen.

## Done

- The record of the screens every combination of the six broad permissions opened before
  the split: `crates/elzevir/tests/snapshots/screens-before-w2-06.txt` (recorded on main
  77e8db3, never re-recorded), with the test `entries::split` that compares after.

## Next

1. W2-06 PR 1: circulation and fines split (operate the desk, manage restrictions, back
   office of circulation; receive a payment, write off), migration, checks, labels.
2. W2-06 PR 2: patrons and administration split.
3. W2-06 PR 3: reach by branch. PR 4: Koha switch by sub-permissions with the oracle.

## Decisions

- The card's slices (PR 1 enum + migration + test, PR 2 commands and pages) are cut by
  domain instead, so that no PR leaves a box on the profiles page that allows nothing
  (staff-profiles.md item 41, interface §22 item 13). Stated in each PR.
- The broad names are deleted from storage by the migration and the new ones inserted;
  the rewind gives the broad name back to whoever holds any of its parts.

## Dead ends

## How to check

`cargo nextest run -p elzevir --test patrons split` (about 90 s) and the checks of
CLAUDE.md. Build with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0`.
