# Match a target Work and relationship kind on one link

## Goal
Select a Work, Instance or Item only if one direct outgoing Work link has both the requested target and kind. Preserve row identity in the editor, SQL and exports.

## Done
57f4c6e5 implemented the shared pair. Added the localized keyboard controls and Chromium checks. Reused field labels and updated the report script cache key. Browser and workspace validation in progress.
67b2bc42 specified and tested the new predicate. Added the typed pair and snapshot check. All 15 membership tests now pass. Confirmed both Work IDs use the target index in EXPLAIN QUERY PLAN.
d39e5afa opened PR #1107. Spec and regression coverage added. Both the independent parent comparison and hidden-key paging failed with Filter before implementation. The other 13 membership tests passed.
Reviewed the existing target-only filter, stored link direction and pair handling on contributions. PR #1106 shares locale files for unrelated import messages.

## Next
3. Verify Chromium, costs and workspace checks, then remove this file.

## Decisions
Reuse the catalog's ordered operands and the target index. Keep integer codes as stored. Use the existing parent templates. No new migration or permission.

## Dead ends
Separate existence probes can combine a translation to one target with a different link to another. Koha guided reports do not represent this native BIBFRAME operation.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::subject_tests, cargo test --locked -p elzevir-store --test expression, cargo fmt --all --check, cargo deny check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo xtask ci, cargo nextest run --workspace --all-targets --locked --no-fail-fast and the Studio Chromium tests.
