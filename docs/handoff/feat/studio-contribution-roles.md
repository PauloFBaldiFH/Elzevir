# Report Studio contribution roles

## Goal

Filter Works, Instances and Items by controlled contribution role through the shared catalog, SQL and keyboard editor. Count each parent once and preserve saved definitions and exports.

## Done

- 2c078303 recorded the plan in draft PR #1049.
- 2e21087e added the specification and failing distinct-parent regression. The initial SQL conversion refused the new predicate with Filter.

- Reviewed the expansion plan, BIBFRAME role storage, existing language and agent membership, PR overlap and repository rules at c644a912. No overlapping PR.

- 0c62d967 implemented catalog, predicate, vocabulary lookup, reader and Studio route. All 13 relation tests and the two-role BIBFRAME fixture pass.

- a7a57ce7 added the three templates, shared term picker, English and Portuguese labels, and browser assertions. The binary builds. The English Studio end-to-end suite passed. In pt-BR, keyboard selection of aut returned the same 14 distinct Works in the preview and full JSON export. Saving, reopening and importing retained the role ID.

- Added a --role-filter mode for inventory_preview. Format, deny and Clippy passed before the benchmark addition. Full workspace tests, xtask and another Clippy run are in progress.

## Next

1. Check all gates, run role and baseline benchmarks, and record the results. Remove this file in the last commit and mark the PR ready.

## Decisions

Use the contribution's local role term ID in the Relator vocabulary. A separate Agent predicate tests Work membership independently. Keep display labels outside SQL and saved operands.

## Dead ends

No invoice data source is available yet. No changes to acquisition accounting.

## How to check

Run `cargo test --locked -p elzevir-store --lib reports::subject_tests`, `cargo test --locked -p elzevir-store --test bibframe_coverage`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check`, `cargo xtask ci`, `cargo nextest run --workspace --all-targets --locked --no-fail-fast`, `cargo test --doc --workspace --locked` and the Studio browser flow. Compare repeated roles and multiple matching IDs with a distinct-parent query.
