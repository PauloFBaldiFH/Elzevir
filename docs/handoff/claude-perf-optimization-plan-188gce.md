# Handoff: memory and CPU optimization, step 0 (measurement)

## Goal

Paulo's optimization plan (2026-12-16) reduces the server's memory and CPU without changing
what users see or what searches return. It runs as one pull request per step, in order.
This branch is step 0: a reproducible measurement and its baseline. Done means the stage
bench, the two load batteries and `docs/performance/2026-12-otimizacao.md` with the
baseline of the synthetic catalogs are on `main`.

The later steps, each on this same branch name restarted from `main` after the previous
one merges: 1 cap blocking threads and concurrent searches; 2 facet counting that does not
grow with distinct terms; 3 measure again at scale; 4 `MIMALLOC_PURGE_DELAY`; 5 skip
work an htmx answer does not show, cache code tables; 6 facet cache per query; 7 lighter
staff listing; 8 HTTP compression and cache headers; 9 index writer budget in server mode.

## Done

See the commits of this branch.

## Next

1. Add to `docs/performance/2026-12-otimizacao.md` what its "Still to add" list names:
   `load.py` on both synthetic catalogs and allocations at a million records. The stage
   tables of both catalogs are in.
2. Paulo runs the batteries on the real catalog (his PC and the oracle container) and the
   numbers are added to the report.

## Decisions

- The shared catalog builder lives in `crates/elzevir/benches/catalog/mod.rs`; the `opac`
  bench keeps its behavior by default (`ELZEVIR_BENCH_TERMS` unset).
- Dictionary sizes are read in the bench through a second, read-only Tantivy reader, so no
  product code changes in this step.
- The report is in English (repository rule); its file name is the one the plan gives.

## Dead ends

- The first push cited `docs/performance/2026-12-otimizacao.md` before the file existed;
  `cargo xtask ci` (check-links) fails on a cited path that is missing.
- 300 runs of every stage at a million records would take over an hour; slow stages now
  stop at 20 runs after 8 seconds.

## How to check

```sh
ELZEVIR_BENCH_RECORDS=20000 ELZEVIR_BENCH_TERMS=distinct ELZEVIR_BENCH_DIR=/tmp/bench-20k \
  cargo bench -p elzevir --bench search_stages
ELZEVIR_BENCH_DIR=/tmp/bench-20k cargo bench -p elzevir --bench search_stages --features alloc-count
python3 -I scripts/perf/load.py --base http://127.0.0.1:7399
```
