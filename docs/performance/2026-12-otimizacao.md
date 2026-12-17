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

### What the baseline shows

- Finding the 20 hits is not the cost: 2 to 4 ms in a million records. Counting the
  facets is nearly all of a broad search at both sizes.
- The cost of counting grows faster than the catalog: 50 times the records take 45 times
  longer for broad words and 71 times longer under a filter.
- A filter doubles the work, because the facet that carries the filter is counted again
  without it.
- A broad search asks the allocator for 55 MB at 20 000 records. This is consistent with the
  memory that grew with concurrent searches in the battery of 2026-12-16.

### Still to add to the baseline

- `load.py` at 1, 10, 30 and 60 clients on both synthetic catalogs (peak resident memory,
  threads, CPU per request, memory after 30 seconds of rest).
- Allocations per request in the million-record catalog.
- The real catalog, measured where its data already is.

## Left out

Nothing yet.
