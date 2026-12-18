# IA7c guided publication year filters

## Goal
Translate explicit one-sided publication year requests in English and Brazilian Portuguese into the same public filters as manual advanced search.

## Done
6886d3d61 implemented the filters. 0ab9793c8 integrated #1249. The fuzz target passed 50,000 generated inputs with coverage. English check passed after marking grammar literals as code.
6652b8a1a closed the initial handoff. Reopened after the Linux gate found that two import snapshots embed the changed header example. Both focused integration tests passed.
943db003d added the specification, failing cases and fuzz target. All four application tests now pass.
4caf596c3 opened draft #1250. Verified #1247 (b2b6262dc) passed all Main checks. Checked main at aa036d506. No overlap with #1249 or #241. The interpreter feeds the existing contextual help preview and the public search integration test.

## Next
Revalidate all gates on the updated snapshots. Both changed only the same English example in the staff header.

## Decisions
Keep the existing Discovery and YearRange contracts, catalog limits, staff-only preview and OPAC URL builder. Refuse ambiguous or unrepresentable requests. No provider calls or new permissions.

## Dead ends
A local build spanning the #1249 merge saw mismatched Footprint versions. Both definitions in the merged tree include notice_texts. Rebuild on a stable checkout. The original interpreter refused since 1998 and the installed server returned 422 for antes de 2000 in Chromium.

## How to check
Run cargo test -p elzevir-app --locked guided_discovery, cargo test -p elzevir-search --locked guided_discovery and cargo test -p elzevir --locked --test ai_capture guided_discovery. Check npm run staff-login in e2e, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
