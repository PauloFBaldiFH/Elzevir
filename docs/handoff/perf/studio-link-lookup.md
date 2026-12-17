# Cost of Work relationship filters in Studio

## Goal
Measure lookup, write and replacement costs on sparse and repeated BIBFRAME Work links. Keep the same direction, count semantics, foreign keys and digest. Change the index only if measurements justify it.

## Done
f8e488b0 opened draft PR #1116. Isolated WAL fixtures show a large gap on a missed kind at 1,000 repeats. Gathered insert, rebuild, storage and read measurements at four densities. Added a Criterion benchmark to the existing elzevir harness and started it in the dev profile.
Inspected the target index, the #1107 predicate and the existing Criterion harness. #1115 proposes invoice migration 199. Do not reuse its slot.

## Next
1. Measure filtered previews, write cost, index bytes and rebuild time.
2. Decide on schema and document evidence. If justified, verify upgrade and rollback safety after integrating the latest main.
3. Run all gates and remove this handoff before marking the PR ready.

## Decisions
Keep Criterion in the existing binary bench crate. Only synthetic catalogs are needed. Preserve the leading target column for incoming references.

## Dead ends
A hit alone does not measure the cost of excluding an absent relationship kind. Koha guided reports do not expose this native BIBFRAME predicate.

## How to check
Run cargo fmt --all --check, cargo deny check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo xtask ci and cargo nextest run --workspace --all-targets --locked --no-fail-fast. Compare both layouts on the same bounded report queries.
