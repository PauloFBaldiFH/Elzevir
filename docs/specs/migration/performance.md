# Performance on the library's copy (v0)

> Status: v0, task 6.5. Base: [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 6, task 6.5; the goals of [doc 01](../../architecture/01-architecture-assessment.md), §4.5; [the switch](koha-cutover.md); [backup](../operations/backup.md). Task criterion: **numbers measured and recorded, with a goal for what is slow**.

The synthetic bench (`crates/elzevir/benches/opac.rs`) measures a catalog made by repeating the staff export. This page measures the real copy of the library on the oracle VM, with the commands a library runs: the switch, the check, a MARC import, the search, backup and restore.

## 1. Behaviour

### The tool

1. `tools/koha-parity/perf.py run LABEL [--log FILE] -- COMMAND ...` runs a command and prints one line: the wall time, the peak resident memory of the command and its exit status. The command's output goes to `--log` or nowhere, so no record and no patron reaches the report.
2. `tools/koha-parity/perf.py http BASE QUERIES.json [--repeat N] [--records N] [--pid PID]` asks a running server for:
   - each query of the list, `N` times, through the OPAC's `/search` and through the API's `/api/v1/search`;
   - then the record pages of the Instances those searches found.

   A first pass warms the caches and is not counted. The one exception is the record page, whose first opening is printed on its own line, because a page is kept rendered once it has been opened ([search and record](../opac/search-and-record.md), item 9). The report gives the median, the 95th percentile and the slowest answer, in milliseconds. With `--pid`, it also gives the server's resident memory before and after.
3. Only counts, times and memory are printed. The queries are words chosen by hand, with no patron data.

### How it is run

4. On the oracle VM, with the release build of the commit under test:
   - `mysqldump --single-transaction --databases` of the copy;
   - `elzevir init` in a new folder;
   - `switch-from-koha` and `verify-koha`, each through `perf.py run`;
   - `serve`, then `perf.py http`.

   Then:
   - `export`, `init` of a second folder, `import` of the exported file, and `serve` until the index stops growing;
   - `backup now`, `backup key`, `backup verify` and `backup restore` of the first folder.

   The server is stopped before each command that needs the folder to itself. In the end, the folders, the dump and the exported file are deleted.

## 2. Results on the oracle (2026-11-27)

The VM has an AMD Ryzen 5 5500 (12 threads), 28 GB of memory and a local disk. The copy has 18,919 records and 30,034 Items. It has one patron and no open loans or holds, because the oracle is sanitized. Koha runs on the same machine and was idle.

| Operation | Measured | Peak memory | Goal (doc 01, §4.5, for 1 million records) |
|---|---|---|---|
| `switch-from-koha`, whole | 39.6 s | 239 MiB | — |
| reading the dump (150 MB) | 6.8 s | | — |
| catalog (18,919 records, 30,034 Items) | 22.0 s, 860 records/s | | — |
| search index, built whole | 10.6 s, 1,785 records/s | | < 15 min (about 9 min at this rate) |
| `verify-koha` | 49.8 s | 186 MiB | — |
| `export` (MARC21, 14 MB) | 12.1 s | 49 MiB | — |
| `import` of that file | 19.7 s, 960 records/s, plus about 13 s for the index | 87 MiB | > 2,000 records/s with the index |
| `backup now` (38 MB encrypted) | 6.1 s | 36 MiB | — |
| `backup verify` | 2.9 s | 26 MiB | — |
| `backup restore`, index rebuilt | 16.1 s | 257 MiB | — |
| OPAC search, 20 queries × 20 | median 3.7 ms, p95 7.5 ms | | p95 < 50 ms |
| API search, the same | median 3.6 ms, p95 7.4 ms | | — |
| OPAC record, first opening (346 pages) | median 1.6 ms, p95 2.1 ms | | p95 < 30 ms |
| OPAC record, opened again | median 1.0 ms, p95 1.1 ms | | p95 < 30 ms |
| server memory at rest | 57 MiB, 106 MiB after the searches | | < 200 MB |

For comparison, Koha's OPAC on the same machine answered the same 20 queries, 3 times each after one warming pass, in a median of 1,375 ms (p95 2,214 ms).

## 3. What is slow, and the goal

- **MARC import: 960 records/s without the index, against the goal of 2,000 records/s with it.** The switch's catalog step is in the same range (860 records/s, matching included). For this library the whole switch takes under a minute, so this does not block the switch. It does fall short of doc 01's goal, and at this rate a catalog of a million records would take about 25 minutes to import. **Goal:** 2,000 records/s with indexing on this machine, measured with this tool. It goes on the list of gaps (6.6) with a `criterion` bench of the import, before any optimization (CLAUDE.md, "Desempenho").
- **The bench of the import (task 9.9).** `cargo bench -p elzevir --bench import` measures, with `criterion`, 2,000 records of the staff export imported into a fresh data directory, with the threads `elzevir import` uses: `with index` until the search index holds them all, as the server's index run builds it, and `import only` until the writer has committed the last one. On a 4-thread cloud container (2026-12-12, before any change), `import only` took 3.03 s (661 records/s) and `with index` 6.47 s (309 records/s): the index takes about as long as the writer, so both must get faster to reach the goal. The goal itself is measured on the oracle VM with `perf.py`, as in section 2.
- **Prepared statements in the writer (task 9.9, part b).** Half of the writer's time went to parsing SQL again: `Connection::execute` and `query_row` prepare their statement on every call. The statements the import runs for every record now come from the writer connection's statement cache (512 entries, room for all of them). Same container, same bench: `import only` 1.74 s (1,149 records/s, 42% less time) and `with index` 5.68 s (352 records/s). The index is now the larger part, about two thirds of the run.
- **Stable query plans (task 9.9, part c).** A `perf` profile of the index run showed 56% of its time in `sqlite3Reprepare`: SQLite marks a statement whose plan looked at a bound value (here the estimate of an `x = ?` term next to an `ORDER BY`, as in the reading of an Instance's statements), and rusqlite clears the bindings when a statement goes back to the connection's cache, so SQLite prepared the statement again on every use. Every connection now turns on SQLite's query planner stability guarantee (`SQLITE_DBCONFIG_ENABLE_QPSG`): plans no longer depend on bound values and cached statements stay prepared. The one plan that changes in practice is the `LIKE ?` of the authority suggestions' fallback (editing.md, item 63), which now scans the small `agent_variants` index instead of searching it; it already scanned `agents`, because of its `OR`. Same bench: `with index` 1.89 s (1,059 records/s, a third of the time before) and `import only` 1.09 s (1,842 records/s).
- **On the oracle after parts b and c (task 9.9, part d, 2026-12-12).** The release build of `main` at the merge of PR #872, on the same VM and copy as section 2, as section 1 describes: `switch-from-koha` of a fresh dump, `export` (14 MB), then three runs of `import --create-codes` of that file into a new folder, each followed by `serve` until the first `indexer.committed` line of its log. Medians: `import` 8.9 s (2,126 records/s, 30,034 Items, peak memory 87 MiB) and the index 6.2 s, so 15.1 s for the whole (1,253 records/s with the index), against 19.7 s and about 13 s on 2026-11-27. The import alone passes 2,000 records/s; with the index it is still short of the goal, which needs the whole in 9.5 s. Both halves must lose about a third of their time again.
- **Fewer index commits, and the index built alongside (task 9.9, part e).** The writer's per-command savepoint and the audit entry, and the savepoint around each Item, were still parsed on every use; they now come from the statement cache. Each index batch is one Tantivy commit, and the batch grew from 1,024 to 8,192 effects. And `elzevir import` now builds the index while it imports (`index_alongside`: a run every second, and a last one when the writer is done), instead of leaving it to the server. Same container, same bench (whose `with index` now indexes alongside): `with index` 1.52 s (1,319 records/s, 21% less time than 1.92 s) and `import only` 1.06 s (1,893 records/s, 3% less). The four threads of the container leave little room for the two halves to overlap. On the oracle, as in part d, seven runs of the release build: 10.1 to 10.4 s for the import with its index, median 10.2 s (1,855 records/s, peak memory about 380 MiB, against 87 MiB for the import alone, because the index writer's buffers now live in the same process), against 15.1 s before. Pauses between index runs of 50 ms, 250 ms, 2 s and 4 s gave 11.4, 10.6, 10.0 and 10.5 s; indexing only after the import, with the larger batches, 11.5 s. A larger page cache for the writer (64 MiB) and a larger WAL before checkpoints changed nothing, so the writer is bound by its own work, not by the disk. The goal of 9.5 s is 7% away; the writer is now the longer half.
- **The index on one thread while importing (task 9.9, part f).** Timed on the oracle, the last index run ended 0.15 s after the last record was stored, but the import itself took 9.7 s, against 8.9 s alone: the indexer, building documents and writing Tantivy on every core, slowed the import down. With the indexer on one thread (`ELZEVIR_SERIAL=index` gave the same), it still keeps up, and the import with its index takes 9.3 s in three runs out of three (2,034 records/s; the records stored at 8.6 s, the index done 0.5 s later), with a peak of 167 MiB instead of about 380 MiB. **The goal of 2,000 records/s with the index is reached.** `elzevir import` now always indexes on one thread, and so does the bench's `with index`. The bench grew from 2,000 to 20,000 records (100 copies of the fixture): with 2,000 the import ends before the first index run, so it only measured the last run, where one thread is slower (1.63 s against 1.55 s in the container). With 20,000, same container: `with index` 12.95 s against 13.42 s with the index on every core (1,545 records/s, 3.5% less time); the four threads of the container leave less to gain than the oracle's cores.
- Everything else is inside the goals.
  - The search is two orders of magnitude faster than Koha's on the same machine.
  - The full index at this rate would take about 9 minutes for a million records.
  - Memory at rest is about half the goal.

## 4. Edge cases

1. A command that fails is still timed, and its exit status is printed; the run goes on, so one failure does not hide the other numbers.
2. A search that finds nothing still counts its answer time. A record page is opened only for the Instances the searches found, so a hidden Instance is never asked for.
3. The numbers depend on the machine, so the tool asserts nothing: a later run on other hardware is written down with that machine's description.

## 5. Out of this version

- Circulation at the desk (checkout and checkin p95 < 25 ms): the copy has a single sanitized patron. The synthetic bench and the desk day cover the paths. Measuring them with real volume waits for a copy with patrons, on Paulo's machine.
- Load with many clients at once (`oha` or `k6`) and the nightly run in CI (doc 02, §6).
