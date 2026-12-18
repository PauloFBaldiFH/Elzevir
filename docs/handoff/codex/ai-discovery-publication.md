# IA7d guided publication fields

## Goal
Recognize publisher, place of publication and series in staff guided discovery. Preserve every condition through preview and public search in English and Brazilian Portuguese.

## Done
Checked #1250 at ac81f61b4 (all seven Main jobs passed). Rechecked main at 37af0df6a. No overlapping paths with #1257 or #241.

## Next
Specify the grammar and write failing cases. Extend the private interpreter. Check public Tantivy results, server and browser previews, examples, snapshots, fuzzing and workspace gates.

## Decisions
Use existing RowField variants and the public URL builder. Keep filters separate from remembered words. No provider, new permissions, schema or index changes.

## Dead ends
None yet.

## How to check
Run cargo test --locked -p elzevir-app --lib guided_discovery, cargo nextest run --workspace --all-targets --locked, npm run staff-login in e2e, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo deny check and cargo xtask ci.
