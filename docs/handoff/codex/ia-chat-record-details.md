# IA5e · public edition details

- Goal. Answer a follow-up about exactly the selected public edition, with bounded, verifiable fields and a clear choice when ambiguous.
- Done. #1493 merged at c4decf93a. Reviewed main at 39bfd8b8c and open PRs. Only independent controllers (#1501, #1503, #1512) and unrelated Fluent keys overlap. No chat dependency. The current POST and OPAC tests consume chat::reply. Preserve its signature and the candidate projection for remembered words.
- Next. Red browser scenario, app projection with tests, authenticated response and localized dialog, documentation and checks.
- Decisions. Keep IA5d limits and permission checks. Reuse the verified public read, with no direct ID lookup or provider. This is an Elzevir feature outside Koha parity.
- Dead ends. Comparing a singleton selection against the entire fresh list loses a second choice. Verify the selected pair in the current shortlist instead.
- How to check. Run cargo nextest run --locked -p elzevir-web --test opac -E 'test(catalog_chat)', the staff-login browser scenario, cargo fmt --all --check, cargo xtask ci, cargo deny check and workspace Clippy. Check same-title records in both locales, hidden editions, stale links, markup and clear.
- Progress. Specification 437a0327e and draft #1514. Confirmed HTTP 422 before the change on a second same-title edition. Added the typed projection and tests for reordering, hidden records, current metadata, clipping, missing values and read counts. Focused nextest is building. Next wire the existing chat handler and dialog.
- Progress. App and test commit dc253c66d, integrated #1495 at 1744593c7. Wired localized details into the authorized endpoint, added the keyboard action, literal rendering and browser checks. Updated the operator guide and roadmap. Next verify the current branch, including the same-title browser scenario and CI, and remove this file.
