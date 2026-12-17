# Handoff: memory and CPU optimization, step 1 (limit concurrent work)

## Goal

Step 1 of Paulo's optimization plan (2026-12-16; report in
`docs/performance/2026-12-otimizacao.md`): the server stops growing with the number of
concurrent searches. Done means the blocking pool is capped, searches take turns, the
staff listing no longer starts a thread per request, the report has the before and after
tables of `scripts/perf/load.py` on both synthetic catalogs, and every check passes.

Later steps, one pull request each, on this same branch name after the previous merges:
2 facet counting that does not grow with distinct terms; 3 measure again at scale;
4 `MIMALLOC_PURGE_DELAY`; 5 skip work an htmx answer does not show, cache code tables;
6 facet cache per query; 7 lighter staff listing; 8 HTTP compression and cache headers;
9 index writer budget in server mode.

## Done

See the commits of this branch.

## Next

1. Paulo reviews the draft pull request; delete this file in the last commit before it
   is marked ready.
2. Step 2 (facet counting) starts on this branch name after this one merges.

## Decisions

- Search turns: two per core, at least four (`search_slots` in `elzevir-web`). One per
  core lowered requests per second by about 15 % at 20 000 records; two per core did not.
- Blocking pool: eight threads per core, between 32 and 128 (`blocking_threads` in the
  binary). Lower was not tried in this step.
- `benches/opac.rs` now always tries to create its staff account, so it runs on a
  catalog kept by the stage bench; that was needed to compare the staff listing.
- The permit moves into the blocking closure, so a turn ends with the work even when the
  client goes away.

## Dead ends

- One search turn per core: peak memory 638 MB against 668 MB, but 67 broad searches per
  second against 92.

## How to check

```sh
cargo nextest run -p elzevir -p elzevir-web
target/release/elzevir serve --data-dir /tmp/bench/20k --listen 127.0.0.1:7399
python3 -I scripts/perf/load.py --base http://127.0.0.1:7399 --pid <server pid>
```
