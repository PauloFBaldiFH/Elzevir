# Handoff: optimization step 5, a lighter htmx answer for the public search

Branch `claude/perf-optimization-plan-188gce`. One pull request per step of Paulo's
optimization plan; the report is `docs/performance/2026-12-otimizacao.md`.

## Goal

The htmx answer of `GET /search` (header `HX-Request`) renders only the result list, yet
the handler computes everything the whole page needs. Step 5:

1. The htmx answer does not count facets or build the advanced search panel.
2. `catalog.codes()` is cached, with invalidation.
3. The library pages box is looked up in the search's own blocking task.

Target: the htmx answer costs at most a third of the whole page's CPU. Same HTML as
before for both answers.

## Done

- Nothing committed yet. Baseline binary built from the branch head (main plus the
  facet correction of PR 1214).

## Next

1. Measure the baseline: `scripts/perf/load.py --only "broad search, page 1"` on the
   20k and 1M synthetic catalogs.
2. `crates/elzevir-web/src/opac.rs::search`: skip `index.facets` and the panel when the
   request has `hx-request`; the list partial needs the chips, `clear_url`, the page
   address and whether a panel exists (the "advanced-stale" notice), not the counts.
3. Cache for `codes()` in `elzevir-store`.
4. `contents_shown::library_pages` inside the search's `spawn_blocking`.
5. Tests beside the code, report section with the before/after table, checks.

## Decisions

- The list partial (`opac_results_list.html`) tests `panel.is_some()` only to show the
  "advanced-stale" notice, so the htmx answer carries a flag in its place.
- `facets::digital_collection_names` already accepts no counts: the chips need only the
  names of the chosen collections.

## Dead ends

- None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask ci
```
