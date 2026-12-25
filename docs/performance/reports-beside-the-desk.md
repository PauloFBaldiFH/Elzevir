# Reports beside the desk, and the largest files

Card `RS8-02` of the [report roadmap](../architecture/03-reconstruction-strategy.md#report-studio-phases-r5-to-r8-adr-0027). The [first measurement](report-engine-cost.md) showed that a reader does not block a plain write connection. This one repeats it with the real store: its writer, its queue, the commands of the desk, and a report on a schedule, whose result is itself one long write.

## How it was measured

`crates/elzevir-store/tests/report_engine_cost/desk.rs`, over the fictional library of the first measurement: at 2,000,000 Items it has 200,000 Works, 100,000 patrons, and 4,100,000 loans.

- **The desks** are those of [T-MED-01](t-med-01-writer-queue.md): eight threads that lend an Item and take it back again and again for 30 seconds, with no pause, so between 1,100 and 1,400 writes each second. The wait of each checkout and checkin goes from the call to the answer of the writer. The budget is the one of that item: a 95th percentile under 50 ms.
- **The schedule** does what the server does for it: it claims the day, reads the whole report, and keeps the result. It starts again as soon as it ends, where a real one runs once a day.
- **The person** has the other of the two places for reports, and reads a page or a file of every Item again and again.

```sh
ELZEVIR_MEASURE_ITEMS=30000,2000000 cargo test --release -p elzevir-store --test report_engine_cost -- --ignored --nocapture --test-threads=1 desk::
```

Measured on 2026-12-25, in a cloud container with four cores and a virtual disk. All data is fictional.

## The desk

Wait of a checkout, in milliseconds. The checkins are the same within 0.3 ms at the 95th percentile.

| 2,000,000 Items | p50 | p95 | p99 | Slowest |
|---|---|---|---|---|
| Alone | 5.1 | 10.5 | 12.9 | 28 |
| Beside a schedule that reads every loan and keeps 50 lines | 4.8 | 7.8 | 10.4 | 88 |
| Beside one that keeps 10,000 Items, the most a result has | 5.0 | 8.0 | 14.1 | 133 |
| Beside one that keeps 10,000 loans with their patrons | 7.2 | 9.4 | 10.4 | 695 |
| The same, and a person who reads pages | 6.6 | 10.7 | 13.7 | 509 |
| The same, and a person who downloads every Item | 6.7 | 11.6 | 15.1 | 339 |

| 30,000 Items | p50 | p95 | p99 | Slowest |
|---|---|---|---|---|
| Alone | 4.5 | 10.0 | 12.2 | 46 |
| Beside a schedule that reads every loan and keeps 50 lines | 6.5 | 13.2 | 16.5 | 42 |
| Beside one that keeps 10,000 Items | 5.9 | 33.0 | 43.2 | 58 |
| Beside one that keeps 10,000 loans with their patrons | 6.0 | 13.6 | 68.1 | 96 |
| The same, and a person who reads pages | 9.7 | 21.1 | 87.7 | 136 |
| The same, and a person who downloads every Item | 7.5 | 18.4 | 76.8 | 138 |

No desk was told that the system is busy. The schedule ran:

| | Runs in 30 s, at 30,000 / 2,000,000 Items | Reading, median | Keeping, median |
|---|---|---|---|
| Every loan, 50 lines | 621 / 24 | 34 ms / 1.2 s | 6 ms / 64 ms |
| 10,000 Items | 253 / 27 | 71 ms / 0.96 s | 37 ms / 87 ms |
| 10,000 loans with their patrons | 73 / 2 | 0.32 s / 27.8 s | 75 ms / 689 ms |

1. **The desk stays within its budget beside every load, at both sizes.** The 95th percentile is at most 33 ms against the 50 ms, with schedules that never stop. At 30,000 Items the wait grows more because the same report is read in a tenth of the time or less, so there are nine to 36 times more results to keep. A schedule that runs once keeps one.
2. **The slowest wait is that of the keeping,** because the writer does one thing at a time. The largest result there can be takes it 40 to 90 ms, once a day for each schedule.
3. **At 2,000,000 Items one wait reached 0.7 s, and it is not the keeping itself.** With no desk lending, the same result is kept in 43 ms, and the one of 50 lines in 3 ms. While a report is read, SQLite cannot move what the desks write from its log to the database. The report of loans with patrons read for 28 s beside eight desks with no pause, and the log grew to 1.3 GB. The first write after the reading ends moves it all, and the others wait for it. It takes both a very long reading and thousands of writes during it. People at eight desks make some tens of writes in 28 s, by estimate and not by measure, where these made 30,000, so nothing changes in the store because of this.
4. **The list of loans with patrons is the slow one to read** at this size, 23 s alone, because it puts 4,100,000 loans in order to give 10,000. It is within the 60 s of a run nobody waits for, and a period makes it short.

## The largest files

Every Item with title, author, call number, and branch, 12 columns, written to a temporary file as the page of a report does. The memory is that of the program itself (`RssAnon`), read at each tenth of the lines.

| Format | Lines | File | Time | Memory before | At the first tenth | At the last |
|---|---|---|---|---|---|---|
| CSV | 2,000,000 | 178 MB | 9.3 s | 10.1 MB | 11.4 MB | 11.4 MB |
| JSON | 2,000,000 | 246 MB | 12.3 s | 9.8 MB | 11.4 MB | 11.4 MB |
| ODS | 1,000,000 | 46 MB | 6.6 s | 9.8 MB | 11.9 MB | 11.9 MB |
| XLSX | 1,000,000 | 23 MB | 8.7 s | 10.4 MB | 11.9 MB | 11.9 MB |

**The memory is flat**, the same at each of the ten readings, and within 0.3 MB of that for a file of 30,000 lines. The two spreadsheets stop at a million because a sheet has 1,048,576 rows; Elzevir refuses more and says so. Each file is well within the 60 s a file may take.

## What this record does not show

- **The reading of the report by its web page.** The words of each cell are not looked up here, and no browser downloads the file. Memory was measured in a program that has only the store.
- **Real collections and slow disks**, as in the first measurement. The log of point 3 would take longer to move on a spinning disk.
- **The spread between runs.** The tables have one run of each size. Another at 2,000,000 Items gave 95th percentiles between 8 and 13 ms, and a slowest wait of 720 ms.
