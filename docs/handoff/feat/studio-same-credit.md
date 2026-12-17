# Report Studio same-credit matching

## Goal
Match one Agent and one controlled role on the same Work contribution, once per Work, Instance or Item. Keep independent predicates unchanged.

## Done
Reviewed PR #1049, the expansion plan, role lookup and SQL isolation. No overlapping PRs.

## Next
1. Specify the condition and reproduce a cross-credit false positive with tests.
2. Implement typed inputs and bounded matching in the shared analytical catalog and store.
3. Reuse the keyboard selectors, verify SQL conversion, saving, exports, accessibility, cost and CI. Remove this file in the last commit.

## Decisions
Use the existing contribution and Relator tables. One agent and role pair consumes two of the 16 operands. Keep role and Agent identifiers exact.

## Dead ends
Combining independent existence tests cannot enforce the same credit. Koha guided catalog joins do not describe native BIBFRAME contributions.

## How to check
Run `cargo test --locked -p elzevir-store --lib reports::subject_tests`, the Chromium Studio flow, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check`, `cargo xtask ci`, `cargo nextest run --workspace --all-targets --locked --no-fail-fast`, `cargo test --doc --workspace --locked`. Compare with a single-credit DISTINCT query and rerun inventory_preview.
