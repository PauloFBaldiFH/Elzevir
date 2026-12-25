# Report Studio phase R0: what a compiled report costs

[ADR 0027](../adr/0027-compiled-report-queries.md) moves block reports from a 1,000-row sample in an isolated database to queries compiled by the server and run on a read connection of the operational database. Before any of that is built, this record answers four questions with numbers: how long such queries take as the collection grows, whether a deadline really stops one, what a long read costs the writer, and where the slow cases are. Nothing in the product changed; the measurement is one ignored test.

## How it was measured

The ignored test `report_engine_cost` in `crates/elzevir-store/tests/report_engine_cost.rs` builds a fictional library straight in the database, as a bulk import leaves it, and opens the store once so the planner's statistics are fresh ([T-MED-03](t-med-03-patron-record.md)). For `N` Items it writes `N/10` Works and Instances with a publisher and a date, `N/50` authors with one or two contributions per Work, 20 branches, up to 100,000 patrons with phone and e-mail, an open loan on one Item in 20 (half of them overdue), and `2N` closed loans spread over 700 days, a quarter of them on the first hundredth of the collection so a ranking has a head.

Then, on a read-only connection configured like the store's read connections, it runs fourteen queries written by hand in the shape the compiler would emit for entries of the [acceptance corpus](../specs/operations/report-acceptance-corpus.md): text columns, joins along to-one relations, a filter with bound values, grouping, ordering by a measure, and a limit. Each is run 21 times (5 when one run passes a second) and its query plan is printed. Beside them it times today's Studio on the same database: the sampled preview and the whole-collection scan in pages of 1,000 rows.

```sh
cargo test --release -p elzevir-store --test report_engine_cost -- --ignored --nocapture
```

`ELZEVIR_MEASURE_ITEMS` takes the list of sizes (default `30000,300000,2000000`), and `ELZEVIR_MEASURE_DIR` keeps the database to inspect plans by hand. One run on 2026-12-21, release profile, bundled SQLite 3.54.1, in a cloud container with four cores of an Intel Xeon at 2.10 GHz, 15 GB of memory, and a virtual disk, on this pull request's branch from `main` at `be7fbe82`. The whole run takes about five minutes. The test asserts row counts and that the deadline interrupts; it asserts nothing about speed, because machines vary. Times moved by up to a third between runs on this machine, so read them as orders of magnitude.

The three sizes stand for a single library (30,000 Items, 20 MB of database), a large one (300,000, 195 MB), and a network (2,000,000 Items with 4,000,000 closed loans, 1.2 GB).

## Results: compiled reads

Median and 95th percentile, in milliseconds.

| Read | 30,000 | 300,000 | 2,000,000 | How it is answered |
|---|---|---|---|---|
| Items in a call number range, page of 50 with title, first author, and branch | 0.05 / 0.11 | 0.07 / 0.12 | 0.06 / 0.09 | Index by shelf mark |
| The same, total | 0.05 / 0.06 | 0.15 / 0.19 | 0.56 / 0.62 | Index by shelf mark |
| Overdue loans at 5 granted branches with the patron, page of 50 | 0.04 / 0.08 | 0.06 / 0.10 | 0.07 / 0.13 | Index by due date |
| The same, total | 0.12 / 0.18 | 2.4 / 2.9 | 17.8 / 19.5 | Index by due date |
| Instances whose title contains a text, page of 50 with Item counts | 0.36 / 0.60 | 3.1 / 3.2 | 16.1 / 19.4 | Scan of Instances |
| Authors with their number of Works, page of 50 | 0.42 / 0.51 | 3.9 / 4.3 | 34.4 / 35.2 | Scan of an index |
| 50 most frequent publishers | 1.0 / 1.1 | 9.0 / 9.9 | 89.2 / 107 | Scan of Instances |
| Items not seen since a date, total | 2.9 / 3.6 | 26.2 / 35.8 | 171 / 287 | Scan of Items |
| Items not seen since a date, page of 50 by call number | 6.8 / 7.5 | 58.0 / 68.9 | 339 / 469 | Scan, then sort |
| Works, Instances, and Items counted once per level | 4.5 / 4.9 | 66.6 / 72.7 | 396 / 649 | Scan of Works |
| Checkouts per weekday in one month | 8.6 / 9.8 | 91.0 / 112 | 666 / 1,726 | Scan of closed loans |
| 50 most borrowed Works in one month, with all authors | 14.0 / 16.4 | 136 / 146 | 1,156 / 1,202 | Scan of closed loans |
| 50 most borrowed Works of all time, with all authors | 62.7 / 69.1 | 1,037 / 1,329 | 8,573 / 10,324 | Scan of closed loans, then a temporary index |
| The same, with loans counted per Item before the join | 13.7 / 17.3 | 180 / 187 | 1,028 / 2,347 | Scan of the index by Item |

