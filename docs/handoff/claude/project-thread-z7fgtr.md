# Handoff: evolution sub-wave 1.0, item W1-1 (public visibility decided by the database)

## Goal

Item W1-1 of the evolution roadmap (doc 03, "Evolution wave 1"): an Instance the staff
hide leaves every public path at once (search, total, facets, record page, REST API, SRU,
Z39.50, OAI-PMH, guided discovery), before the indexer catches up. Exit class N2. Done
when the Pass 1 probe `p1_j2`, inverted, passes with the index pending and with the index
up to date (`crates/elzevir/tests/opac_visibility.rs`), and the `opac` bench shows no
regression past the budget (p95 under 100 ms per page at 100k records).

The sub-wave continues on this branch, one pull request at a time, each after the
previous one merges: W1-17, W1-18, W1-19, W1-2. The lane prompt is outside the
repository (Pass 4 reports); the cards are in doc 03.

## Done

- Spec: `docs/specs/catalog/opac-visibility.md` item 7 and parity note;
  `docs/specs/opac/search-and-record.md` item 2a.
- Port `OpacVisibility` (`elzevir-app/src/search.rs`), implemented by the store
  (`elzevir-store/src/effects.rs`, with unit tests for the window and its fallback).
- `TantivyIndex::follow_visibility`; every public query reads `Seen` before its searcher
  (`elzevir-search/src/lib.rs`, `among.rs`, `browse.rs`, `carousel.rs`, `fields.rs`); the
  facet caches are skipped while the database hides more than the index knows.
- Wired in the server (`crates/elzevir/src/main.rs`) and the `opac` bench.

## Next

1. Run the checks of CLAUDE.md, the new test file, and the `opac` bench at 100k records
   with and without `follow_visibility`; put the numbers in the pull request.
2. Delete this file in the last commit; keep the pull request a draft for Paulo.

## Decisions

- The database check reads only the outbox window after the newest searcher's cursor
  (cheap: a primary key range), with a fallback to every hidden Instance past 4,096
  waiting effects. No migration (the lane forbids one), so no index on `opac_hidden`.
- The cursor is stored in an atomic after each reload, and `seen` is read before the
  searcher, so the searcher always holds at least the changes up to that cursor.
- Showing an Instance again waits for the indexer (fail closed).

## Dead ends

- Passing the exclusion through `SearchScope` or `SearchQuery`: ripples through 160
  call sites; the index holding the port keeps the change at its single choke point
  (`scoped`).

## How to check

```sh
cargo nextest run -p elzevir --test opac_visibility
cargo nextest run -p elzevir-store effects
ELZEVIR_BENCH_RECORDS=100000 cargo bench -p elzevir --bench opac
```
