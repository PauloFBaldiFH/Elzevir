# Key inference at scale: baseline (step 4j)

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
