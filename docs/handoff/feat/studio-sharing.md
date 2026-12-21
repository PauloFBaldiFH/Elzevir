# Recipient-specific report sharing
## Goal
Let an owner share the current definition with an individual colleague as a draft and revoke future opens.
## Done
Reviewed Guided reports and tests, ADR 0009, current grants and portable definitions. #1389 reconciled its own script version. #1396 and #1408 change other locale entries.
8940a4ace failed at the missing route. Implemented grants, revocation, incoming drafts, permissions and audit. All four server tests passed including live SQL revocation.
228b644b8 passed Portuguese and English Chromium scenarios. Grouped audit kinds and moved the library parent into mod.rs to match the workspace lints.
a35b93897 passed Clippy. Registered the recipient draft operation, regenerated staff screens and passed check-entries.
## Next
Prove denial, revocation and revision expiry in HTTP tests, implement and verify in both languages.
## Decisions
No public link, results, execution or inherited rights. Require owner export. Copies are independent.
## Dead ends
None.
## How to check
Run cargo test --locked -p elzevir --test patrons report_favorites and the Studio browser test.
