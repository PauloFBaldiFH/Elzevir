# T-MED-01: the desk's wait in the writer queue while a long write runs

Item `T-MED-01` of the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) is a gate before the first new batch (`W2-23`) and the batches after it (`W3-04`, `W3-05`, `W3-06`). It measures how long a checkout at the desk waits while a batch of 1,000 Items and an import of 10,000 records run. The budget is a 95th percentile under 50 ms with 8 desks and one batch in progress. Pass 3 named the risk without measuring it: the store has one writer, so a long write holds every other write until it ends (Pass 3, document 80, section 2).

## How it was measured

The Criterion bench `crates/elzevir/benches/writer_queue.rs` grows out of the Pass 3 measurement `p3_measure_writer_queue`. It uses the real store, with its single writer, group commit, default queue of 1,024 commands and up to 256 commands per transaction. Eight desk threads each lend an Item and take it back, again and again, with no pause between operations. Every checkout is timed from its first attempt until the writer answers. When the queue is full, the store answers "busy", which the desk shows as "The system is busy. Try again." (`circulation-busy`). The bench counts each of those answers and tries again 10 ms later, as an operator would. Four loads run beside the desks:

| Load | What it is |
|---|---|
| Nothing else | The Pass 3 baseline. |
| Batch of 1,000 Items | `CatalogCommand::ChangeItems` over 10 Instances with 100 Items each, which moves their home branch back and forth. It is one transaction per change, run again as soon as the last one ends. This is the existing batch action (docs/specs/catalog/batch.md, at most 5,000 Items). |
| Import of 10,000 records | `import_marc21` with the repository's 200-record staff export repeated 50 times, without barcodes, run again as soon as it ends. It is what `elzevir import` and the staff import screen do: one command per record, queued with `submit_waiting`, which waits whenever the queue is full. |
| Batch and import | Both at once. |

```sh
cargo bench -p elzevir --bench writer_queue
```

Two runs on 2026-12-20, on `main` at `0e8cf50`, release (bench) profile, in a cloud container with four cores of an Intel Xeon at 2.30 GHz and a virtual disk. Criterion took 10 samples per load over 20 to 40 s. The percentiles cover every checkout timed in the samples and the warm-up. All data is fictional or from the repository's test fixture.

## Results

Checkout wait in milliseconds, first run, then the second. "Busy" counts the times a desk was told to try again.

| Load | Checkouts | p50 | p95 | p99 | Maximum | Busy | Load done in the first run |
|---|---|---|---|---|---|---|---|
| Nothing else | 53,064 / 43,912 | 1.4 / 1.5 | **6.7 / 6.5** | 8.5 / 8.3 | 31.6 / 25.7 | 0 / 0 | — |
| Batch of 1,000 Items | 9,936 / 11,008 | 6.6 / 8.8 | **14.0 / 16.5** | 18.4 / 21.1 | 27.0 / 35.8 | 0 / 0 | 2,566 changes |
| Import of 10,000 records | 232 / 232 | 353 / 552 | **854 / 874** | 863 / 906 | 1,038 / 907 | 32 / 43 | 40,000 records |
| Batch and import | 168 / 168 | 639 / 593 | **953 / 895** | 958 / 912 | 958 / 915 | 22 / 16 | 51 changes, 40,000 records |

Criterion's mean checkout wait in the two runs was 1.9 and 1.9 ms with nothing else, 7.8 and 9.1 ms with the batch, 414 and 465 ms with the import, and 844 and 659 ms with both.

The baseline is higher than Pass 3's (p95 3.2 ms). Here each desk also takes the Item back, so 16 commands compete instead of 8.

## What the numbers say

- **The batch of 1,000 Items is inside the budget.** One change of 1,000 Items holds the writer for about 8 ms (2,566 changes in 20 s), and the desk's 95th percentile goes from 6.5 to 6.7 ms up to 14 to 16.5 ms. At this size the batch does not need to be split into smaller transactions. The 5,000-Item maximum of the same batch action was not measured. Five times the work suggests about 40 ms of hold, close to the budget, but that is an estimate.
- **The import is far outside the budget, and it is not a long transaction.** The import already writes one record per command, in transactions of up to 256. The wait comes from the queue. The import fills all 1,024 places and keeps them full, so a desk command that gets in waits behind up to 1,024 records. The writer took about 1,330 records per second in this run (40,000 in 30 s), and 1,024 records at that rate is about 0.77 s, which matches the measured median and 95th percentile. When the queue is full, the desk is refused with "busy": 32 and 43 times in 232 checkouts.
- **Splitting batches would not fix the import.** The roadmap card planned that, if the wait went over the budget, every new batch would be split into smaller transactions with a common identifier. The import is already split. What it lacks is a limit on how far ahead of the desk it may queue, or priority for the desk.

