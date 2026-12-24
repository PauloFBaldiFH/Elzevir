# CN-19: call numbers in a large collection

Part 2 of CN-19 of the [call number roadmap](../architecture/call-number-roadmap.md): what the
check, the batch, the labels and the preview cost in a large collection, and what a batch does to
the desks that lend at the same time.

## How it was measured

The ignored test `cn_19_measure_call_numbers` in `crates/elzevir/tests/call_number_measure.rs`,
on fictional data it generates: 100,000 records through the real MARC21 import, with Dewey
numbers and authors; two Items each, 200,000 in all; one book in ten numbered only `F`, as small
libraries number all their fiction; one profile for every Item, with three letters of the author.
The database takes 574 MB.

- **The desks.** 12 desks lend and take back Items of their own through the real store with its
  one writer, 20 ms apart: alone for 10 seconds, beside a batch that writes 20,000 numbers (the
  most one may have), and beside its undoing. A wait counts from the first attempt.
- **The pages.** The real server, asked 30 times each on the loopback interface, once its search
  index is whole and it has been quiet for 30 seconds. The preview is asked 50 times by one
  person, and by four at once.

```sh
cargo test --release -p elzevir --test call_number_measure -- --ignored --nocapture
```

One run on 2026-12-24, release profile, in a cloud container with four cores, 15 GB of memory and
a virtual disk. The measurement asserts that everything answered and nothing about speed.

## Results

Milliseconds.

| 12 desks lending | Checkouts | p50 | p95 | p99 | Slowest |
| --- | --- | --- | --- | --- | --- |
| Alone, 10 s | 5,024 | 1.3 | 5.7 | 7.6 | 31.0 |
| Beside 20,000 numbers being written, 1.6 s | 602 | 6.3 | **11.6** | 38.8 | 45.6 |
| Beside their undoing, 1.5 s | 552 | 8.0 | **12.5** | 14.3 | 15.8 |

With no desk lending, the 20,000 numbers take 1.0 s.

| 200,000 Items | p50 | p95 | Slowest |
| --- | --- | --- | --- |
| Check of the whole list, a part of 1,000 | 105 | 110 | 120 |
| The same, over books that all have the number `F` | 108 | 166 | 167 |
| Check of one record, found by its title | 2.9 | 3.8 | 4.0 |
| The batches of call numbers | 0.5 | 0.9 | 1.6 |
| Labels to replace, 20,000 waiting, a page of 100 | 12.7 | 19.6 | 20.5 |
| Preview in the grid, one person | 90 | 91 | 103 |
| Preview in the grid, four at once | 90 | 96 | 151 |

The check of all the 200,000 Items as a file takes 20.8 s and 20.6 MB, sent as it is read. The
server had at most 491 MB in memory.

## What it found

**A number of thousands of books stopped the check.** For each Item, the check looked for the
other books with its number, and compared each of them with the Item's book. Over 10,000 books
numbered `F` a part of 1,000 took more than 10 seconds, and the measurement gave up on it. The
check and the review now keep the answer for a number of 20 books or more, and count the same.
The writer had the same comparison, so a batch could have held the desks: it now stops at the
first other book, which is all it needs to know.

## What the numbers say

- **A batch of the largest size does not stop the desk.** The 95th percentile of a checkout goes
  from 5.7 to 11.6 ms for under two seconds, inside the 50 ms of
  [T-MED-01](t-med-01-writer-queue.md).
- **The preview grows with the collection**, because it reads every number of the area to find
  the neighbors (section 22 of the [specification](../specs/catalog/call-number.md)): 13 ms with
  24,000 Items, 90 ms with 200,000. It would pass a tenth of a second soon after that.
- **Right after a large import, until the search index is whole, readings are slow.** A part of
  the check took about 1.1 s then. The index of 100,000 records took 26 s.

## Limits proposed for a release

They come from this run and are a proposal: 50 ms for the 95th percentile of a checkout beside a
batch; 500 ms for a part of the check and 200 ms for a preview, with 200,000 Items.

## Not measured

Windows, a spinning disk, several branches, UDC and Library of Congress numbers in this volume,
printing, and a computer as slow as the ones small libraries have.