An export of every Item with title, first author, and branch, streamed row by row as delimited text: 39 ms for 30,000 rows, 450 ms for 300,000, and 3.2 s for 2,000,000 rows (154 MB of text).

## Results: the Studio before `RS1-08`, on the same database

| Path | 30,000 | 300,000 | 2,000,000 |
|---|---|---|---|
| Sampled preview (`inventory_preview`, Items by branch) | 1.2 / 1.4 | 1.0 / 2.9 | 1.2 / 1.3 |
| Whole-collection scan of three integer columns (`visit_inventory_snapshot`) | 280 / 292 | 2,204 / 2,210 | 16,958 / 19,826 |

The whole-collection scan left the product, and this test, with `RS1-08`.

The sampled preview is fast because it reads 1,000 rows whatever the size, which is also why its numbers do not describe the collection. The whole-collection path took 17 s at 2 million Items for three integers per Item; the compiled export above reads the same Items with a title, an author, and a branch name in 3.2 s.

## Results: what the compiler emits (`RS1-08`)

The queries above were written by hand before a compiler existed. The ignored test `emitted_report_cost`, in the same file, runs the catalog reports of the acceptance corpus as definitions, through `ReportReader::run_report`, on the same library. A time is that of a whole run as the Studio makes it: the check of the account, a page of 50, and the exact total. Median and 95th percentile, in milliseconds.

| Report | 30,000 | 300,000 | 2,000,000 |
|---|---|---|---|
| C-01, every Item | 15.6 / 19.1 | 116 / 149 | 1,030 / 1,173 |
| C-02, a range of record numbers | 5.6 / 5.8 | 3.7 / 4.3 | 4.2 / 4.5 |
| C-07, withdrawn Items | 10.6 / 11.3 | 24 / 26 | 132 / 142 |
| C-13, Items with no barcode | 14.2 / 14.7 | 56 / 64 | 390 / 402 |
| C-14, Items not seen since a day | 22 / 22 | 81 / 114 | 802 / 821 |
| C-17, every Item in full | 7.0 / 7.3 | 5.6 / 5.9 | 15.8 / 16.2 |
| C-21, a range of call numbers | 81 / 115 | 527 / 621 | refused at 5 s |
| C-23, between two years | 5.4 / 6.1 | 10.7 / 11.3 | 72 / 75 |
| Instances whose title contains a text | 9.0 / 9.4 | 55 / 70 | 289 / 339 |
| Items by branch | 35 / 37 | 449 / 484 | 2,423 / 2,820 |
| Items of Works, by whether the Work has any | 11.5 / 12.0 | 133 / 144 | 628 / 641 |
| Instances by publisher | 6.2 / 6.4 | 34 / 42 | 208 / 236 |

All the lines of `C-01`, read for a file, took 0.14 s, 1.9 s, and 7.4 s.

```sh
cargo test --release -p elzevir-store --test report_engine_cost emitted -- --ignored --nocapture
```

One run on 2026-12-22 on the same kind of container. It was compiling other work during part of the run, so these are upper marks more than typical times.

1. **Up to 300,000 Items every report answers in about half a second or less**, and most in under a tenth.
2. **At 2,000,000 one is refused on the screen: a range of call numbers.** The table of phase R0 has it under a millisecond because that query compared `upper(trim(call_number))`, which has an index. A report compares call numbers as the shelf orders them, by the rule of the inventory, which no index holds, so it works out the key of every Item, for the page and again for the total. The refusal says to narrow the filter, and the file has 60 seconds instead of 5 (that one was not measured). A stored key with its index would bring it back to the first table; it needs a migration, and no library of that size asks for it yet.
3. **A summary by branch takes 2.4 s at 2,000,000 Items**, the slowest that answers. It reads every Item twice, once for the page and once for the number of groups.