## A merge of 200 Items (`W3-04`)

ADR 0026, decision 11, asks for the merge of two records with 200 Items on this bench, because a merge is one transaction. The load `merge of 200 Items` merges a record with 200 Items into another, with its Work and Hub going to the bin, and undoes the merge, again and again, beside the same eight desks:

```sh
cargo bench -p elzevir --bench writer_queue -- "nothing|merge"
```

Two runs on 2026-12-22, in a cloud container with four cores, in milliseconds, first run then the second:

| Load | Checkouts | p50 | p95 | p99 | Maximum | Busy | Load done in the first run |
|---|---|---|---|---|---|---|---|
| Nothing else | 36,152 / 33,128 | 2.0 / 2.3 | **7.9 / 8.7** | 9.4 / 10.7 | 47.1 / 26.0 | 0 / 0 | — |
| Merge of 200 Items | 13,264 / 12,424 | 6.0 / 6.9 | **17.1 / 18.5** | 19.9 / 21.5 | 50.9 / 47.1 | 0 / 0 | 1,685 merges and undoings |

A merge took 6.5 and 7.4 ms at the median, from the request to the answer, and its undoing 5.8 and 6.8 ms. The desk stays inside the budget of 50 ms with merges that never stop, which no library does. A merge stays one transaction.

## The decision this asks for

This pull request changes no behavior, as the card requires. The measurement asks for a decision before `W2-23` and before any long-running import runs beside the desk in production.

1. **Batches like the 1,000-Item change** stay one transaction (14 to 16.5 ms at the 95th percentile with 8 desks). A new batch measures itself with this bench at its largest size. It is split into smaller transactions with a common identifier only if it goes over the budget there.
2. **Imports and anything else that queues many commands with `submit_waiting`** need one of these, measured with this bench before choosing:
   - **A small window.** The import keeps at most a few dozen records waiting in the queue, for example 32. The desk then waits behind at most that many, about 25 ms at this machine's rate. The queue stays first in, first out, and the cost is somewhat smaller group commits for the import.
   - **The desk first.** The writer takes commands submitted with `submit` (the desk, the forms) ahead of those submitted with `submit_waiting`. An import still fills a transaction of up to 256 records (about 190 ms of writing), so this needs smaller import transactions too.

   The small window touches one place (`crates/elzevir-store/src/import.rs` and the queue it uses) and keeps the writer simple. It is the likely first step. The choice belongs to the lane that owns the next batch item (`W2-23`).

   Done on 2026-12-25 with the small window; the next section has the numbers.

## The import with a small window (6b)

Delivery 6b of the import plan took the first way, the small window (Paulo, 2026-12-25). Commands sent with `submit_waiting` hold at most `StoreConfig::bulk_window` places of the queue, and wait for a place outside it. A place is free again when the writer takes its command. So a desk waits behind the transaction in progress and one window, never behind a full queue. The queue stays first in, first out, and `submit` does not change.

One run of 20 s for each load on 2026-12-25, release (bench) profile without LTO, in a cloud container with four cores, in milliseconds. This machine is slower than the one of the first table: with nothing else running, its 95th percentile is 21.8 ms instead of 6.7. A window of 1,024 is the queue as it was.

```sh
ELZEVIR_BENCH_WINDOW=1024 cargo bench -p elzevir --bench writer_queue -- "nothing|import"
```

| Import of 10,000 records, window | Checkouts | p50 | p95 | p99 | Maximum | Busy | Import alone, records per second |
|---|---|---|---|---|---|---|---|
| 1,024, as before | 120 | 736.8 | **981.4** | 983.1 | 983.1 | 16 | 1,243 |
| 32 | 1,224 | 77.9 | **111.8** | 120.1 | 340.4 | 0 | not measured |
| 16 | 2,008 | 50.9 | **77.5** | 89.1 | 109.4 | 0 | 1,096 |
| **8, chosen** | 2,712 | 27.8 | **43.9** | 50.5 | 59.1 | 0 | 1,031 |

- **The window is 8.** It is the largest of the four inside the budget of 50 ms on this machine, and no desk was told to try again. The 32 suggested above came from the faster machine.
- **The import alone is 17% slower**, 1,031 records per second instead of 1,243 (20,000 records in 19.4 s instead of 16.1 s, ten runs each), because fewer records share a transaction. A million records would take about 16 minutes instead of 13.
- **With the batch of 1,000 Items at the same time**, a window of 32 gave 139.4 ms against 1,227.6 ms before. A window of 8 was not measured with it.

