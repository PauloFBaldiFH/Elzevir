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

## Step 1: limit concurrent work

Four changes, none of which alters a result, an order, a count or a page:

- The server's runtime caps its blocking pool (it was Tokio's default of 512 threads).
  The limit is `[server] blocking_threads` in the configuration file or
  `--blocking-threads` on the command line, from 1 to 512; without either it is two
  threads per logical core, never fewer than 4 or more than 16
  ([configuration](../specs/operations/configuration.md), item 2).
- A public search (`GET /search`), the live count and the staff listing each take a turn
  before their blocking work starts: one and a half turns per core, rounded up. The
  others wait in the async runtime, where a waiting request costs a few hundred bytes,
  not a thread and its counters.
- The staff listing counts its facets after reading its rows, on the same thread. It
  started a thread per request for the counts.
- `elzevir background` passes the limit given on its command line to the server it
  starts.

`scripts/perf/load.py`, same machine (4 cores), same catalogs and same rounds as the
baseline. No request failed in any run.

### Choosing the two limits

Blocking threads at one, two and four times the cores, with one search turn per core,
on the 20 000 record catalog (60 clients; requests per second):

| | Before | 4 threads | 8 threads | 16 threads |
|---|---|---|---|---|
| Highest resident memory | 1 153 MB | 329 MB | 366 MB | 455 MB |
| Most threads | 121 | 50 | 54 | 62 |
| 30 seconds after the load | 297 MB | 189 MB | 193 MB | 206 MB |
| Broad search | 79/s | 77/s | 74/s | 68/s |
| Facet filter | 77/s | 62/s | 61/s | 59/s |
| Live count | 102/s | 86/s | 80/s | 82/s |
| Narrow search | 364/s | 340/s | 296/s | 300/s |
| Record page | 1 961/s | 2 483/s | 2 347/s | 2 142/s |

More threads cost memory and bring nothing here: every request of this battery is
processor work, and four cores are busy with four threads. The default stays at two per
core so that a slow disk or a long export does not hold every thread, which this
battery does not exercise.

With exactly one search turn per core the searches lost up to a fifth of their
throughput: about 40 ms of processor time per request and 77 requests per second use
three of the four cores. Part of each request (rendering and the reply) runs outside
its turn, so a core waits whenever a turn is being handed over. Turns compared in
shorter rounds (8 s, 60 clients, same catalog; requests per second, then the highest
resident memory of the whole run):

| Turns, threads | Broad search | Facet filter | Live count | Narrow search | Highest memory |
|---|---|---|---|---|---|
| 4, 8 | 75/s | 62/s | 83/s | 308/s | 369 MB |
| 5, 8 | 86/s | 72/s | 98/s | 346/s | 353 MB |
| 6, 8 | 92/s | 79/s | 107/s | 359/s | 377 MB |
| 6, 16 | 92/s | 76/s | 108/s | 363/s | 407 MB |
| 8, 16 | 102/s | 80/s | 106/s | 372/s | 436 MB |

Six turns on four cores recover the throughput for about the same memory as four, so
the server uses one and a half turns per core. Eight turns answer one more broad search
in ten for 60 MB more and need the larger pool; they were left out.

### Before and after

Default settings (8 blocking threads and 6 search turns on this machine):

| | 20 000 before | 20 000 after | 1 000 000 before | 1 000 000 after |
|---|---|---|---|---|
| At rest before the load | 152 MB | 125 MB | 487 MB | 138 MB |
| Highest resident memory | 1 153 MB | 383 MB | 2 863 MB | 3 416 MB |
| Most threads | 121 | 54 | 198 | 54 |
| 30 seconds after the load | 297 MB | 203 MB | 775 MB | 593 MB |

The lower figure at rest for a million records was not investigated and is not claimed
as a gain of this step: both servers had just started on the same data directory.

Broad search, first page (p50, p95, then requests per second where it is above one):

| Catalog | Clients | Before | After |
|---|---|---|---|
| 20 000 | 1 | 45.7 ms, 58.9 ms, 21/s | 34.2 ms, 38.1 ms, 29/s |
| 20 000 | 10 | 120.3 ms, 197.1 ms, 79/s | 105.7 ms, 146.5 ms, 93/s |
| 20 000 | 30 | 368.5 ms, 461.0 ms, 80/s | 319.8 ms, 360.6 ms, 93/s |
| 20 000 | 60 | 730.8 ms, 905.4 ms, 79/s | 634.4 ms, 686.8 ms, 94/s |
| 1 000 000 | 1 | 2.07 s, 2.23 s | 1.63 s, 2.04 s |
| 1 000 000 | 10 | 13.2 s, 16.6 s | 9.1 s, 10.9 s |
| 1 000 000 | 30 | 26.5 s, 44.8 s | 19.8 s, 29.8 s |
| 1 000 000 | 60 | 45.3 s, 76.5 s | 34.5 s, 58.9 s |

Other scenarios at 60 clients (p50, p95):

| Scenario | 20 000 before | 20 000 after | 1 000 000 before | 1 000 000 after |
|---|---|---|---|---|
| Facet filter | 745.0 ms, 1 016.9 ms | 763.9 ms, 831.2 ms | 87.9 s, 90.2 s | 46.4 s, 83.7 s |
| Year filter | 722.0 ms, 809.6 ms | 751.9 ms, 813.8 ms | 48.1 s, 84.9 s | 45.8 s, 78.0 s |
| Live count | 582.1 ms, 626.3 ms | 562.3 ms, 606.4 ms | 38.3 s, 64.9 s | 34.6 s, 55.9 s |
| Narrow search | 152.6 ms, 253.3 ms | 160.1 ms, 178.8 ms | 1 105.5 ms, 1 223.7 ms | 1 084.1 ms, 1 164.3 ms |

Requests per second at 60 clients on the 20 000 record catalog: facet filter 77 before
and 78 after, year filter 82 and 79, live count 102 and 106, narrow search 364 and 373.

