# Import v4 roadmap · record the approved order in doc 03

## Goal

Record in doc 03 ("Universal import v4 track") the revised phase 4 order
that Paulo approved on 2026-12-16, from audit part D (PR #1021). Docs only.

## Done

Branch from `main`.

## Next

1. Edit the track table in `docs/architecture/03-reconstruction-strategy.md`.
2. Run `cargo xtask ci`, open the draft PR, delete this file last.
3. Then step 0: one small PR per finding B-01, B-03 and B-04 (part B,
   PR #1019), each on its own `claude/` branch.

## Decisions

Paulo approved the order in part D on 2026-12-16 ("Aprovo a ordem"). Still
open: the holdout format and size (needed only for step 4p) and whether the
domain ISMN fix (B-02) comes early or in step 4o. The table does not link to
part D's file, so this PR does not depend on PR #1021 merging first.

## Dead ends

None.

## How to check

```sh
cargo xtask ci
```
