# Handoff: optimization step 6, facet counts kept per query

Branch `claude/perf-optimization-plan-188gce`. One pull request per step of Paulo's
optimization plan; the report is `docs/performance/2026-12-otimizacao.md`.

## Goal

A repeated search counts its facets again every time: at a million records the whole
page and the live count cost about 180 to 216 ms of CPU, nearly all of it the count.
Step 6 keeps the counts of each query in a cache bounded in bytes (20 MiB), least
recently used out first, dropped when the searcher's generation changes. The key is the
trimmed text, the advanced rows, the filters, the years, the acquisition days, the scope
and the facet counted alone. Target: the facets of a repeated query in under 1 ms. Same
counts as before.

## Done

- Nothing committed yet.

## Next

1. `crates/elzevir-search/src/facet_cache.rs`: the cache, with unit tests (hit, byte
   bound, least recently used, generation).
2. Use it in `TantivyIndex::facets` (the `all` closure in `lib.rs`), beside the whole
   catalog's slot.
3. Spec `docs/specs/catalog/facets.md` item 12, tests in `elzevir-search`, the report's
   section with the `search_stages` bench and `scripts/perf/load.py` before and after.

## Decisions

- Filters are kept in the order asked: the counts' order must not change, and a repeated
  address repeats the order.
- The key also holds the filters of the whole request, because `facets::top` keeps the
  chosen values of the request, not of the narrowed query.

## Dead ends

- None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask ci
cargo bench -p elzevir --bench search_stages
```
