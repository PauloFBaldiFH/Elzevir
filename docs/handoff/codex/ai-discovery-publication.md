# IA7d guided publication fields

## Goal
Recognize publisher, place of publication and series in staff guided discovery. Preserve every condition through preview and public search in English and Brazilian Portuguese.

## Done
4fa6d40b0 specified the grammar and regression cases. Nine guided tests, import snapshot comparison, Chromium (English and pt-BR) and 75,000 fuzz executions passed on 37af0df6a.
3670d4f1c opened draft #1258. Checked #1250 at ac81f61b4 (all seven Main jobs passed). Rechecked main at 37af0df6a. No overlapping paths with #1257 or #241.

## Next
Integrate #1257 and check the workspace and CI.

## Decisions
Use existing RowField variants and the public URL builder. Keep filters separate from remembered words. No provider, new permissions, schema or index changes.

## Dead ends
Two application cases failed and Chromium received 422 on the original interpreter for the combined request.

## How to check
Run cargo test --locked -p elzevir-app --lib guided_discovery, cargo nextest run --workspace --all-targets --locked, npm run staff-login in e2e, cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo deny check and cargo xtask ci.
