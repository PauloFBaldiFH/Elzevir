# Memory and CPU optimization, December 2026

This report follows Paulo's optimization plan of 2026-12-16. The plan lowers the server's
memory and CPU without changing what a search returns or what a page shows, as one pull
request per step. Each step adds a section here with the same measurements before and
after it.

## How the numbers are taken

Three tools, all in the repository ([`scripts/perf/README.md`](../../scripts/perf/README.md)):

- **Stage bench** (`cargo bench -p elzevir --bench search_stages`): one request at a time,
  in process, each stage of a public search timed alone. With `--features alloc-count` it
  reports the bytes and allocations each stage asks of the allocator, which do not depend
  on the machine.
- **`scripts/perf/load.py`**: concurrent `GET` requests against a server that is already
  running, with its resident memory, threads and CPU read from `/proc`. Linux only.
- **`scripts/perf/elzevir-bateria.ps1`**: the Windows battery of 2026-12-16.

None of them starts or stops a server. A measurement runs against a separate instance, on
another port, on a copy of the data directory.

The synthetic catalogs are built with `ELZEVIR_BENCH_TERMS=distinct`: names, subjects and
series come from pools that grow with the catalog (a fifth, a tenth and a fiftieth of its
records), a few common and most rare. The older bench repeated the same 200 records, so
every facet had a few hundred values whatever the catalog size, and the cost this plan
removes did not show.

## Baseline (step 0)

Measured on `main` at 774e3b7 on 2026-12-17, on a cloud machine with 4 x86-64 cores and
15 GB of memory, release build, `mimalloc`. Times are for one request at a time.

### Index shape

| Catalog | Segments | Author terms | Subject terms | Series terms |
|---|---|---|---|---|
| 20 000 records | 10 | 11 749 | 14 584 | 850 |
| 1 000 000 records | 25 | 1 037 430 | 1 568 993 | 163 186 |

Terms are summed over the segments. In the million-record catalog the largest segment
holds 47 212 author terms and 71 192 subject terms.

### Stages of a public search, 20 000 records

| Case (matches) | Index search p50 | Facet counts p50 / p95 | Rows from the store p50 | `GET /search` p50 / p95 |
|---|---|---|---|---|
| Broad words (7 900) | 0.36 ms | 26.41 / 43.97 ms | 0.82 ms | 26.93 / 42.18 ms |
| Narrow words (100) | 0.35 ms | 0.97 / 2.27 ms | 0.62 ms | 2.30 / 3.55 ms |
| No words (20 000) | 0.33 ms | 0.00 ms (cached) | 0.00 ms | 0.16 / 0.27 ms |
| Language filter alone (19 700) | 0.36 ms | 42.68 / 52.14 ms | 0.54 ms | 48.71 / 58.15 ms |
| Broad words and a filter (7 900) | 0.63 ms | 24.95 / 43.90 ms | 0.84 ms | 27.71 / 42.89 ms |

The htmx answer (28 KB against 58 KB) and the live count (`/search/contagem`, 2.5 KB)
take as long as the full page (24.62 ms and 22.59 ms for broad words): both count every
facet although neither shows the facet panel.

Asked of the allocator per request (`--features alloc-count`):

| Case | Facet counts | Index search | Code tables |
|---|---|---|---|
| Broad words | 55 569 KB in 26 524 allocations | 229 KB | 1 KB |
| Narrow words | 1 626 KB | | |
| No words | 6 KB | | |
| Language filter alone | 113 182 KB in 52 776 allocations | | |
| Broad words and a filter | 55 651 KB | | |

### Stages of a public search, 1 000 000 records

| Case (matches) | Index search p50 | Facet counts p50 / p95 | Rows from the store p50 | `GET /search` p50 / p95 |
|---|---|---|---|---|
| Broad words (395 000) | 1.98 ms | 1 175 / 1 628 ms | 2.00 ms | 1 171 / 1 685 ms |
| Narrow words (5 000) | 0.76 ms | 18.53 / 66.88 ms | 1.00 ms | 21.78 / 66.24 ms |
| No words (1 000 000) | 2.38 ms | 0.00 ms (cached) | 0.00 ms | 0.20 / 0.45 ms |
| Language filter alone (985 000) | 2.80 ms | 3 039 / 3 463 ms | 3.05 ms | 3 118 / 4 192 ms |
| Broad words and a filter (395 000) | 4.10 ms | 1 572 / 2 113 ms | 4.69 ms | 1 536 / 2 097 ms |

