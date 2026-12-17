# Report Studio same-credit matching

## Goal
Match one Agent and one controlled role on the same Work contribution, once per Work, Instance or Item. Keep independent predicates unchanged.

## Done
122fa229 closed the initial handoff. CI noticed the line wrap after grouping the budget test. Ran rustfmt again and confirmed cargo fmt --all --check passes. Local xtask CI and all eight localization tests passed.
30893d30 delivered the editor. The corrected operand-budget test now passes with all 14 relationship tests, both browser checks, formatting, Clippy and deny. Added a fixture note for the two benchmark modes.
41ad93e2 implemented the core. Added two single-selection pickers to the existing keyboard editor and the English Chromium regression. Both the full English flow and a pt-BR fixture with crossed and repeated credits passed, including two 64-bit IDs, replacement, undo, SQL conversion, count, preview, full JSON, save, reopen and definition import.
85d73a46 records the red tests. Added the typed membership key, fixed same-credit lookup, block conversion, benchmark and field metadata. All distinct-parent and export checks passed. The three-clause budget test needed grouping for the block parser. Rerun pending.
bd1f5129 opened draft PR #1072. Added the specification and red tests. Conversion rejected the new filter. 12 related tests passed and two failed as expected.
Reviewed PR #1049, the expansion plan, role lookup and SQL isolation. No overlapping PRs.

## Next
3. Verify focused test rerun, cost, workspace checks and CI. Remove this file in the last commit.

## Decisions
Use the existing contribution and Relator tables. One agent and role pair consumes two of the 16 operands. Keep role and Agent identifiers exact.

## Dead ends
Combining independent existence tests cannot enforce the same credit. Koha guided catalog joins do not describe native BIBFRAME contributions.

## How to check
Run `cargo test --locked -p elzevir-store --lib reports::subject_tests`, the Chromium Studio flow, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check`, `cargo xtask ci`, `cargo nextest run --workspace --all-targets --locked --no-fail-fast`, `cargo test --doc --workspace --locked`. Compare with a single-credit DISTINCT query and rerun inventory_preview.
