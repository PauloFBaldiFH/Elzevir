# Handoff: claude/project-thread-xkg3ll (lane 11, measurements)

## Goal

T-MED-03 (why the patron record grows with the library, M-5), then T-MED-01 (writer
queue with a long transaction, criterion bench), then the container part of T-MED-05.
One pull request at a time, opened ready only when complete.

## Done

- T-MED-03: cause found and fixed (uncommitted at first write of this file).

## Next

1. T-MED-03: record `docs/performance/t-med-03-patron-record.md`, checks, PR.
2. T-MED-01 after the merge, restarting the branch from main.
3. T-MED-05 (container part) after that.

## Decisions

- The record grows because statistics gathered while `patrons` held one row make the
  planner scan `patrons` in `PATRON` and in the guarantees read, even on `p.id = ?`.
  `PRAGMA optimize` at shutdown never refreshes them (it only checks tables the writer
  connection planned with statistics). Fix: `PRAGMA optimize = 0x10012` at store opening,
  in `writer.rs`, no schema change.
- The measurement seeds statistics of a one-patron library (`seed(.., true)`) to reproduce
  Pass 3; `t_med_02` keeps its empty-library seed (`false`).

## Dead ends

- On today's main with the original seed (stats of an empty library) the record did not
  grow: empty tables write no statistics, so the planner uses its defaults.

## How to check

```sh
cargo test -p elzevir-store --lib opening_the_store
cargo test --release -p elzevir --test patron_search_measure p3_measure_staff_pages -- --ignored --nocapture
```