Stages slower than 8 seconds for 300 runs stop at 20 runs, so the p95 of the slow rows is
the slowest of 20.

Asked of the allocator per request (`--features alloc-count`):

| Case | Facet counts | Index search |
|---|---|---|
| Broad words | 5 149 MB in 2 362 704 allocations | 1.3 MB |
| Narrow words | 97 MB in 42 442 allocations | 1.4 MB |
| No words | 6 KB | 2.5 MB |
| Language filter alone | 11 873 MB in 5 461 400 allocations | 2.6 MB |
| Broad words and a filter | 5 132 MB in 2 355 341 allocations | 1.3 MB |

These are totals over the request, not memory held at one moment.

### Concurrent load

`scripts/perf/load.py` against a test server on each synthetic catalog, 1, 10, 30 and 60
clients for 10 seconds each, twelve scenarios in a row on the same process. No request
failed in either run. Peak memory is the server's resident memory, read while the round
runs; it carries over from earlier rounds.

| | 20 000 records | 1 000 000 records |
|---|---|---|
| At rest before the load | 152 MB, 48 threads | 487 MB, 48 threads |
| Highest resident memory | 1 153 MB | 2 863 MB |
| Most threads | 121 | 198 |
| 30 seconds after the load | 297 MB, 46 threads | 775 MB, 46 threads |

Broad search, first page:

| Catalog | Clients | p50 | p95 | Requests/s | CPU per request |
|---|---|---|---|---|---|
| 20 000 | 1 | 45.7 ms | 58.9 ms | 21 | 50.6 ms |
| 20 000 | 10 | 120.3 ms | 197.1 ms | 79 | 49.7 ms |
| 20 000 | 30 | 368.5 ms | 461.0 ms | 80 | 49.5 ms |
| 20 000 | 60 | 730.8 ms | 905.4 ms | 79 | 49.7 ms |
| 1 000 000 | 1 | 2.07 s | 2.23 s | under 1 | 6.3 s |
| 1 000 000 | 10 | 13.2 s | 16.6 s | 1 | 5.5 s |
| 1 000 000 | 30 | 26.5 s | 44.8 s | 1 | 5.6 s |
| 1 000 000 | 60 | 45.3 s | 76.5 s | 1 | 5.0 s |

Other scenarios at 60 clients:

| Scenario | 20 000: p50, CPU per request | 1 000 000: p50, CPU per request |
|---|---|---|
| Broad search, htmx | 755.7 ms, 51.2 ms | 39.6 s, 4.4 s |
| Facet filter | 745.0 ms, 51.1 ms | 87.9 s, 5.8 s |
| Year filter | 722.0 ms, 48.1 ms | 48.1 s, 5.6 s |
| Live count | 582.1 ms, 38.6 ms | 38.3 s, 4.3 s |
| Narrow search | 152.6 ms, 10.6 ms | 1 105.5 ms, 73.6 ms |
| No result | 110.0 ms, 7.6 ms | 211.7 ms, 14.1 ms |
| Whole catalog, no words | 15.4 ms, 0.4 ms | 14.5 ms, 0.4 ms |
| Record page | 28.7 ms, 1.3 ms | 29.6 ms, 1.3 ms |

### What the baseline shows

- Finding the 20 hits is not the cost: 2 to 4 ms in a million records. Counting the
  facets is nearly all of a broad search at both sizes.
- The cost of counting grows faster than the catalog: 50 times the records take 45 times
  longer for broad words and 71 times longer under a filter.
- One broad search at a million records uses all four cores for a second (5 to 6 seconds
  of CPU), so ten clients already wait 13 seconds and sixty wait 45.
- A filter doubles the work, because the facet that carries the filter is counted again
  without it.
- A broad search asks the allocator for 55 MB at 20 000 records and 5 GB at a million;
  a filtered one, 113 MB and 12 GB. This is consistent with the
  memory that grew with concurrent searches in the battery of 2026-12-16.

### Still to add to the baseline

- The real catalog, measured where its data already is.

## Left out

Nothing yet.
