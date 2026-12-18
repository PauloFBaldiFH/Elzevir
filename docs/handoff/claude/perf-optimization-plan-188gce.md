# Handoff: optimization plan, step 4 (give memory back after a load)

Branch `claude/perf-optimization-plan-188gce`. Report: `docs/performance/2026-12-otimizacao.md`.

## Goal

Step 4 of Paulo's optimization plan of 2026-12-16: `crates/elzevir/src/background.rs`
passes `MIMALLOC_PURGE_DELAY` to the detached server with `Command::env` when the
variable is not already set; measure 0, 10 and 100 ms; document the choice. Target:
30 seconds after a load, resident memory is the figure at rest plus 50 MB. No `unsafe`
and no mimalloc FFI. Done when the report has a "Step 4" section with the same battery
before and after, and the pull request (draft) is open.

## Done

- `launch` sets `MIMALLOC_PURGE_DELAY=0` on the detached server when the environment has
  none, with a unit test; one sentence in `docs/specs/operations/startup.md`; "Step 4" in
  the report with the four settings on both synthetic catalogs.

## Next

1. Open the draft pull request, then delete this file in the last commit.
2. The Author facet fix Paulo chose on 2026-12-18 (a person with two roles in one work
   counts once): its own pull request, specification first
   (`docs/specs/catalog/facets.md`).
3. Steps 5 to 9, one pull request each.

## Decisions

- The bundled allocator is mimalloc 3.3.2 (`libmimalloc-sys` 0.1.49 without the `v2`
  feature); its default purge delay is 1000 ms.
- Delay 0: the only setting that returns memory while the server rests; 10 and 100 ms
  behave like the default.
- Only `launch` sets it. A foreground `serve` cannot set it for itself without FFI.

## Dead ends

- The `live_bytes` counter of the `alloc-count` build is wrong (12 GB on an 86 MB
  server). Use resident memory of that build as the bound of memory in use.
- Running a newer build migrates the bench catalogs in `/tmp/bench`; older binaries then
  refuse to open them.

## How to check

`cargo test -p elzevir background`, then the checks in CLAUDE.md, "Before opening a PR".
