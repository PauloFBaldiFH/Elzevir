# Handoff: W2-22 PR 2 (collecting past holds by barcode)

## Goal
Lane R, card W2-22 PR 2: read the barcode of an Item past its pickup day on the list of
waiting holds; the hold is cancelled and the line says where the Item goes
(holds.md, items 37 to 40).

## Done
Spec, app (`CollectWaitingHold`, `CollectedDestination::of`), store (`waiting_holds::collect`),
web (`waiting_holds/collect.rs`), Fluent, test `crates/elzevir/tests/waiting_holds_collect/mod.rs`.

## Next
Checks, merge origin/main, delete this file, open the PR ready.

## Decisions
- Only holds past the last day are collected; others are refused, so a scan never takes a
  hold from a patron still in time.
- The next hold is not set aside here, as in Koha: the check-in does it.

## How to check
`cargo test -p elzevir --test waiting_holds_page`