### Loans, and the index by day of issue (`RS4-01`)

The same test runs four reports of loans, then drops the two indexes by day of issue and runs them again. A report of loans reads the open and the closed ones together, and its month has 177,000 loans at the largest size. Median and 95th percentile, in milliseconds.

| Report | 30,000 | 300,000 | 2,000,000 |
|---|---|---|---|
| Loans of one month, with title and branch | 10.2 / 10.6 | 150 / 172 | 1,343 / 1,369 |
| The same, with no index | 26 / 29 | 262 / 298 | 1,797 / 1,851 |
| Loans of one month, by day | 8.2 / 8.6 | 87 / 88 | 720 / 750 |
| The same, with no index | 24 / 25 | 194 / 219 | 1,273 / 1,286 |
| Every loan, by branch | 70 / 80 | 663 / 802 | refused at 5 s |
| The same, with no index | 68 / 73 | 658 / 666 | 4,759 / 4,834 |
| Items by times lent | 36 / 41 | 374 / 387 | 2,781 / 2,896 |
| The same, with no index | 35 / 36 | 416 / 637 | 2,766 / 2,812 |

One run on 2026-12-23 on the same kind of container, from the branch of `RS4-01`.

1. **A month of loans is three times faster in a single library and about twice as fast in a large one.** Both indexes are used, by the same expression of the day, whatever the branches ("Why it is not 47 ms", below).
2. **The two reports with no period do not use the index**, as expected: their times with and without it are the same, within the noise of one run.
3. **Every loan ever made, by branch, stands at the limit at 2,000,000 Items** (4,000,000 loans): it answered in 4.8 s in one half of the run and was refused at 5 s in the other. The refusal says to add a filter, and a period is the natural one.

**Why it is not 47 ms.** In phase R0 the count of a month by weekday fell from 666 ms to 47 ms with the same two indexes. Here it falls from 1,273 ms to 720 ms. The plan of what the compiler emits for "Loans of one month, by day" is right:

```text
CO-ROUTINE t1
  COMPOUND QUERY
    SEARCH loans USING INDEX loans_by_issue_day (<expr>>? AND <expr><?)
    UNION ALL
    SEARCH returned_loans USING INDEX returned_loans_by_issue_day (<expr>>? AND <expr><?)
SCAN t1
USE TEMP B-TREE FOR GROUP BY
```

The difference is what happens to each loan found. The query of phase R0 read only the day, which the index holds, and never opened the table. A report also asks which branch lent and which received, to show only what the account may see, so it opens the row of each loan of the month in the table, copies it out of the union, and works out its day again. A run does all of it twice, once for the page and once for the total. Taken apart by hand on 300,000 Items, median of nine runs:

| Lines of the month by day, page only | Time |
|---|---|
| The query of phase R0, over the returned loans | 1.7 ms |
| The compiled query | 43 ms |
| The same, without the test of the branches | 38 ms |
| The same, with the branches and the loan number also in the indexes | 42 to 46 ms |
| With those indexes, and the union giving only the day and the columns the report uses | 10 ms |

So the test of the branches costs little by itself, and a wider index alone changes nothing: the gain needs the wider index and a compiler that asks the union for less. It is not done here, because a month answers in 8 ms in a single library and in less than a second at 2,000,000 Items. It is the first thing to do if a library finds these reports slow, and it needs a migration.

## Results: a deadline, and the writer beside a report

**Deadline.** A progress handler that checks the clock every 1,000 virtual machine steps interrupted a deliberately hopeless join 100 ms after it started, at all three sizes, with SQLite's "interrupted" error. This is the mechanism the Studio's isolated database already uses; it works the same on a read connection.

**Writer.** After the store closes, a plain write connection in WAL mode makes 2,000 one-row transactions three times: alone, beside a reader that repeats the heaviest report, and beside a reader that holds one snapshot open for the whole time. At 2,000,000 Items:

