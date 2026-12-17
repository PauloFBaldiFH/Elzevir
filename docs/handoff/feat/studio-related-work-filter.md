# Filter by linked Work in Studio

## Goal
Filter Works, Instances and Items by one or more direct target Work IDs. Keep each parent once even if several outgoing links match.

## Done
1d386c43 added the templates. The English and pt-BR Chromium flows passed, including downloads and definition transfer. All six expression tests passed. Clippy reported 105 lines in open. Shared the unfiltered inventory template setup and started a new build.
dc3ddcb0 added the typed filter. Implemented all three templates, localized the controls and extended Chromium coverage to check exact IDs and domain changes.
855f5320 specified the filter. Integrated upstream Koha preferences. The new Work target predicate uses a bound existence probe. All 15 membership tests passed, including the new reference cases.
67b50e89 opened draft PR #1103. Specified direct targeting, added reference queries at all three grains and a translation fixture. The new test fails with Filter before implementation.
Reviewed the analytical plan, source key, Work relationship index and existing membership filters. PR #1102 shares only locale files with unrelated import keys.

## Next
3. Validate exports, Chromium and workspace gates, then remove this file.

## Decisions
Use the existing membership catalog, parameter budget and isolated match sets. Work IDs come from the link detail report. No new heading lookup or migration.

## Dead ends
Joining the links directly would multiply matching parent rows. Koha guided reports have no equivalent directed BIBFRAME Work predicate.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::subject_tests, cargo fmt --all --check, cargo deny check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo xtask ci, cargo nextest run --workspace --all-targets --locked --no-fail-fast and the Chromium Studio flow.
