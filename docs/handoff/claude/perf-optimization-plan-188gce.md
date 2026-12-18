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

Nothing committed yet besides this file.

## Next

1. Measure `MIMALLOC_PURGE_DELAY` unset, 0, 10 and 100 on both synthetic catalogs with
   the server of `main` (own and file-backed memory at rest, after each group of
   scenarios with 60 clients, and 30 seconds later).
2. Find what keeps the 80 to 115 MB that the narrow and no-result searches add (step 3).
3. Set the variable in `launch`, with a test of the child's environment, and write
   "Step 4" in the report.
4. Steps 5 to 9, one pull request each.

## Decisions

- The bundled allocator is mimalloc 3.3.2 (`libmimalloc-sys` 0.1.49 without the `v2`
  feature); its default purge delay is 1000 ms.

## Dead ends

None yet.

## How to check

`cargo test -p elzevir background`, then the checks in CLAUDE.md, "Before opening a PR".
