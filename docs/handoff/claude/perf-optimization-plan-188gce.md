# Handoff: memory and CPU optimization, step 2 (facet counting)

## Goal

Paulo's optimization plan of 2026-12-16, one draft pull request per step, each with the
same measurements before and after in
[`docs/performance/2026-12-otimizacao.md`](../../performance/2026-12-otimizacao.md).
Steps 0 and 1 are on `main` (pull requests 1119, 1128, 1137 and 1148). This branch
carries step 2: facet counting whose cost does not grow with the number of distinct
values, with the same counts.

Done when the equality test passes, the report has the "Step 2" section, and every check
in `CLAUDE.md` passes.

## Done

- `test(search): compare facet counts of a fixed catalog value by value`:
  `crates/elzevir-search/src/facets_tests.rs`, written and passing before the counting
  changed.
- `perf(search)` commits: `crates/elzevir-search/src/facets.rs` counts by term ordinal
  per segment and adds segments up by numbered values (`FacetTerms`), with pooled
  buffers and a top-20 selection.
- Report section "Step 2" with both catalogs measured. Draft pull request 1168.

## Next

1. Step 3 of the plan: no product code; run `scripts/perf/load.py` and the stage bench on
   both catalogs with steps 1 and 2 and publish the tables.
2. Steps 4 to 9 in the plan's order, one pull request each.

## Decisions

- Counts stay exactly as before, including a heading written twice in one document
  counting twice (pinned by `a_heading_written_twice_in_one_document_counts_twice`).
  Changing that is Paulo's decision and a separate pull request.
- Facet values keep their numbers while the server runs; only the per-segment tables of
  dropped segments are freed. Resetting would need every search in flight to finish
  first.
- The merge policy keeps its cap of 64 000 documents per segment.

## Dead ends

- Merging the segments' dictionaries in term order for every search (one cursor per
  segment): correct, but 276 ms and 82 MB for a broad search of a million records in 25
  segments. Reading dictionaries per request is what costs.
- A map of counters per segment before turning dense: 21.8 MB per broad search; a plain
  list of the ordinals seen asks for 4.5 MB.

## How to check

```sh
cargo test -p elzevir-search --lib facets
ELZEVIR_BENCH_DIR=/tmp/bench/1m ELZEVIR_BENCH_RECORDS=1000000 ELZEVIR_BENCH_TERMS=distinct \
  cargo bench -p elzevir --bench search_stages
ELZEVIR_BENCH_DIR=/tmp/bench/1m cargo bench -p elzevir --bench search_stages --features alloc-count
```