Staff listing, one request at a time (`cargo bench -p elzevir --bench opac` on the 20 000
record catalog, 2 000 requests each), since its facets are no longer counted beside its
rows. This bench calls the router without the server's runtime, so the two limits do
not enter it:

| Page | p50 before | p50 after | p95 before | p95 after |
|---|---|---|---|---|
| Browse | 4.53 ms | 4.64 ms | 6.61 ms | 7.49 ms |
| Search | 4.60 ms | 5.25 ms | 7.72 ms | 8.57 ms |
| Filtered | 21.20 ms | 16.39 ms | 54.26 ms | 54.86 ms |
| Year range with two languages | 8.15 ms | 9.34 ms | 37.34 ms | 38.38 ms |
| Acquisition range | 49.93 ms | 45.92 ms | 57.39 ms | 51.70 ms |

The pages whose rows and counts used to be read side by side are up to 1 ms slower at
p95 for a single request (browse, search, year range); the filtered page is unchanged.

What it shows:

- At 20 000 records the highest memory falls by two thirds (383 MB against 1 153 MB),
  a broad search gets 19 % more requests per second at 60 clients with 20 % less CPU
  per request (39.7 ms against 49.7 ms), and its p95 is 24 % lower. The year filter is
  the one scenario below the baseline in requests per second (79 against 82, 4 %); its
  p95 is 0.5 % higher.
- At a million records the thread count is bounded and a broad search uses a quarter
  less CPU (3.8 to 4.0 s against 5.0 to 6.3 s), but the highest memory does not fall; it
  was 19 % higher in this run (3 416 MB, reached in the year filter at 60 clients). Six
  searches at a time, each asking the allocator for 5 to 12 GB over its life, are
  enough to pass 3 GB. Memory at this size is the subject of step 2, which changes what
  one count allocates.
- The step's target for memory (under 600 MB with 60 clients) is for the real catalog,
  where this was not measured yet.

## Step 2: facet counts that do not grow with the distinct values

One count used to make, in every segment and for every multi-valued facet, one counter
per value of the column, then read every counted value's text out of the dictionary and
sort them all to show twenty. A broad search of a million records asked the allocator
for 5 GB that way.

What changed, in `crates/elzevir-search/src/facets.rs`
([facets specification](../specs/catalog/facets.md), items 2 and 3; the counts are the
same):

- **Counting by position.** A segment counts by the value's position in its own column.
  It writes the positions it sees in a list, and moves to one counter per value only
  when the list passes a sixteenth of the column. The counters come from a pool kept
  between requests (up to 32 MiB of them) and go back zeroed.
- **Numbered values.** The first time a segment is searched, each value of each facet
  gets a number that is the same in every segment, and the segment keeps a table from
  its positions to those numbers. Segments never change, so the table is built once.
  Adding the segments up is then arithmetic on numbers: no dictionary is read and no
  text is compared while a search runs.
- **Twenty texts.** The twenty highest counts (ties by value, as before) and the chosen
  values are selected first, and only they become a `String`. The cached count of the
  whole catalog still holds every value.

The equality test (`facets_tests.rs`) was written first and passed on the old code: a
fixed catalog of 900 Instances in four segments, with removed and replaced documents,
families shared by several Instances, ties and facets with more than twenty values,
compared value by value with a count made from the documents themselves, for the public
and the staff scope, with and without words, filters, years and chosen values.

### Before and after

Stage bench, facet counts alone (p50 / p95):

| Case | 20 000 before | 20 000 after | 1 000 000 before | 1 000 000 after |
|---|---|---|---|---|
| Broad words | 26.41 / 43.97 ms | 1.98 / 2.63 ms | 1 175 / 1 628 ms | 38.81 / 48.45 ms |
| Narrow words | 0.97 / 2.27 ms | 0.28 / 0.38 ms | 18.53 / 66.88 ms | 2.91 / 5.44 ms |
| Language filter alone | 42.68 / 52.14 ms | 3.58 / 4.13 ms | 3 039 / 3 463 ms | 55.15 / 59.66 ms |
| Broad words and a filter | 24.95 / 43.90 ms | 2.51 / 3.51 ms | 1 572 / 2 113 ms | 43.02 / 54.56 ms |

`GET /search`, first page (p50 / p95):

| Case | 20 000 before | 20 000 after | 1 000 000 before | 1 000 000 after |
|---|---|---|---|---|
| Broad words | 26.93 / 42.18 ms | 2.96 / 3.85 ms | 1 171 / 1 685 ms | 41.96 / 53.69 ms |
| Narrow words | 2.30 / 3.55 ms | 1.30 / 1.73 ms | 21.78 / 66.24 ms | 5.33 / 8.58 ms |
| Language filter alone | 48.71 / 58.15 ms | 4.88 / 5.82 ms | 3 118 / 4 192 ms | 59.51 / 63.68 ms |
| Broad words and a filter | 27.71 / 42.89 ms | 3.71 / 4.79 ms | 1 536 / 2 097 ms | 47.97 / 59.20 ms |

The live count (`GET /search/contagem`) for broad words takes 2.06 / 2.77 ms at 20 000 records
and 39.09 / 49.64 ms at a million (p50 / p95).

Asked of the allocator by the facet counts of one request:

| Case | 20 000 before | 20 000 after | 1 000 000 before | 1 000 000 after |
|---|---|---|---|---|
| Broad words | 55 569 KB | 230 KB | 5 149 MB in 2 362 704 allocations | 4 549 KB in 10 126 |
| Narrow words | 1 626 KB | 219 KB | 97 MB | 2 396 KB |
| Language filter alone | 113 182 KB | 158 KB | 11 873 MB | 3 892 KB |
| Broad words and a filter | 55 651 KB | 350 KB | 5 132 MB | 5 747 KB |

The whole `GET /search` for broad words at a million records asks for 6.1 MB (4.5 MB
of facet counts, 1.3 MB of index search, the rest the page).

### What it costs

- **The first search after a start numbers every segment**: 1.35 s at a million records and
  7 ms at 20 000, once. After a write only the new segments are numbered.