## The change of many patrons (W2-23)

`W2-23` measured its batch with the same bench before it was finished. The load "change of 20,000 patrons" moves the end of the enrolment of 20,000 patrons, the largest list the screen accepts, and opens a new batch as soon as the last one ends. The change goes to the writer in slices of 500 patrons, one command and one transaction each, and each slice waits for the one before it. So the desk waits behind at most one slice.

Three samples of 20 to 30 s on 2026-12-22, release (bench) profile, in a cloud container with four cores. The first ran beside the test suite, the others on a quiet machine. The base now holds 20,000 patrons, and both rows below use it.

| Load | Checkouts | p50 | p95 | p99 | Maximum | Busy | Load done |
|---|---|---|---|---|---|---|---|
| Nothing else | 6,320 / 8,224 | 14.6 / 11.8 | **21.1 / 18.0** | 25.2 / 21.4 | 46.4 / 30.4 | 0 / 0 | — |
| Change of 20,000 patrons, quiet machine | 3,968 / 4,248 | 21.8 / 22.1 | **37.1 / 35.2** | 47.9 / 42.2 | 57.3 / 50.7 | 0 / 0 | 26 / 28 changes |
| Change of 20,000 patrons, beside the test suite | 4,192 | 21.0 | **40.6** | 54.4 | 68.2 | 0 | 32 changes |

- **The change stays inside the budget** of 50 ms at the 95th percentile, and no desk was told to try again. It adds about 17 ms to the wait of a desk with nothing else running.
- **The size of the base weighs more than expected.** With nothing else running, the same bench and the same binary give a 95th percentile of 7.7 ms with 164 patrons in the base and 18.0 ms with 20,064. So part of what the checkout or the return does costs more as the number of patrons grows. The change of many patrons does not cause it, and its cause was not looked for here.

## What this does not cover

- The import measured here maps on every core while the desks run. A machine with fewer cores, or a slower disk, writes fewer records per second, and the wait behind 1,024 records grows in proportion. Windows and a spinning disk are part of `T-MED-05`.
- The other batch that Pass 3 named (confirming a reviewed import page of 1,024 titles) was not measured with this bench; a recipe confirmed whole was, in the last section. Seen from the command line, the confirmation of a page of 1,024 titles takes about 0.3 s, most of it in one transaction, and a loan that arrives then waits for it ([a recipe at scale](../evidence/import-v4/scale/README.md)).
- The desks were measured at the store. HTTP, the page, and the network add their own time on top.
- The busy answers were retried after 10 ms. A person reading the message and trying again takes longer, so the operator's wait in that case is longer than shown.

## The change of many records (W3-05)

`W3-05` changes one property in up to 5,000 records ([changing many records at once](../specs/catalog/record-batches.md)). Each record costs more than a patron: its image is read before and after, the change goes through the functions of the record form, and the record is indexed and checked against the quality rules again. Four loads were added to the bench, over 5,000 records with the descriptions of the Koha export: a text of the Instances ("text in 500 records", "text in 5,000 records") and a subject of the Works ("subject in 500 records", "subject in 5,000 records"). Each opens a new batch as soon as the last one ends.

One run of 20 s for each load on 2026-12-23, release (bench) profile, in a cloud container with four cores, in milliseconds:

| Load, slices of 50 | Checkouts | p50 | p95 | p99 | Maximum | Busy | One batch, median and longest |
|---|---|---|---|---|---|---|---|
| Nothing else | 9,600 | 8.5 | **14.0** | 16.6 | 24.8 | 0 | — |
| Text in 500 records | 4,728 | 18.3 | **29.7** | 39.5 | 71.0 | 0 | 206 and 339 |
| Text in 5,000 records | 3,808 | 21.1 | **33.6** | 43.9 | 60.1 | 0 | 2,189 and 2,499 |
| Subject in 500 records | 4,360 | 19.2 | **33.1** | 43.0 | 62.1 | 0 | 220 and 430 |
| Subject in 5,000 records | 3,752 | 22.1 | **39.2** | 50.7 | 99.7 | 0 | 2,318 and 2,578 |

- **The batch stays inside the budget** of 50 ms at the 95th percentile, and no desk was told to try again. The size of the batch does not matter much, because the desk waits for a slice.
- **The slice is of 50 records.** A first run with slices of 100 gave 39.8 ms at the 95th percentile with the text in 500 records, against 29.7 ms with 50, and a batch of 500 took 151 ms instead of 206. The smaller slice leaves room for a slower machine, and 5,000 records still take less than 3 s with eight desks at work.

