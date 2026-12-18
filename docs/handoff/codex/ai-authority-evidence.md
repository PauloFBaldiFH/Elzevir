# IA11a authority source review

## Goal
Give cataloguers evidence to check before accepting a source heading.

## Done
Checked #1151 merged at f91fe0bd and reviewed concurrent work. Only #1156,
#1159 and #1160 touch the same resources, in unrelated Fluent sections.

## Next
Implement the page comparison
and its presentation, then run the gates and remove this handoff.

## Decisions
Compare the current source page only. Preserve approval and role validation.
No extra calls, provider, persistence or automatic links.

## Dead ends
None.

## How to check
Run cargo test --locked -p elzevir-web --test staff_catalog authority
and cargo test --locked -p elzevir-app --lib authority_sources.

## Red check after 3f73bf92
cargo test --locked -p elzevir-web --test staff_catalog authority_review
failed as expected on the missing date review. Chromium with local SRU
also confirmed the two different numbers looked the same. No overlap
on elzevir.css or the new HTTP test file.

## Implementation after 1f545c00
Typed comparisons and localized display are in place. All five app source
tests passed. A second red check with Chromium and a delayed local SRU
response returned 200 after logout. Next check live grants and session
before returning results, then finish validation on current main.

## Session check after bc3fc13d
Merged Report Studio #1156. Recheck both grants and session around
lookup, with a delayed source test. The approval output is no-store.
Next run cargo nextest for staff_catalog and authority_sources, Chromium
against a local SRU server in both languages, and workspace checks.

## Integration after 6c3c2d7d
Both HTTP regression tests passed. Merged #1159 (unrelated order-line
messages). Clippy requested explicit Arc cloning in the logout test.
Recheck with the current workspace and verify the browser scenarios.