- **The numbers and texts stay in memory.** Read from `RssAnon` of a process that only opens the index
  and counts: at a million records it holds 3.6 MB after opening and 174 MB once every
  segment is numbered (177 MB after three broad searches); at 20 000 records, 3.2 MB and
  6.2 MB. The facet columns of that catalog hold 2.8 million
  terms over its 25 segments; how many of them are distinct was not counted. The old code held 5 MB before its first broad
  search and 214 to 238 MB after one to three of them, memory the allocator kept from
  the 5 GB each had asked for.
- **Values keep their numbers while the server runs.** The tables of segments that a
  merge dropped are freed with each new generation; the numbered texts are not, because
  a search in flight may still hold a number. A server that runs for months while
  headings are renamed keeps the old texts until it restarts.

### Against the plan's targets

- Bytes per broad search under 5 MB at a million records and not growing with the
  distinct values: the facet counts ask for 4.5 MB (5.7 MB with a filter, which counts
  the filtered facet a second time); the whole request asks for 6.1 MB. What is left is
  one list or one borrowed buffer per segment and facet, and Tantivy's own search.
- Broad search with facets under 50 ms at p95, one client: the facet counts take 48.5 ms at p95 and the whole page 53.7 ms on the
  four cores of the measuring machine (1 685 ms before), so the page is 3.7 ms over.
- The two targets for Paulo's computer (live count under 8 ms of CPU, broad search p50
  under 10 ms) and the memory under concurrent clients are measured in step 3.

### Looked at and left as it is

- **Families shared by several Instances.** A search keeps one (value, family) pair for
  each matching document of such a family, so that the family counts once. The synthetic
  catalogs have almost no shared families (the 395 000 matches of the broad search are
  395 000 families), so this set stayed empty or nearly so in every measurement here,
  and its cost in a consortium, where many Instances
  share a Work, is not measured yet. It grows with the matching documents of shared
  families, not with the distinct values.
- **Merge policy.** The million records are 25 segments, by the cap of 64 000 documents
  that lets the cores share a count. With numbered values a segment more costs one more
  pass over its own matches and nothing per distinct value, so the cap stays.
- **A heading written twice in one record.** A Work that names the same agent in two
  roles puts the heading twice in the document, and the Author facet then counts that
  record twice. The old code did the same; this step keeps it, pinned by a test, since
  changing it changes counts.

## Step 3: both catalogs again, with steps 1 and 2

No product code. The same battery as the baseline (`scripts/perf/load.py`, rounds of
10 seconds with 1, 10, 30 and 60 clients, memory read again 30 seconds after the last
round) against a server built from `main` with steps 1 and 2, default settings (8
blocking threads and 6 search turns on the four cores of the measuring machine). The
stage bench and the allocation counts of this build are the "after" columns of step 2.

### Memory and threads

| | 20 000 baseline | 20 000 step 1 | 20 000 now | 1 000 000 baseline | 1 000 000 step 1 | 1 000 000 now |
|---|---|---|---|---|---|---|
| At rest before the load | 152 MB | 125 MB | 139 MB | 487 MB | 138 MB | 153 MB |
| Highest resident memory | 1 153 MB | 383 MB | 359 MB | 2 863 MB | 3 416 MB | 838 MB |
| Most threads | 121 | 54 | 54 | 198 | 54 | 54 |
| 30 seconds after the load | 297 MB | 203 MB | 204 MB | 775 MB | 593 MB | 721 MB |

A second, shorter run at a million records (60 clients only, six scenarios) reached
971 MB in the facet filter, so the highest figure moves by more than 100 MB between runs.

### Latency, throughput and CPU

Broad search, first page (p50, p95, requests per second, CPU per request):

| Catalog | Clients | Baseline | Step 1 | Now |
|---|---|---|---|---|
| 20 000 | 1 | 45.7 ms, 58.9 ms, 21/s | 34.2 ms, 38.1 ms, 29/s | 7.3 ms, 8.4 ms, 135/s, 7.9 ms |
| 20 000 | 10 | 120.3 ms, 197.1 ms, 79/s | 105.7 ms, 146.5 ms, 93/s | 21.2 ms, 28.8 ms, 466/s, 7.5 ms |
| 20 000 | 30 | 368.5 ms, 461.0 ms, 80/s | 319.8 ms, 360.6 ms, 93/s | 63.5 ms, 72.0 ms, 470/s, 7.5 ms |
| 20 000 | 60 | 730.8 ms, 905.4 ms, 79/s | 634.4 ms, 686.8 ms, 94/s | 125.4 ms, 134.3 ms, 476/s, 7.5 ms |
| 1 000 000 | 1 | 2.07 s, 2.23 s | 1.63 s, 2.04 s | 52.4 ms, 56.5 ms, 20/s, 132 ms |
| 1 000 000 | 10 | 13.2 s, 16.6 s | 9.1 s, 10.9 s | 331.3 ms, 378.4 ms, 30/s, 133 ms |
| 1 000 000 | 30 | 26.5 s, 44.8 s | 19.8 s, 29.8 s | 984.5 ms, 1 038.9 ms, 30/s, 131 ms |
| 1 000 000 | 60 | 45.3 s, 76.5 s | 34.5 s, 58.9 s | 2.06 s, 2.15 s, 29/s, 137 ms |

CPU per broad search was 49.7 ms in the baseline at 20 000 records and 5.0 to 6.3 s at
a million. At a million records one search spends 132 ms of CPU in 52 ms, because the
count runs on the four cores at once; that is why 60 clients get 30 searches a second.

Other scenarios at 60 clients (p50, p95, requests per second):

