# Handoff: claude/import-keys-scale-harness

## Goal

Roadmap step 4j, first PR: a harness that measures time, memory and disk of
key, composite and role inference on synthetic sets (100k and 1M rows, 64
tables), with the baseline recorded. Done when the example builds in CI and
`docs/evidence/import-v4/key-scale.md` holds the baseline.

## Decisions

- An example binary, not a test: it needs a release build and reads
  `VmHWM` after resetting it through `/proc/self/clear_refs`.
- Tables are generated while the inspector reads them, so memory is the
  inspector's own. No new dependency.
- "100 tables" is measured at 64, the `MAX_SOURCE_MEMBERS` staging limit.
- README link waits for the last 4j PR to avoid a conflict with #1030.

## Done

- Harness and baseline on this branch (see `git log`).

## Next

1. Draft PR, CI; delete this file before it leaves draft.
2. Next 4j PR: one grouping pass for unary keys with buckets spilled to the
   staging directory, a named spill budget counted in the batch quota, and
   an incomplete result in place of a refusal. That changes the report and
   the limits, so write the spec (and an ADR if needed) first and ask Paulo.

## Dead ends

- None.

## How to check

```sh
cargo run --release -p elzevir-app --example key_scale -- keys 100000 5 2
cargo clippy -p elzevir-app --all-targets --locked -- -D warnings
```
