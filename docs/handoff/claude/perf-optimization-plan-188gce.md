# Handoff: memory and CPU optimization, step 3 (measure again)

## Goal

Paulo's optimization plan of 2026-12-16, one draft pull request per step. Steps 0, 1 and
2 are on `main` (pull requests 1119, 1128, 1137, 1148 and 1168). Step 3 has no product
code: run the load battery and the stage bench on both synthetic catalogs with steps 1
and 2, publish the tables in
[`docs/performance/2026-12-otimizacao.md`](../../performance/2026-12-otimizacao.md), and
say which scale targets are met and what is missing.

## Done

- Nothing committed yet.

## Next

1. Build `target/release/elzevir` from `main` and run `scripts/perf/load.py` against a
   test instance on each catalog (20 000 and 1 000 000 records), default settings.
2. Write "Step 3" in the report: memory, threads, latency and CPU beside the baseline
   and step 1, and the targets.
3. Steps 4 to 9 in the plan's order.

## Decisions

- The stage bench numbers of step 2 are reused; only the concurrent battery is new.

## Dead ends

- None yet.

## How to check

```sh
target/release/elzevir serve --data-dir /tmp/bench/1m --listen 127.0.0.1:7399 &
python3 -I scripts/perf/load.py --base http://127.0.0.1:7399 --out /tmp/load-1m.md
```