| Writer | p50 | p95 | Slowest | WAL file after |
|---|---|---|---|---|
| Alone | 11 µs | 17 µs | 30.6 ms | 4.1 MB |
| Beside a repeated report | 31 µs | 60 µs | 1.3 ms | 8.2 MB |
| Beside one held snapshot | 43 µs | 77 µs | 0.9 ms | 8.2 MB |

A reader does not block the writer. Each write slows by some tens of microseconds, and the log grows past its usual ceiling while a snapshot is open, because a checkpoint cannot pass the oldest reader; here it doubled. The growth is bounded by the writes made while the read lasts, so a report with a deadline bounds it. The slowest write alone is a checkpoint.

## What the numbers say

1. **A page of a filtered list is instant at any size** when the filter or the order has an index: under 1 ms at 2 million Items for a call number range and for overdue loans with the patron. These are most of the corpus.
2. **A scan of the catalog is tens to hundreds of milliseconds at 2 million Items** and under 10 ms in a single library: a text search inside titles, a grouping by publisher, Items not seen. No index is needed for an interactive answer.
3. **Loan history is the expensive class.** A count over closed loans by period scans them all, because no index is ordered by the day of issue: 0.7 s for one month at 2 million Items. With an index on that day (built in 3.2 s at that size) the same count takes 47 ms:

   | Read, with an index by day of issue | 30,000 | 300,000 | 2,000,000 |
   |---|---|---|---|
   | Checkouts per weekday in one month | 0.67 / 0.75 | 6.7 / 7.4 | 46.5 / 65.8 |
   | 50 most borrowed Works in one month, with all authors | 3.8 / 4.9 | 107 / 134 | 1,049 / 1,125 |

   The ranking stays near a second at the largest size even with the index: its month has 177,000 checkouts, and each is followed to its Item and its Instance. That is the real cost of the report, not a missing index.
4. **The shape of the query matters as much as the index.** The ranking of all time takes 8.6 s when loans are joined to Items and then grouped, and 1.0 s when they are first counted per Item from the index by Item and then summed per Work: the same rows out, in an eighth of the time. But the same rewrite made the one-month ranking ten times slower in a trial by hand on SQLite 3.53.1 (10.4 s against 1.3 s), because it walks the index by Item to filter by date. No single shape is right for every report.
5. **Today's whole-collection path is the slowest thing measured** for what it returns, which is the case for replacing it rather than widening it.

## What follows for the roadmap

- **R1** sets the deadline and the page ceiling from these numbers. A first proposal, to be fixed in its specification: an interactive run is interrupted at 5 s with a refusal that says what to narrow; an export gets a longer deadline of its own.
- **R1 and R2** give each query shape the compiler emits a test that reads the query plan on a seeded database, so a change that turns an index search into a scan fails a test. This measurement stays as the wider check.
- **R4** asked for an index by day of issue on open and closed loans. `RS4-01` brought it, and the table of loans above has what it changed. The index by day of return already existed.
- **R8** repeats the writer measurement through the real store, with desks lending while reports run, as [T-MED-05](t-med-05-volume.md) did for the desk alone. It is done: [Reports beside the desk](reports-beside-the-desk.md).

## What this record does not show

- **Not the real writer.** The write connection here is a plain one, not the store's writer thread with its queue and its commands. The claim is about SQLite: a reader on a WAL database does not block the writer. How the desk feels it is in [Reports beside the desk](reports-beside-the-desk.md).
- **Not a real collection.** The data is regular: titles of equal length, 500 publishers, loans spread evenly. Real text is longer and real loans are seasonal. Orders of magnitude should hold; the constant factors will not.
- **Memory** of the streamed export was not measured here; it is in [Reports beside the desk](reports-beside-the-desk.md).
- **One machine, one run of each size**, with a virtual disk and the whole database in the system's file cache. A spinning disk and a cold cache are slower, as T-MED-05 notes for the desk.
- **The fourteen queries of the first table are not the compiler's.** They were written by hand as it was meant to write them. What it really emits is in its own table.