| Scenario | 20 000 step 1 | 20 000 now | 1 000 000 step 1 | 1 000 000 now |
|---|---|---|---|---|
| Broad search, htmx | 635.0 ms, 699.4 ms, 93/s | 122.9 ms, 131.3 ms, 487/s | 33.9 s, 58.7 s | 1.97 s, 2.03 s, 30/s |
| Broad search, pages 2 to 40 | 679.7 ms, 759.1 ms, 87/s | 136.5 ms, 145.5 ms, 438/s | 37.5 s, 65.4 s | 2.33 s, 2.39 s, 26/s |
| Broad search, sorted | 675.5 ms, 714.7 ms, 89/s | 131.2 ms, 141.2 ms, 455/s | 38.8 s, 65.0 s | 2.12 s, 2.17 s, 28/s |
| Live count | 562.3 ms, 606.4 ms, 106/s | 75.3 ms, 82.0 ms, 793/s | 34.6 s, 55.9 s | 1.65 s, 1.69 s, 36/s |
| Year filter | 751.9 ms, 813.8 ms, 79/s | 116.2 ms, 128.2 ms, 514/s | 45.8 s, 78.0 s | 2.53 s, 2.59 s, 24/s |
| Facet filter | 763.9 ms, 831.2 ms, 78/s | 131.8 ms, 147.3 ms, 452/s | 46.4 s, 83.7 s | 2.55 s, 2.71 s, 23/s |
| Narrow search | 160.1 ms, 178.8 ms, 373/s | 139.0 ms, 155.7 ms, 428/s | 1 084.1 ms, 1 164.3 ms, 55/s | 363.2 ms, 396.1 ms, 165/s |
| No result | 113.5 ms, 127.3 ms, 526/s | 103.6 ms, 114.3 ms, 576/s | 200.2 ms, 220.9 ms, 298/s | 187.6 ms, 206.2 ms, 318/s |

One request at a time (p50, p95, CPU per request):

| Scenario | 20 000 now | 1 000 000 now |
|---|---|---|
| Live count | 4.3 ms, 4.7 ms, 4.6 ms | 43.9 ms, 48.2 ms, 110 ms |
| Broad search, htmx | 7.5 ms, 8.4 ms, 8.0 ms | 55.2 ms, 60.3 ms, 138 ms |
| Year filter | 7.8 ms, 9.2 ms, 7.2 ms | 57.9 ms, 66.5 ms, 172 ms |
| Facet filter | 9.7 ms, 11.3 ms, 8.3 ms | 63.5 ms, 70.2 ms, 174 ms |
| Narrow search | 7.9 ms, 13.9 ms, 8.9 ms | 15.1 ms, 23.2 ms, 24 ms |

No request failed in either run. The home page, the search without words and the record
page count no facets and are not listed.

One figure of the battery is not explained: at a million records the round of pages 2
to 40 with one client had a p50 of 370 ms and a p95 of 1.6 s (2 requests a second).
Repeated twice alone on a freshly started server it gave 57.6 ms and 61.3 ms, then
57.5 ms and 62.2 ms. In the battery it was the first round to ask for those pages; why
that round was slow was not established.

### Where the memory after the load is

`VmRSS` split into `RssAnon` (the process's own memory) and `RssFile` (index and
database files mapped by the kernel, which it can take back), on a fresh server, after
its first broad search, after 60 clients on each group of scenarios, and 30 seconds
after the last one:

| Moment | 20 000: own | 20 000: files | 1 000 000: own | 1 000 000: files |
|---|---|---|---|---|
| At rest | 88 MB | 49 MB | 83 MB | 58 MB |
| After the first broad search | 119 MB | 55 MB | 316 MB | 162 MB |
| After broad searches, 60 clients | 166 MB | 56 MB | 393 MB | 174 MB |
| After the filters, 60 clients | 173 MB | 56 MB | 507 MB | 178 MB |
| After narrow and no-result searches, 60 clients | 288 MB | 57 MB | 587 MB | 217 MB |
| 30 seconds later | 252 MB | 58 MB | 584 MB | 217 MB |

- The first broad search of a million records adds 233 MB of the process's own memory.
  Step 2 measured 174 MB of it as the numbered facet values, which stay by design; what
  the rest is was not separated.
- The narrow and no-result searches add 80 to 115 MB at either size, more than the broad
  ones, although each costs less. These scenarios send many different queries. What
  keeps that memory was not looked into here; it is the first thing to read in step 4.
- Nothing comes back in 30 seconds at a million records, and 36 MB of 200 MB at 20 000.

### Against the plan's targets

Scale targets, on the synthetic catalog of a million records:

| Target | Measured | |
|---|---|---|
| Broad search with facets, p95 alone, under 50 ms | 56.5 ms over HTTP (53.7 ms in the stage bench) | 6.5 ms over |
| Bytes per broad search under 5 MB, not growing with the distinct values | 4.5 MB for the facet counts, 6.1 MB for the whole request (step 2) | met for the counts |
| Highest memory with 60 clients under 1 GB | 838 MB (971 MB in a second run) | met, with little room |
| 30 seconds after the load, rest plus 100 MB | 721 MB against 153 MB at rest | not met, 468 MB over |

Targets written for Paulo's computer, read here on the synthetic catalog of 20 000
records and the four cores of the measuring machine, which is not the same test:

| Target | Measured here |
|---|---|
| Highest memory with 60 clients under 600 MB | 359 MB |
| At rest, fresh, under 150 MB | 139 MB |
| Broad search p95 with 30 clients under 100 ms | 72.0 ms |
| Broad search with 60 clients above 400 a second | 476 a second |
| Live count under 8 ms of CPU | 4.6 ms alone, 4.3 ms with 60 clients |
| Broad search p50 under 10 ms | 7.3 ms |

What is missing, and which step takes it:

- **The 6.5 ms of the broad search alone.** The stage bench of step 2 puts 38.8 ms of
  the page's 42.0 ms (p50) in the facet counts of 395 000 matches over 25 segments.
  Steps 5 and 6 take the count out of the htmx answer and out of a repeated query.
  Neither changes a broad query seen for the first time, so that case is expected to
  stay near 50 ms at a million records on this machine.
- **Memory after the load.** Step 4 measures what the allocator gives back with a purge
  delay. The numbered values (174 MB at a million records) do not come back with it;
  the compact table in "Left out" is the change that would lower them.
