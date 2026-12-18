# IA7c guided publication year filters

## Goal
Translate explicit one-sided publication year requests in English and Brazilian Portuguese into the same public filters as manual advanced search.

## Done
Verified #1247 (b2b6262dc) passed all Main checks. Checked main at aa036d506. No overlap with #1249 or #241. The interpreter feeds the existing contextual help preview and the public search integration test.

## Next
Specify inclusive and strict bounds, reproduce a refusal, implement in the interpreter, and check the preview and Tantivy results.

## Decisions
Keep the existing Discovery and YearRange contracts, catalog limits, staff-only preview and OPAC URL builder. Refuse ambiguous or unrepresentable requests. No provider calls or new permissions.

## Dead ends
None yet.

## How to check
Run cargo test -p elzevir-app --locked guided_discovery, cargo test -p elzevir-search --locked guided_discovery and cargo test -p elzevir --locked --test ai_capture guided_discovery. Check npm run staff-login in e2e, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo nextest run --workspace --all-targets --locked, cargo deny check and cargo xtask ci.
