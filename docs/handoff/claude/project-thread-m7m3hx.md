# Handoff: lane E of evolution wave 1 (W1-10, W1-11 PR 1, W1-10-E)

## Goal

One pull request at a time on `claude/project-thread-m7m3hx`:

1. **W1-10**: the Q7 dump (`tools/schema-discovery/tramavelho-q7/input/dump.sql`)
   is inventoried by the `sql-values` reader without manual edits. Done when
   the inverted Pass 1 probe passes (9 tables, 7,150 rows, per-table counts
   equal to the answer key), an unknown session line is still refused with
   its byte and reason, and the existing import tests pass. The key engine
   stays frozen.
2. **W1-11 PR 1**: restoration states where the previous database copy is,
   retention becomes typed configuration, removal needs confirmation and is
   audited.
3. **W1-10-E**: proposed ADR on orphan references as graded evidence, plus a
   blind evaluation protocol. Study only.

## Done

- (nothing committed yet)

## Next

1. W1-10: let the inventory accept the session lines the projection already
   accepts (`values/snapshot.rs`), spec, tests, holdout converter.

## Decisions

- W1-10 also fixes the holdout converter (`mysql_to_csv.py`, finding F1-02):
  the card's delivery names it, the holdout data has not arrived, and the
  engine is untouched.

## Dead ends

- None yet.

## How to check

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test source_inspection
```