- **The real catalog.** Every figure here comes from the synthetic catalogs. Real
  headings repeat more, records are longer, and a consortium has families shared by
  several Instances, a case these catalogs do not have (step 2, "Looked at and left as
  it is"). The battery still has to run on Paulo's computer and on the oracle's copy,
  against a server that is not the one in use.

The plan goes on to step 4, with the two targets not met explained above.

## Step 4: give memory back after a load

Before: 30 seconds after a load, the server still held what the burst had freed. The
bundled allocator (mimalloc 3.3.2, through `libmimalloc-sys` 0.1.49) waits one second
before it returns a freed page to the operating system, and in practice returns it only
when the program allocates again, which a server at rest does not do.

After: `elzevir background` starts its server with `MIMALLOC_PURGE_DELAY=0`, so freed
memory goes back at once. An operator who already set the variable keeps their value.

How: `launch` in `crates/elzevir/src/background.rs` sets the variable on the child with
`Command::env` when the environment does not have it. No `unsafe` and no call into the
allocator. Read on the running child: `/proc/<pid>/environ` of the server started by
`elzevir background` shows `MIMALLOC_PURGE_DELAY=0`.

### The four settings, measured the same way

A fresh server for each setting, on the port of the bench, with 60 clients for 10
seconds on each scenario (broad search, the two filters, narrow search, no result), then
30 seconds without requests. Resident memory in MB; "own" is `RssAnon`.

| Catalog | Purge delay | At rest | Right after the load | 30 s later | Of which own | Over rest |
|---|---|---|---|---|---|---|
| 20 000 | not set (1000 ms, before) | 134 | 320 | 308 | 250 | 174 |
| 20 000 | 0 (after) | 126 | 239 | 188 | 132 | 62 |
| 20 000 | 10 ms | 134 | 252 | 258 | 200 | 124 |
| 20 000 | 100 ms | 136 | 287 | 302 | 246 | 166 |
| 1 000 000 | not set (1000 ms, before) | 153 | 791 | 792 | 572 | 639 |
| 1 000 000 | 0 (after) | 140 | 716 | 684 | 467 | 544 |
| 1 000 000 | 10 ms | 145 | 756 | 744 | 525 | 599 |
| 1 000 000 | 100 ms | 148 | 753 | 755 | 538 | 607 |

Only 0 gives memory back while the server rests. With 10 and 100 ms the figure even
rises a little after the load at 20 000 records, the same as with the default. One more
request 30 seconds later changes none of the rows by more than 5 MB.

The same runs, before (not set) and after (0):

| Catalog | Scenario | Clients | p50 before | p50 after | p95 before | p95 after | CPU per request before | after | Highest memory before | after |
|---|---|---|---|---|---|---|---|---|---|---|
| 20 000 | broad search | 1 | 12.7 ms | 12.1 ms | 16.5 ms | 16.1 ms | 13.0 ms | 12.4 ms | 176 MB | 152 MB |
| 20 000 | broad search | 60 | 205.5 ms | 208.3 ms | 247.9 ms | 229.9 ms | 12.3 ms | 12.5 ms | 225 MB | 183 MB |
| 20 000 | year filter | 60 | 206.1 ms | 185.0 ms | 254.4 ms | 227.3 ms | 12.3 ms | 10.9 ms | 215 MB | 190 MB |
| 20 000 | facet filter | 60 | 208.9 ms | 222.5 ms | 253.9 ms | 258.1 ms | 12.4 ms | 13.2 ms | 222 MB | 199 MB |
| 20 000 | narrow search | 60 | 239.9 ms | 241.8 ms | 281.1 ms | 308.6 ms | 14.9 ms | 15.2 ms | 278 MB | 224 MB |
| 20 000 | no result | 60 | 172.0 ms | 184.0 ms | 203.5 ms | 216.4 ms | 10.6 ms | 11.1 ms | 330 MB | 247 MB |
| 1 000 000 | broad search | 1 | 71.4 ms | 69.8 ms | 85.0 ms | 79.0 ms | 186.9 ms | 177.2 ms | 493 MB | 455 MB |
| 1 000 000 | broad search | 60 | 2.56 s | 2.71 s | 3.25 s | 2.89 s | 182.0 ms | 179.1 ms | 584 MB | 551 MB |
| 1 000 000 | year filter | 60 | 3.25 s | 3.70 s | 3.53 s | 3.94 s | 220.1 ms | 247.9 ms | 581 MB | 561 MB |
| 1 000 000 | facet filter | 60 | 3.24 s | 3.31 s | 3.45 s | 3.77 s | 216.9 ms | 227.4 ms | 682 MB | 654 MB |
| 1 000 000 | narrow search | 60 | 458.6 ms | 546.9 ms | 509.4 ms | 600.0 ms | 28.7 ms | 34.2 ms | 752 MB | 687 MB |
| 1 000 000 | no result | 60 | 242.2 ms | 263.2 ms | 278.0 ms | 291.9 ms | 14.8 ms | 16.0 ms | 818 MB | 722 MB |

- The highest memory is lower in every row with 0, by 20 to 96 MB.
- Speed: each row is one run of 10 seconds, and the runs with 10 and 100 ms land on both
  sides of the default as well (narrow search at a million records: 130 a second not
  set, 110 with 0, 112 with 10 ms, 122 with 100 ms; year filter at 20 000: 288, 316, 388
  and 389). These runs do not separate a cost of 0 from the drift between runs. The
  largest difference against 0 is the narrow search at a million records, 5.5 ms of CPU
  per request; if that is real, it is the price of returning pages at once.
- The machine is slower than in step 3 (broad search alone at 20 000: 12.7 ms here, 7.3
  ms there). The measuring container was restarted between the two and `main` moved, and
  the two causes were not separated, so the figures of this step compare only with each
  other.

### What stays after the load

The target is rest plus 50 MB at 30 seconds. With 0 it is rest plus 62 MB at 20 000
records, 12 MB over, and rest plus 544 MB at a million, not met.

To see how much of that is memory the server still uses, the same loads ran on a build
with the system allocator (the `alloc-count` feature), which keeps little freed memory:

| Moment | 20 000 | 1 000 000 |
|---|---|---|
| At rest | 52 MB | 51 MB |
| After the first broad search | | 246 MB |
| After broad searches, 60 clients | | 350 MB |
| After the year filter, 60 clients | | 358 MB |
| After the facet filter, 60 clients | | 446 MB |
| After narrow and no-result searches, 60 clients | 86 MB | 451 MB |

So at a million records about 400 MB over rest is in use, not waiting to be returned, and
no purge setting brings it back:

- about 200 MB arrive with the first broad search: the numbered facet values of step 2
  (174 MB measured there), kept by design;
- about 100 MB more arrive with the broad searches of 60 clients and about 90 MB with
  the facet filter. What holds them was not established. The candidates read in the code
  are the pool of dense counters (up to 32 MiB), the cached counts of whole segments, and
  Tantivy's document-store cache (100 blocks for each of the 25 segments);
- another 160 MB of the figure at 30 seconds are index files mapped by the kernel
  (`RssFile` goes from 58 to 217 MB), which the kernel takes back when it needs memory.

At 20 000 records the server uses 34 MB more after the loads than at rest, so the
remaining 62 MB are mostly the allocator's own slack and mapped files.

### Not covered

- Only the detached server of `elzevir background` (and `start`, `restart` and the tray,
  which go through it) gets the setting. `elzevir serve` in a terminal and a server run
  by systemd or a Windows service start as they did; there the operator sets
  `MIMALLOC_PURGE_DELAY=0` in the unit. Setting it from inside the process would need a
  call into the allocator, which the plan rules out.
- Nothing was measured on Windows or on the real catalog.

## A correction between steps 4 and 5: a value written twice counts once

Not a step of the plan, and the one place where a count changes on purpose (Paulo,
2026-12-18).

Before: a family with a single Instance counted once for each time its record carried a
heading, so a person with two roles in a Work showed 2 in the Author facet for one
book. Families with several Instances already counted once.

After: a value a record carries more than once counts once for its family
(`docs/specs/catalog/facets.md`, item 2). Every other count is the same.

How: while counting a document of a single-Instance family, the collector skips a term
ordinal the same document already gave (`crates/elzevir-search/src/facets.rs`, both the
document path and the block path). It is done when counting, not when indexing, because
only a schema change rebuilds the index, and records indexed earlier would go on
counting twice.

The stage bench on the synthetic catalog of a million records, whose records do not
repeat a heading, so the same answers and only the cost of the check. Four runs, the two
versions in turn, p50 and p95 in ms:

| Query | Stage | Before, run 1 | After, run 2 | Before, run 3 | After, run 4 |
|---|---|---|---|---|---|
| broad words (395 000 matches) | facet counts | 45.14 / 58.00 | 48.66 / 65.47 | 48.70 / 66.72 | 51.23 / 67.10 |
| broad words | whole page 1 | 49.63 / 63.71 | 48.41 / 63.88 | 51.97 / 69.68 | 55.31 / 73.20 |
| narrow words (5 000 matches) | facet counts | 4.14 / 8.19 | 4.08 / 7.62 | 4.17 / 7.27 | 4.00 / 7.42 |
| narrow words | whole page 1 | 7.37 / 11.85 | 6.75 / 10.59 | 7.32 / 11.18 | 7.81 / 12.14 |
| language filter alone (985 000 matches) | facet counts | 67.34 / 80.64 | 64.58 / 80.74 | 63.11 / 78.50 | 71.89 / 85.30 |
| broad words and a filter | facet counts | 50.74 / 67.25 | 54.55 / 71.21 | 52.95 / 72.88 | 59.67 / 75.73 |

The broad count got slower from each run to the next whichever version ran (45.1, 48.7,
48.7, 51.2 ms), so the machine's drift is as large as any difference. Averaged, the
broad count is 3 ms (6%) slower after; these runs neither show nor rule out that much.
The narrow count did not move. Memory and CPU per request under load were not measured
for this change: it allocates nothing per request (it reuses the block's buffers).

## Step 5: an htmx answer that does only its own work

Before: an HTMX request to `/search` swaps in the result list alone, yet the server did
all the work of the whole page for it: it counted every facet, built the advanced search
panel, read the code lists from the database and looked up the library pages in a second
blocking task. The answer with the list cost as much CPU as the page.

After: the answer with the list counts no facet and builds no panel; its HTML is the
list of the whole page, byte for byte. The code lists are read once for each state of
the database. The library pages are looked up in the search's own blocking task. And a
search with completed words compiles each word's pattern once instead of once per field,
which makes every search cheaper, the whole page and the live count included.

How:

- `search` in `crates/elzevir-web/src/opac.rs` skips `index.facets` and the panel when
  the request has `HX-Request`. The list still gets its chips, the "Clear" address and
  the page links, which need no count. The test
  `the_list_alone_is_the_page_s_list_and_counts_no_facet` compares the two answers.
- `codes()` of the store keeps the lists with SQLite's `PRAGMA data_version`, read from
  one connection that never writes (`ReadPool::data_version`,
  `crates/elzevir-store/src/versioned.rs`). The number changes on every commit of any
  connection or process, so no write path has to remember to invalidate; a commit that
  does not touch the lists costs one read of them.
- `LibraryPagesLookup::find` in `crates/elzevir-web/src/contents_shown.rs` runs inside
  the search's `spawn_blocking`.
- Stack samples of the server under the htmx load, after the three changes above, had
  87 of 142 busy samples inside `RegexQuery::from_pattern`: the search completes each
  word (Koha's behaviour), and the pattern `word.*` was compiled again for each of the
  ten fields it is looked up in. `exact_in` in `crates/elzevir-search/src/fields.rs`
  compiles it once and shares the automaton. `tantivy-fst` 0.5, the crate that holds it,
  was already in the tree through Tantivy and is now named as a dependency of
  `elzevir-search`.

### Before and after

`scripts/perf/load.py`, 10 seconds per round, one fresh server per build, the builds
measured one after the other on the same day. CPU is per request. "Without counts" is the
build with the first three changes only, measured at 20 000 records.

| Catalog | Scenario | Clients | p50 before | p50 after | p95 before | p95 after | CPU before | without counts | CPU after | Requests/s before | after |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 20 000 | broad search, whole page | 1 | 11.4 ms | 6.6 ms | 15.1 ms | 8.3 ms | 11.7 ms | 11.4 ms | 7.2 ms | 85 | 149 |
| 20 000 | broad search, whole page | 30 | 88.5 ms | 56.1 ms | 105.0 ms | 67.6 ms | 10.2 ms | 10.8 ms | 6.3 ms | 334 | 529 |
| 20 000 | broad search, htmx | 1 | 12.2 ms | 2.7 ms | 14.7 ms | 3.5 ms | 12.4 ms | 4.6 ms | 2.6 ms | 82 | 355 |
| 20 000 | broad search, htmx | 30 | 99.5 ms | 20.3 ms | 115.4 ms | 26.6 ms | 11.8 ms | 4.3 ms | 2.3 ms | 300 | 1438 |
| 20 000 | live count | 1 | 7.0 ms | 4.7 ms | 9.1 ms | 6.1 ms | 7.3 ms | 7.1 ms | 5.1 ms | 140 | 205 |
| 20 000 | live count | 30 | 58.1 ms | 40.3 ms | 72.8 ms | 49.1 ms | 6.8 ms | 6.5 ms | 4.6 ms | 506 | 742 |
| 20 000 | narrow search | 1 | 12.8 ms | 4.2 ms | 26.6 ms | 6.6 ms | 14.6 ms | 12.9 ms | 4.2 ms | 65 | 229 |
| 20 000 | narrow search | 30 | 108.8 ms | 29.0 ms | 138.2 ms | 36.6 ms | 13.6 ms | 12.7 ms | 3.2 ms | 271 | 1025 |
| 1 000 000 | broad search, whole page | 1 | 83.0 ms | 78.5 ms | 96.9 ms | 94.3 ms | 217.8 ms | | 216.4 ms | 12 | 13 |
| 1 000 000 | broad search, whole page | 30 | 1.40 s | 1.45 s | 1.64 s | 1.58 s | 189.5 ms | | 194.1 ms | 21 | 20 |
| 1 000 000 | broad search, htmx | 1 | 82.6 ms | 12.4 ms | 99.3 ms | 15.2 ms | 217.8 ms | | 35.5 ms | 12 | 84 |
| 1 000 000 | broad search, htmx | 30 | 1.62 s | 277.9 ms | 1.77 s | 311.8 ms | 210.0 ms | | 36.1 ms | 19 | 109 |
| 1 000 000 | live count | 1 | 69.8 ms | 66.0 ms | 81.8 ms | 77.4 ms | 185.7 ms | | 179.1 ms | 14 | 15 |
| 1 000 000 | live count | 30 | 1.29 s | 1.41 s | 1.42 s | 1.51 s | 169.4 ms | | 183.4 ms | 23 | 21 |
| 1 000 000 | narrow search | 1 | 20.6 ms | 12.8 ms | 34.7 ms | 20.7 ms | 32.8 ms | | 26.7 ms | 47 | 75 |
| 1 000 000 | narrow search | 30 | 263.8 ms | 188.3 ms | 334.1 ms | 225.5 ms | 33.4 ms | | 24.3 ms | 112 | 157 |

A second run of the build before, at 20 000 records and after the run of the build
after, gave 13.4 ms (whole page) and 12.4 ms (htmx) of CPU with one client, so the
difference is not the order of the runs. The highest resident memory of each round moved
by less than 30 MB in either direction between the builds (182 to 245 MB at 20 000
records, 506 to 606 MB at a million); memory 30 seconds after the load was not measured
again, since nothing in this step holds memory beyond one copy of the code lists.
The build measured predates one change that clippy asked for, the panel of
`OpacResults` as one enum in place of a flag and an option; it renders the same HTML.

### Against the plan's target

The target is an htmx answer that costs at most a third of the whole page's CPU.

- A million records: 35.5 ms against 216.4 ms, 16%. Met.
- 20 000 records: 2.6 ms against 7.2 ms, 36% with one client and 37% with 30. Just
  short, because the same change made the whole page 38% cheaper. Against the whole page
  as it was before the step (11.7 ms), the htmx answer is 22%.

At a million records the whole page and the live count did not move: the facet count is
nearly all of their cost there, and one compiled pattern less is lost in it.

### Not covered

- The staff listing's code lists use the same kept copy, but its cost was not measured;
  step 7 takes its baseline.
- The counts of the whole page for a repeated search are step 6.
- Nothing here was measured on the real catalog.

## Step 6: facet counts kept per search

Before: every search counted its facets again, even the same search asked a moment
earlier. Only the whole catalog's counts (no words, no filters) were kept between
searches. At a million records the count was nearly all of a broad search: 215 ms of CPU
for the whole page and 185 ms for the live count, every time.

After: the counts of each search are kept until the next commit, in at most 20 MiB, and
the search asked longest ago leaves first. A search repeated before a commit reads them.
The counts are the same: what is kept is what the count returned.

How:

- `crates/elzevir-search/src/facet_cache.rs` holds the cache. The key is what the count
  depends on: the words without the spaces around them, the advanced rows, the filters
  in the order asked, the filters of the whole request (whose chosen values the counts
  keep), the years, the acquisition days, the scope and the facet counted alone. The
  order of the hits is not in it.
- Each entry is charged the bytes of its key and of its values' texts. Past the limit
  the entries leave from the one asked longest ago. An entry larger than the limit is
  not kept.
- Every entry belongs to one searcher generation. The first search at a newer generation
  empties the cache, and a search still reading an older one neither reads nor keeps.
- `TantivyIndex::facets` asks the cache in the one place that counts, so the counts of a
  filtered facet without its own filters are kept the same way, and so are searches
  with filters alone. The whole catalog's counts stay in their own slot, with every
  value.

### Before and after

`scripts/perf/load.py`, 10 seconds per round, one fresh server per build, on the same
day. CPU is per request. The battery repeats a few words, so after the first request of
each these are repeated searches.

| Catalog | Scenario | Clients | p50 before | p50 after | p95 before | p95 after | CPU before | CPU after | Requests/s before | after | Peak RSS before | after |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 20 000 | broad search, whole page | 1 | 7.4 ms | 2.9 ms | 10.5 ms | 3.8 ms | 7.9 ms | 2.7 ms | 129 | 337 | 175 MB | 177 MB |
| 20 000 | broad search, whole page | 30 | 57.7 ms | 21.4 ms | 73.6 ms | 27.3 ms | 6.6 ms | 2.3 ms | 509 | 1383 | 210 MB | 203 MB |
| 20 000 | broad search, htmx | 1 | 2.8 ms | 2.7 ms | 3.9 ms | 3.6 ms | 2.7 ms | 2.6 ms | 345 | 356 | 196 MB | 184 MB |
| 20 000 | broad search, htmx | 30 | 19.1 ms | 21.0 ms | 25.9 ms | 26.5 ms | 2.1 ms | 2.2 ms | 1523 | 1409 | 194 MB | 178 MB |
| 20 000 | live count | 1 | 4.8 ms | 0.5 ms | 6.8 ms | 0.9 ms | 5.2 ms | 0.3 ms | 200 | 1799 | 189 MB | 172 MB |
| 20 000 | live count | 30 | 41.6 ms | 5.6 ms | 50.8 ms | 16.5 ms | 4.7 ms | 0.2 ms | 715 | 4368 | 184 MB | 156 MB |
| 20 000 | narrow search | 1 | 4.3 ms | 2.7 ms | 7.0 ms | 4.3 ms | 4.4 ms | 2.4 ms | 222 | 360 | 204 MB | 181 MB |
| 20 000 | narrow search | 30 | 31.1 ms | 18.8 ms | 38.4 ms | 26.3 ms | 3.3 ms | 2.0 ms | 960 | 1556 | 227 MB | 202 MB |
| 1 000 000 | broad search, whole page | 1 | 78.7 ms | 12.8 ms | 108.2 ms | 16.2 ms | 215.4 ms | 36.7 ms | 12 | 79 | 486 MB | 485 MB |
| 1 000 000 | broad search, whole page | 30 | 1.68 s | 233.0 ms | 1.85 s | 291.6 ms | 223.9 ms | 31.0 ms | 18 | 125 | 552 MB | 507 MB |
| 1 000 000 | broad search, htmx | 1 | 11.8 ms | 10.6 ms | 15.4 ms | 14.2 ms | 34.1 ms | 31.0 ms | 86 | 94 | 530 MB | 494 MB |
| 1 000 000 | broad search, htmx | 30 | 279.7 ms | 214.3 ms | 330.6 ms | 242.5 ms | 36.8 ms | 28.1 ms | 107 | 138 | 516 MB | 491 MB |
| 1 000 000 | live count | 1 | 69.4 ms | 0.5 ms | 82.9 ms | 0.9 ms | 185.0 ms | 0.3 ms | 14 | 1812 | 519 MB | 488 MB |
| 1 000 000 | live count | 30 | 1.46 s | 5.3 ms | 1.61 s | 15.0 ms | 193.1 ms | 0.2 ms | 20 | 4647 | 546 MB | 478 MB |
| 1 000 000 | narrow search | 1 | 14.1 ms | 4.6 ms | 22.7 ms | 9.3 ms | 28.1 ms | 10.7 ms | 68 | 192 | 574 MB | 512 MB |
| 1 000 000 | narrow search | 30 | 221.4 ms | 67.3 ms | 257.5 ms | 84.1 ms | 28.1 ms | 8.6 ms | 135 | 440 | 595 MB | 532 MB |

The build before is the one measured as "after" in step 5.

The first time a search is asked it costs what it cost before. With the build after, on
a server just started, one request at a time, at a million records:

| Address | First | Second | Third |
|---|---|---|---|
| `/search?q=o` | 78.0 ms | 8.8 ms | 9.3 ms |
| `/search?q=de&f=language:por` | 81.4 ms | 14.3 ms | 14.9 ms |
| `/search/contagem?q=a` | 78.4 ms | 1.2 ms | 1.0 ms |

### Against the plan's targets

- The facets of a repeated search in under 1 ms: the live count, which is the count and
  little else, answers in 0.5 ms (p50) and 0.9 ms (p95) at both sizes. Met.
- A broad search with its facets, alone, p95 under 50 ms at a million records: 16.2 ms
  for a repeated search. A search asked for the first time since the last commit still
  takes about 80 ms.

### Not covered

- A search asked for the first time, and every search after a commit, counts as before.
  A library that catalogues all day empties the cache at each commit.
- The other pools and caches did not get a shared limit in bytes, and the memory in use
  that step 4 could not name at a million records was not traced. Both stay open
  (see "Left out").
- Memory 30 seconds after the load was not measured again; the cache adds at most
  20 MiB, and the highest resident memory of each round did not grow.
- Nothing here was measured on the real catalog.

## Left out

- **A smaller table of numbered values** (step 2). The texts could live in one buffer
  per facet with a sorted index in place of the hash map, for about half the memory at
  rest. Left out until the battery of step 3 runs on the real catalog and shows what the
  server holds at rest with real headings,
  which repeat far more than the synthetic ones.
- **What the server keeps in use after a load of a million records** (step 4): about 190
  MB that arrive with 60 clients and with the facet filter were not traced to their
  owner. Step 6 added a cache with its own byte limit and left the existing pools and
  caches as they were; one limit for all of them is still to do.
- **The spelling suggestions build their automaton once per segment** (read in
  `crates/elzevir-search/src/spelling.rs`, not measured), on every search without
  results. Building it once per word is a small change with its own bench.
- **The live-bytes counter of the `alloc-count` build is wrong** (step 4): it grew to 12
  GB on a server holding 86 MB, so step 4 read resident memory in its place. Whether
  the per-request byte counts of the stage bench share the flaw was not checked.
- **Numbering the segments when the server starts** (step 2), so that the first search
  does not pay for it. Left out: it is a change to start-up, not to counting.
