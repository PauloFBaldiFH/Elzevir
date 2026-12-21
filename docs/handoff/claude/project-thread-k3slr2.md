# Handoff: W2-20 PR 3 (`decreaseloanholds`)

## Goal

Evolution item W2-20, PR 3: the shorter loan when holds wait (Koha `checkHighHolds`), the
rule `decreaseloanholds` and the five preferences as library choices. Chain: 3a domain
rule + oracle (this branch now); 3b migration 231 (agreed with coordination, after W1-8d's
230) + choice types whole number and option set + five choices in group "Holds and loan
period"; 3c checkout confirmation (`HIGHHOLDS`, "do not shorten"), SIP2, card warning,
`rule_effect` Decides, inverted probe. Spec: `docs/specs/circulation/high-holds.md`.

## Done

- `crates/elzevir-domain/src/high_holds.rs` and tests, oracle
  `tools/koha-parity/high_holds.pl`, recording `high_holds/koha-high-holds-oracle.tsv`.

## Next

1. Checks, open PR 3a. 2. PR 3b. 3. PR 3c.

## Decisions

- The same-length shorter loan counts as shorter (Koha keeps seconds on the own due
  date); reproduced and specified.
- The store's "holdable" for the dynamic count is `hold.rs` `check_item` with no holds
  (Koha `ignore_hold_counts`); the oracle counts lost, ordered and damaged as holdable.

## How to check

`cargo test -p elzevir-domain high_holds`.
