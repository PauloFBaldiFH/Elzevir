# A recipe at scale (step 6b)

How long an import recipe takes at 1,000, 100,000 and 999,999 titles (a
member holds at most 1,000,000 lines with its header), before and after two
corrections. Specification: `import-recipe.md`, "Writing a recipe", point 11.
Every source is fictional and made by the script.

```sh
cargo build --release -p elzevir --bin elzevir --example undo_import
mkdir work
python3 -I measure.py target/release/elzevir work 999999 --copies 1 --pages 2
python3 -I measure.py target/release/elzevir work2 100000 --copies 2 --all
python3 -I measure.py target/release/elzevir work3 100000 --patrons --all
target/release/examples/undo_import work2/data 7
```

`measure.py` runs `elzevir import` step by step, each step a process, and
gives its time and the most memory it held.

## What was slow

**1. Every page read the whole source again.** Each page of 1,024 titles
checked every byte of the set, rehearsed the whole recipe and read the
subject member to its end, once to review and once more to confirm. So the
cost of a page grew with the size of the source, and the cost of the source
with its square. Now the first page does that once and keeps where each block
of 1,024 rows is and its SHA-256. A later page reads its own blocks and
checks those digests.

**2. The writer kept a copy of what a page changed.** Every command ran in a
savepoint, so that a refused one leaves the others of its transaction alone.
Inside a savepoint, SQLite copies each database page before its first change,
and with the copies in memory it walks through all of them after every
statement. A page with copies of titles touches many places of a large
catalog, and its last pages took two to four times as long as its first ones.
Now a page of an import has a transaction of its own and needs no savepoint.
The commands queued before it are answered before it starts.

## Results

2026-12-25, release build without LTO, in a cloud container with four cores
and 15 GiB of memory. Seconds; "review" and "confirm" are the two steps of a
page.

A page, once the first was read:

| Source | Before: review, confirm | After: review, confirm |
|---|---|---|
| 1,000 titles, 2 copies each (its only page) | 0.10, 0.36 | 0.09, 0.35 |
| 100,000 titles, 2 copies each | 1.60, 1.25 | 0.05, 0.36 |
| 999,999 titles | 4.02, 5.24 | 0.04, 0.22 |
| 999,999 titles, 1 copy each | 8.56, 10.24 | 0.06, 0.31 |

The steps before it, which did not change, and the first review, which still
reads everything:

| Source | Stage | Propose | Rehearse | First review |
|---|---|---|---|---|
| 100,000 titles, 2 copies each | 0.05 | 3.1 | 0.8 | 2.6 |
| 999,999 titles | 0.13 | needs two tables | 2.8 | 3.9 |
| 999,999 titles, 1 copy each | 0.27 | 12.9 | 6.4 | 17.7 |

Whole sources, every page reviewed and confirmed, after the corrections:

| Source | Pages | Total | Confirm: median, 95th percentile, longest | Most memory | Data folder |
|---|---|---|---|---|---|
| 100,000 titles, 200,000 copies | 98 | 50 s | 0.40, 0.55, 0.66 | 90 MiB | 306 MiB |
| 300,000 titles, 600,000 copies | 293 | 152 s | 0.39, 0.63, 1.26 | 117 MiB | 930 MiB |
| 999,999 titles, no copies | 977 | 322 s | 0.27, 0.34, 3.90 | 96 MiB | 1,428 MiB |
| 100,000 patrons | 98 | 41 s | 0.33, 0.49, 0.66 | 54 MiB | 46 MiB |

- The third row was measured with the first correction alone, and the last one
  while other work ran on the machine.
- With the first correction alone, the 300,000 titles took 212 s and the
  slowest twentieth of the confirmations 1.08 s or more.
- Before, 977 pages at the 9.3 s of the second page would be about two and a
  half hours without copies, and about five with one copy each. That is an
  estimate: those pages were not all run.

Resuming is reviewing the next page in a new process, which is what every
line above does.

Undoing (`undo_import`), five records at a time, as the staff screen does:

| Import | Records per second | Longest wait for one slice |
|---|---|---|
| 100,000 titles, 200,000 copies, undone to the end in 226 s | 443 | 43 ms |
| 999,999 titles, the first 56,185 in 90 s, then stopped | 624 | not measured |

At that rate a million titles take about half an hour to undo.

## What this leaves open

- **A page holds the writer for about 0.3 s**, and a loan that arrives then
  waits for it. The budget of the desk is 50 ms. It happens once for each
  page a person confirms.
- **A million titles are 977 reviews and 977 confirmations by hand.** The
  machine needs six minutes; the person needs far more. Confirming all pages
  at once, in smaller ones, would solve both, and it would change what
  [ADR 0016](../../../adr/0016-recipe-catalog-write.md) decided, so it is
  Paulo's decision.
- Patrons were timed up to 100,000, not up to a million.
- The titles here are in alphabetical and numerical order. A real catalog
  arrives in any order and touches more places of the database for each page.
