# Key inference at scale (step 4j)

## After one-pass discovery (version 3)

Measured with the same example on `main` at b855f607 (after PRs #1034 to
#1039), release build, on the same kind of machine: 4-core Intel Xeon at
2.10 GHz with 15 GiB of memory. The `keys` reader now runs the one-pass
engine with its buckets in files, under the binary's 1 GiB spill budget
(`MAX_KEY_SPILL_BYTES`); the example keeps them in a temporary directory
and reports the most bytes they held at once in the Disk column. The
`composite` and `roles` rows were measured later, with #1042 and #1043
(paths and junctions on the one-pass engine), on the same machine.

```sh
cargo run --release -p elzevir-app --example key_scale -- keys <rows> <columns> <tables>
```

A table holds at most 1,000,000 lines with its header
(`MAX_TABLE_ROWS`), so the largest runs use 999,999 data rows.

| Reader | Tables | Rows per table | Columns | Time | Memory growth | Disk | Result |
|---|---|---|---|---|---|---|---|
| keys | 2 | 100000 | 3 | 314 ms | 17 MiB | 14 MiB | 9 pairs, complete |
| keys | 2 | 100000 | 5 | 549 ms | 26 MiB | 24 MiB | 25 pairs, complete |
| keys | 2 | 999999 | 3 | 3176 ms | 27 MiB | 145 MiB | 9 pairs, complete |
| keys | 2 | 999999 | 5 | 5783 ms | 27 MiB | 248 MiB | 25 pairs, complete |
| keys | 2 | 999999 | 8 | 9468 ms | 27 MiB | 401 MiB | 64 pairs, complete |
| keys | 64 | 1000 | 3 | 94 ms | 6 MiB | 4 MiB | 567 pairs, complete |
| keys | 64 | 1000 | 5 | 163 ms | 9 MiB | 7 MiB | 1575 pairs, complete |
| keys | 64 | 10000 | 3 | 978 ms | 27 MiB | 43 MiB | 567 pairs, complete |
| keys | 64 | 10000 | 5 | 1733 ms | 27 MiB | 74 MiB | 1575 pairs, complete |
| keys | 64 | 100000 | 3 | 10502 ms | 27 MiB | 443 MiB | 567 pairs, complete |
| keys | 64 | 100000 | 5 | 19480 ms | 27 MiB | 770 MiB | 1575 pairs, complete |
| keys | 64 | 150000 | 5 | 27194 ms | 27 MiB | 1023 MiB | 1375 pairs, incomplete: 8 members dropped (spill) |
| composite | 2 | 100000 | 3 | 606 ms | 17 MiB | 14 MiB | 18 pairs, 0 paths, complete |
| composite | 2 | 100000 | 5 | 1058 ms | 26 MiB | 24 MiB | 50 pairs, 0 paths, complete |
| composite | 2 | 999999 | 3 | 6444 ms | 27 MiB | 145 MiB | 18 pairs, 0 paths, complete |
| composite | 2 | 999999 | 5 | 11765 ms | 27 MiB | 248 MiB | 50 pairs, 0 paths, complete |
| composite | 2 | 999999 | 8 | 19861 ms | 27 MiB | 401 MiB | 128 pairs, 0 paths, complete |
| composite | 64 | 1000 | 3 | 205 ms | 7 MiB | 4 MiB | 1134 pairs, 0 paths, complete |
| composite | 64 | 1000 | 5 | 331 ms | 10 MiB | 7 MiB | 3150 pairs, 0 paths, complete |
| composite | 64 | 10000 | 3 | 1974 ms | 28 MiB | 43 MiB | 1134 pairs, 0 paths, complete |
| composite | 64 | 10000 | 5 | 3613 ms | 27 MiB | 74 MiB | 3150 pairs, 0 paths, complete |
| composite | 64 | 100000 | 3 | 21606 ms | 28 MiB | 443 MiB | 1134 pairs, 0 paths, complete |
| composite | 64 | 100000 | 5 | 39823 ms | 28 MiB | 770 MiB | 3150 pairs, 0 paths, complete |
| roles | 2 | 100000 | 3 | 491 ms | 17 MiB | 14 MiB | 9 pairs, 0 junctions, complete |
| roles | 2 | 100000 | 5 | 870 ms | 26 MiB | 24 MiB | 25 pairs, 0 junctions, complete |
| roles | 2 | 999999 | 3 | 4933 ms | 27 MiB | 145 MiB | 9 pairs, 0 junctions, complete |
| roles | 2 | 999999 | 5 | 8892 ms | 27 MiB | 248 MiB | 25 pairs, 0 junctions, complete |
| roles | 2 | 999999 | 8 | 14910 ms | 27 MiB | 401 MiB | 64 pairs, 0 junctions, complete |
| roles | 64 | 1000 | 3 | 156 ms | 6 MiB | 4 MiB | 567 pairs, 0 junctions, complete |
| roles | 64 | 1000 | 5 | 281 ms | 9 MiB | 7 MiB | 1575 pairs, 0 junctions, complete |
| roles | 64 | 10000 | 3 | 1514 ms | 27 MiB | 43 MiB | 567 pairs, 0 junctions, complete |
| roles | 64 | 10000 | 5 | 2755 ms | 27 MiB | 74 MiB | 1575 pairs, 0 junctions, complete |
| roles | 64 | 100000 | 3 | 15965 ms | 26 MiB | 443 MiB | 567 pairs, 0 junctions, complete |
| roles | 64 | 100000 | 5 | 29444 ms | 27 MiB | 770 MiB | 1575 pairs, 0 junctions, complete |

- Every case that version 1 refused now finishes in the `keys` reader:
  five columns at 100,000 rows, any width at 999,999 rows, and 64 tables of
  10,000 and 100,000 rows. B-07 is closed for this reader.
- Memory stays flat at about 27 MiB whatever the size; the cost moved to
  disk, which grows with the cells compared and stays under the 1 GiB
  budget up to 64 tables of 100,000 rows at five columns (770 MiB).
- Past the budget the run ends with a result, not a refusal: at 64 tables
  of 150,000 rows, eight members were left out with budget `spill`, the
  report says `complete: false`, and no pair is a `candidate`.
- The pair counts match the baseline wherever both finished (9, 567 and
  1,575), as the property tests require.
- The 64-member staging limit is checked by the binary when files are
  staged, not by the engine, so the example could run 100 tables; that
  size cannot be staged and is left out of the table.
- The `composite` and `roles` readers now finish every size that the `keys`
  reader finishes, with the same flat memory and the same disk peak, since
  each member's analysis frees its buckets before the next one starts.
- The `composite` reader analyzes the child and then each candidate parent
  once, so it reports both sets of pairs (18 where `keys` reports 9) and
  takes about twice the time. The `roles` reader adds one counting pass
  over the child, about 1.5 times the time of `keys`.
- The generated tables have no chains and no junction tables, so these runs
  measure the cost of looking for them, not of following them; the
  property tests of #1042 and #1043 check that paths and junctions match
  the earlier engines.
- B-07 is closed for all three readers.

## Baseline before one-pass discovery

Measured with `crates/elzevir-app/examples/key_scale.rs` on `main` at
6d7b156d, release build, on a 4-core Intel Xeon at 2.10 GHz with 15 GiB of
memory. The tables are generated row by row while the inspector reads them,
so the memory column is the inspector's own: the growth of the peak
resident set (`VmHWM`) after resetting it. Key inference keeps everything in
memory today, so it uses no disk.

```sh
cargo run --release -p elzevir-app --example key_scale -- <keys|composite|roles> <rows> <columns> <tables>
```

Member 1 is the parent table (numeric id, unique title, 13-digit code);
the others are children (own id, a reference to a random parent id, a
barcode). Columns beyond three are extra unique text. The child under
inspection is member 2. All values are generated.

| Reader | Tables | Rows per table | Columns | Time | Memory growth | Result |
|---|---|---|---|---|---|---|
| keys | 2 | 100000 | 3 | 436 ms | 50 MiB | 9 pairs |
| composite | 2 | 100000 | 3 | 658 ms | 62 MiB | 9 pairs, 0 paths |
| roles | 2 | 100000 | 3 | 676 ms | 62 MiB | 9 pairs, 0 junctions |
| keys | 2 | 100000 | 5 | 310 ms | 36 MiB | refused: key comparison budget exceeded |
| composite | 2 | 100000 | 5 | 1684 ms | 93 MiB | refused: key comparison budget exceeded |
| roles | 2 | 100000 | 5 | 1702 ms | 93 MiB | refused: key comparison budget exceeded |
| keys | 2 | 1000000 | 3 | 283 ms | 35 MiB | refused: key comparison budget exceeded |
| composite | 2 | 1000000 | 3 | 524 ms | 147 MiB | refused: key comparison budget exceeded |
| roles | 2 | 1000000 | 3 | 526 ms | 147 MiB | refused: key comparison budget exceeded |
| keys | 2 | 1000000 | 5 | 270 ms | 36 MiB | refused: key comparison budget exceeded |
| composite | 2 | 1000000 | 5 | 576 ms | 149 MiB | refused: key comparison budget exceeded |
| roles | 2 | 1000000 | 5 | 583 ms | 149 MiB | refused: key comparison budget exceeded |
| keys | 100 | 10000 | 3 | 966 ms | 5 MiB | refused: key comparison budget exceeded |
| composite | 100 | 10000 | 3 | 0 ms | 0 MiB | refused: select a child in a set of at least two tables |
| roles | 100 | 10000 | 3 | 0 ms | 0 MiB | refused: select a child in a set of at least two tables |
| keys | 100 | 10000 | 5 | 824 ms | 8 MiB | refused: key comparison budget exceeded |
| composite | 100 | 10000 | 5 | 0 ms | 0 MiB | refused: select a child in a set of at least two tables |
| roles | 100 | 10000 | 5 | 0 ms | 0 MiB | refused: select a child in a set of at least two tables |
| keys | 64 | 10000 | 3 | 911 ms | 5 MiB | refused: key comparison budget exceeded |
| composite | 64 | 10000 | 3 | 1312 ms | 144 MiB | refused: key comparison budget exceeded |
| roles | 64 | 10000 | 3 | 1350 ms | 143 MiB | refused: key comparison budget exceeded |
| keys | 64 | 1000 | 3 | 98 ms | 1 MiB | 567 pairs |
| composite | 64 | 1000 | 3 | 206 ms | 14 MiB | 567 pairs, 0 paths |
| roles | 64 | 1000 | 3 | 213 ms | 14 MiB | 567 pairs, 0 junctions |
| keys | 64 | 1000 | 5 | 200 ms | 1 MiB | 1575 pairs |
| composite | 64 | 1000 | 5 | 532 ms | 25 MiB | 1575 pairs, 0 paths |
| roles | 64 | 1000 | 5 | 540 ms | 25 MiB | 1575 pairs, 0 junctions |

- Three columns at 100,000 rows work; five columns at 100,000 rows and any
  size at 1,000,000 rows are refused with "key comparison budget exceeded"
  (B-07, reproduced in a release build). The refusal does not say which
  budget stopped the run.
- Composite and role inference refuse more than 64 members
  (`MAX_SOURCE_MEMBERS`, the staging limit for one source set), so "100
  tables" in the roadmap exit is measured at the 64-member limit. Plain key
  inference does not check that limit but hits its budget first.
- 64 tables of 10,000 rows are refused by every reader; 64 tables of 1,000
  rows pass, with 1,575 of the 2,048 allowed pairs at five columns.
- The next PRs of 4j replace the per-member caps with one grouping pass that
  spills to the batch's staging directory, and rerun this table.
- The import evidence README links this page once 4j has its after
  figures, so this PR does not touch the README that #1030 also extends.
