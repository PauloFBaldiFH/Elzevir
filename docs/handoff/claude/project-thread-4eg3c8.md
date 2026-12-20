# Handoff: lane 4 of evolution wave 1 (W1-20, W1-4, W1-3, W1-16)

Branch `claude/project-thread-4eg3c8`. One draft PR at a time; Paulo marks ready and merges.
After each merge the branch restarts from `origin/main` for the next item.

## Goal

Lane D of evolution wave 1, in this order, each closing at N2 (doc 03, "Evolution wave 1"):

1. **W1-20** (finding the patron). PR 1: exact identifiers (card, former card, CPF) before
   the search by part of a name, with the measurement kept as a bench. PR 2: true total,
   paging, arrow keys.
2. **W1-4** honest rules screen (12 kinds hidden, 7 marked "stored, no effect yet", 38 with effect).
3. **W1-3** the cutover report says what will have no effect.
4. **W1-16** holds waiting for pickup as a work list.

No database migration in any of them (ask the coordinator first if one seems needed).

## Done

- (W1-20 PR 1) spec item 10 updated; store test `an_exact_card_number_or_cpf_wins_over_part_of_another_patrons_name`
  (fails on main, passes now); `SEARCH` split into `SEARCH_EXACT` and `SEARCH_NAMES`; bench
  `patron_search` (card, former card, CPF: 5 to 6 us p50 at 1k, 20k and 100k patrons; rare name
  0.5 ms, 9.6 ms, 122 ms, left for W2-08); ignored measurement `p3_measure_staff_pages` (own file, `patrons.rs` would pass 3,000 lines).

## Next

1. W1-20 PR 1: run `p3_measure_staff_pages` in release, run all checks, remove this file, present the PR.
2. W1-20 PR 2: true total, paging in the address, arrow keys on the list (web test: 120 matches say 120, the 51st reachable).

## Decisions

- Additional field values stay in the second step even when compared whole: they have no
  unique index and are not identifiers.

## Dead ends

- None yet.

## How to check

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo nextest run -p elzevir-store --test patrons
cargo bench -p elzevir-store --bench patron_search
cargo test --release -p elzevir --test patron_search_measure -- --ignored --nocapture
```