## A recipe confirmed whole (ADR 0048)

[ADR 0048](../adr/0048-confirming-a-whole-recipe-import.md) writes a whole import after one confirmation, in small parts. A part is one command and one transaction, and the next one is sent only after its answer. So a desk waits behind at most one part. The load writes titles with one copy each, part after part, while the eight desks lend and return.

One run of 20 s for each size on 2026-12-25, release (bench) profile without LTO, in a cloud container with four cores, in milliseconds:

| Titles in a part | Checkouts | p50 | p95 | p99 | Maximum | Busy | Titles written |
|---|---|---|---|---|---|---|---|
| 16 | 5,288 | 16.0 | **23.9** | 26.3 | 33.5 | 0 | 21,360 |
| 32 | 4,288 | 18.9 | **27.6** | 34.2 | 48.6 | 0 | 34,368 |
| **64, chosen** | 3,808 | 24.2 | **33.0** | 34.9 | 38.5 | 0 | 61,056 |
| 128 | 2,472 | 34.9 | **46.8** | 65.4 | 99.9 | 0 | 79,104 |
| 256 | 1,688 | 57.9 | **71.7** | 83.6 | 97.3 | 0 | 108,032 |

- **A part has 64 titles.** It stays inside the budget of 50 ms at the 95th percentile with room for a slower machine. A part of 128 is inside it too, but only just, and its longest waits are twice as long. No desk was told to try again.
- **A title with many copies makes a longer part.** Here each has one. A part of 64 titles with many copies each was not measured.

## The titles of a package (W7-04)

The file that the vendor of an electronic package sends each month is read and put in use in slices of 50 titles, one command and one transaction each, and each slice waits for the one before it. The load "package of 30,000 titles" sends a file of 30,000 titles, puts it in use, and then sends the file of the next month, in which 500 titles come in, 500 leave, and 500 change, while the eight desks lend and return.

```sh
cargo bench -p elzevir --bench writer_queue -- "package of 30,000 titles"
```

One run of 20 s for each load on 2026-12-31, release (bench) profile without LTO, in a cloud container with four cores, in milliseconds. This machine is slow: with nothing else running, its 95th percentile is 22.1 ms.

| Load | Checkouts | p50 | p95 | p99 | Maximum | Busy |
|---|---|---|---|---|---|---|
| Nothing else | 5,568 | 13.9 | **22.1** | 25.9 | 35.0 | 0 |
| Package of 30,000 titles | 5,072 | 16.2 | **25.2** | 29.0 | 34.5 | 0 |

The first file, with every title new, took 20.1 s from the first slice to the last beside the desks, so the run ended before the second month was in use: the change of a month was not timed on its own. The desk stays inside the budget of 50 ms, and no desk was told to try again.

## Other systems that write (`U-04`)

The staff API lets another system register patrons, at most 300 calls a minute for each ([staff-api.md](../specs/operations/staff-api.md), item 16). The load "ten systems at their limit" has ten of them do so without rest, all at the same moments, while the eight desks lend and return. Each registration is written and its call is kept on record.

```sh
cargo bench -p elzevir --bench writer_queue -- "ten systems at their limit"
```

Two runs of 20 s for each load on 2027-01-01, release (bench) profile, in a cloud container with four cores, in milliseconds, first run then the second. This machine is slow: with nothing else running, its 95th percentile is 26 to 30 ms.

| Load | Checkouts | p50 | p95 | p99 | Maximum | Busy | Patrons registered |
|---|---|---|---|---|---|---|---|
| Nothing else | 4,288 / 4,288 | 20.5 / 23.1 | **30.1 / 27.2** | 32.9 / 32.8 | 36.8 / 44.6 | 0 / 0 | — |
| Ten systems, every write queued as it comes | 3,312 / 3,480 | 24.2 / 23.1 | **58.4 / 57.2** | 73.2 / 65.3 | 105.1 / 96.8 | 0 / 0 | 1,211 / 1,180 |
| Ten systems, one write in the queue at a time | 3,584 / 3,584 | 27.2 / 26.4 | **35.6 / 33.8** | 44.5 / 39.1 | 69.6 / 59.1 | 0 / 0 | 845 / 863 |

- **The writes of other systems take turns.** One registration takes about 4 ms of the writer. Ten that arrive together put some 40 ms in front of a desk, which went over the budget of 50 ms. With one in the queue at a time, whichever the system, the desk is inside it.
- **The second run of the middle row shared the machine with a build** that took one of its cores. The first did not, and was over the budget too.
- **The systems pay for it.** At this load they registered about 37 patrons a second instead of 50, and each waited longer for its answer. No desk was told to try again.
