# What each Zstandard setting costs in a backup

The operations panel offers three compression profiles for a backup: Fast (level 1), Balanced (level 3, the default) and Compact (level 7), all with one thread ([backup.md](../specs/operations/backup.md#local-backup-with-zstandard)). This measurement checks whether those choices are right, and whether other levels, several threads or a longer search for repetition would be worth a change.

**Result: nothing changes.** The three profiles are well placed, the format stays as it is, and no setting measured here is good enough to replace one of them.

## How it was measured

```sh
cargo bench -p elzevir --bench backup_compression
```

The bench builds catalogs of 20,000 records with the real import, from the repository's 200-record test export, and compresses the resulting SQLite database with the same `zstd` crate as the program. Three inputs:

| Input | What it is |
| --- | --- |
| Repeated phrases | The export copied 100 times with distinct names, subjects and series. Titles and notes repeat every 200 records, so it compresses better than a real catalog. |
| Repeated words | The same, but every other text is drawn word by word and the numbers are random. No phrase repeats, so it compresses worse than a real catalog. |
| Digital objects | 256 MiB of random bytes, which stand for PDF and JPEG files that are compressed already. |

Each step runs in its own process, three times, and the table keeps the fastest. "Write" includes the synchronization to disk. "Read back" is decompression alone, without the integrity checks that a restore also makes. Memory is the peak of the process. "Long" is Zstandard's search for repetition over the whole 8 MiB window, the largest the program accepts on restore, so an archive written that way would still open in the current versions.

Run on 2026-12-22, bench profile with `CARGO_PROFILE_BENCH_LTO=off`, in a cloud container with four cores of an Intel Xeon at 2.10 GHz and a virtual disk. `ELZEVIR_BENCH_RECORDS` changes the catalog size and `ELZEVIR_BENCH_DIR` keeps the catalogs between runs.

## Results

| Input | Level | Threads | Long | Size | Ratio | Write | Read back | Memory, write | Memory, read |
|---|---|---|---|---|---|---|---|---|---|
| repeated phrases, 309.8 MB | 1 | 1 | no | 43.2 MB | 7.17 | 0.64 s (485 MB/s) | 0.19 s | 6 MiB | 6 MiB |
| repeated phrases, 309.8 MB | 3 | 1 | no | 37.8 MB | 8.19 | 1.29 s (240 MB/s) | 0.20 s | 8 MiB | 8 MiB |
| repeated phrases, 309.8 MB | 5 | 1 | no | 35.3 MB | 8.79 | 1.75 s (177 MB/s) | 0.19 s | 10 MiB | 7 MiB |
| repeated phrases, 309.8 MB | 7 | 1 | no | 32.6 MB | 9.50 | 2.94 s (105 MB/s) | 0.20 s | 13 MiB | 7 MiB |
| repeated phrases, 309.8 MB | 9 | 1 | no | 16.9 MB | 18.31 | 2.35 s (132 MB/s) | 0.12 s | 20 MiB | 9 MiB |
| repeated phrases, 309.8 MB | 12 | 1 | no | 15.1 MB | 20.50 | 3.96 s (78 MB/s) | 0.11 s | 49 MiB | 9 MiB |
| repeated phrases, 309.8 MB | 3 | 1 | yes | 16.8 MB | 18.48 | 1.52 s (204 MB/s) | 0.11 s | 15 MiB | 14 MiB |
| repeated phrases, 309.8 MB | 7 | 1 | yes | 15.2 MB | 20.35 | 2.16 s (144 MB/s) | 0.11 s | 20 MiB | 13 MiB |
| repeated phrases, 309.8 MB | 3 | 2 | no | 37.3 MB | 8.30 | 0.49 s (635 MB/s) | 0.23 s | 50 MiB | 8 MiB |
| repeated phrases, 309.8 MB | 3 | 4 | no | 37.3 MB | 8.30 | 0.37 s (830 MB/s) | 0.28 s | 70 MiB | 8 MiB |
| repeated phrases, 309.8 MB | 7 | 2 | no | 32.6 MB | 9.52 | 1.46 s (213 MB/s) | 0.23 s | 58 MiB | 8 MiB |
| repeated phrases, 309.8 MB | 7 | 4 | no | 32.6 MB | 9.52 | 0.93 s (332 MB/s) | 0.21 s | 86 MiB | 8 MiB |
| repeated words, 315.7 MB | 1 | 1 | no | 49.3 MB | 6.41 | 0.73 s (432 MB/s) | 0.20 s | 6 MiB | 6 MiB |
| repeated words, 315.7 MB | 3 | 1 | no | 43.0 MB | 7.34 | 1.08 s (294 MB/s) | 0.21 s | 8 MiB | 7 MiB |
| repeated words, 315.7 MB | 5 | 1 | no | 40.6 MB | 7.78 | 2.27 s (139 MB/s) | 0.23 s | 10 MiB | 7 MiB |
| repeated words, 315.7 MB | 7 | 1 | no | 37.7 MB | 8.37 | 2.92 s (108 MB/s) | 0.19 s | 13 MiB | 8 MiB |
| repeated words, 315.7 MB | 9 | 1 | no | 34.6 MB | 9.13 | 4.01 s (79 MB/s) | 0.20 s | 20 MiB | 10 MiB |
| repeated words, 315.7 MB | 12 | 1 | no | 33.1 MB | 9.54 | 7.76 s (41 MB/s) | 0.19 s | 50 MiB | 10 MiB |
| repeated words, 315.7 MB | 3 | 1 | yes | 38.7 MB | 8.16 | 1.88 s (168 MB/s) | 0.23 s | 15 MiB | 14 MiB |
| repeated words, 315.7 MB | 7 | 1 | yes | 34.6 MB | 9.13 | 3.47 s (91 MB/s) | 0.20 s | 20 MiB | 14 MiB |
| repeated words, 315.7 MB | 3 | 2 | no | 42.5 MB | 7.43 | 0.49 s (648 MB/s) | 0.22 s | 50 MiB | 8 MiB |
| repeated words, 315.7 MB | 3 | 4 | no | 42.5 MB | 7.43 | 0.43 s (740 MB/s) | 0.23 s | 70 MiB | 8 MiB |
| repeated words, 315.7 MB | 7 | 2 | no | 37.6 MB | 8.39 | 1.61 s (196 MB/s) | 0.29 s | 59 MiB | 7 MiB |
| repeated words, 315.7 MB | 7 | 4 | no | 37.6 MB | 8.39 | 1.01 s (313 MB/s) | 0.27 s | 87 MiB | 8 MiB |
| digital objects, 268.4 MB | 1 | 1 | no | 268.4 MB | 1.00 | 0.44 s (615 MB/s) | 0.07 s | 6 MiB | 6 MiB |
| digital objects, 268.4 MB | 3 | 1 | no | 268.4 MB | 1.00 | 0.54 s (497 MB/s) | 0.07 s | 8 MiB | 7 MiB |
| digital objects, 268.4 MB | 5 | 1 | no | 268.4 MB | 1.00 | 0.59 s (458 MB/s) | 0.07 s | 10 MiB | 7 MiB |
| digital objects, 268.4 MB | 7 | 1 | no | 268.4 MB | 1.00 | 0.64 s (420 MB/s) | 0.07 s | 13 MiB | 7 MiB |

## What the numbers say

- **Compression is not what makes a backup slow.** A database of 316 MB takes about 1 second at level 3. Reading it back takes about 0.2 seconds at any level.
- **The three profiles are distinct and useful.** On repeated words, level 7 makes the file 12% smaller than level 3 and takes nearly three times as long. Level 1 makes it 15% larger and saves a third of the time.
- **Higher levels cost more than they give.** Level 12 saves 12% over level 7, for nearly three times the time and four times the memory.
- **Several threads are not worth their memory here.** Four threads save about 0.7 seconds at level 3 and take 70 MiB instead of 8 MiB. A modest server feels the memory more than the seconds.
- **The long search is the only real candidate, and it needs real data.** On repeated words it saves 10% at level 3 and 8% at level 7, for 0.8 and 0.6 seconds more. On repeated phrases it saves half the file, but only because the phrases repeat every 200 records. The gain in a real catalog lies between the two and was not measured.
- **Digital objects do not shrink at any level**, and cost about half a second per 256 MiB.

## Not measured

A real catalog, a slow processor (Raspberry Pi or an old laptop), a hard disk, and databases above 316 MB. Time and size should grow in proportion to the database, and memory should not grow, because the compressor only holds its window; that is an expectation, not a result.
