# IA8a ISBN review

## Goal
Explain a check digit mismatch in the existing staff alert, while preserving the
typed value and keeping the operator in charge of correction.

## Done
Verified IA5b integration and reviewed the field and all consumers at 9a5c61ec.
Only #1015 overlaps (different import keys in the language packs).
Started with a8ba1f07. Added the field contract and acceptance tests. Chromium
failed on the unchanged server because the alert lacked the candidate.

## Next
Implement, test and recheck main.

## Decisions
Use the catalog checksum rules. No provider, write, new wire field or change
to source capture, import or matching. Reject stale feedback per identifier row.

## Dead ends
None.

## How to check
Run cargo nextest run --workspace --all-targets --locked, cargo fmt --all --check,
cargo clippy --workspace --all-targets --locked -- -D warnings, cargo xtask ci,
cargo deny check and verify a changed field during an outstanding response.
