# Performance measurement

How to repeat the measurements of
[`docs/performance/2026-12-otimizacao.md`](../../docs/performance/2026-12-otimizacao.md).
Every tool here only reads: it sends GET requests or calls read ports. None starts, stops
or restarts a server.

**Never measure the server people are using.** Start a test instance on another port,
over a **copy** of the data directory, on the same machine, and compare before and after
with the same catalog and the same commands.

## 1. Stage bench (where a search spends its time and its allocations)

`crates/elzevir/benches/search_stages.rs` calls each stage of a public search apart: the
index search, the facet counts, the code tables, the rows read from the store, and the
whole request through the router. It first prints the index's segments and the number of
distinct terms of each text column.

```sh
# Times, under mimalloc as the server runs.
ELZEVIR_BENCH_DIR=/tmp/bench/1m ELZEVIR_BENCH_RECORDS=1000000 ELZEVIR_BENCH_TERMS=distinct \
  cargo bench -p elzevir --bench search_stages
# Bytes and allocations of each request (the times of this run are not comparable).
ELZEVIR_BENCH_DIR=/tmp/bench/1m cargo bench -p elzevir --bench search_stages --features alloc-count
```

- `ELZEVIR_BENCH_DIR` keeps the catalog; a directory that already holds `elzevir.db` and
  `index/` is measured as it is. A copy of a server's data directory opens the same way.
- `ELZEVIR_BENCH_RECORDS` is the size of a catalog to build (default 1 000 000).
- `ELZEVIR_BENCH_TERMS=distinct` builds it with names, subjects and series that grow with
  the catalog (200 000, 100 000 and 20 000 in a million) and ends with small commits, so
  the index has several segments. Without it the catalog repeats the 200 records of the
  staff export and every dictionary stays small, which hides the cost of counting facets.

The `opac` bench (`cargo bench -p elzevir --bench opac`) reads the same variables.

## 2. Load battery on Linux (`load.py`)

Measures a running server from outside: latency, requests per second, CPU per request,
and the process's memory and threads at their peak and after a rest.

```sh
# A test instance over a kept bench catalog (or a copy of a data directory).
target/release/elzevir serve --data-dir /tmp/bench/1m --listen 127.0.0.1:7399 &
sleep 30
python3 -I scripts/perf/load.py --base http://127.0.0.1:7399 --out /tmp/load-1m.md
```

`--levels 1,10,30,60`, `--seconds 10` and `--rest 30` are the defaults. `--broad` and
`--narrow` take the words to search for; the defaults suit a Portuguese catalog.

## 3. Load battery on Windows (`elzevir-bateria.ps1`)

The battery of 2026-12-15 and 2026-12-16, for Windows PowerShell 5.1. Its usage is at the
top of the file; `-Base http://127.0.0.1:<port>` points it at the test instance.

Three of its results are not defects of the server:

- **SRU and OAI-PMH, every request fails:** `/sru` and `/oai` answer 404 while the `[sru]`
  and `[oai]` sections of the configuration are off.
- **Koha addresses, one in six fails:** it sends Elzevir ids as `biblionumber` to
  `opac-detail.pl`, which only knows numbers that came from a Koha.
- **The facet filter scenario does not run:** it finds no facet link in the page.
  `load.py` reads the value from the advanced search panel instead.
