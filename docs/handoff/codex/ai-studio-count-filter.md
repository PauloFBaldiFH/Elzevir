# IA6c guided circulation count filter

Goal: let authorized staff add one explicit numeric condition to a branch
comparison and review it in the existing editor before running it.

Done: checked #1008 on main (7ab836cc, Main passed), #1009 (import)
and #241 (panel). No overlapping paths. Reviewed the Studio preview
and request consumers including the guided_report fuzz target.

Next: specify the grammar and add failing tests, implement the filter and
runtime parameter, verify the editable preview and run all gates, update the
PR and remove this handoff before review.

Decisions: stay on the released version 101 source. Only filter a selected
count. Use the native integer parameter, keep it out of saved blocks, refuse
unsupported clauses in full. No provider, new permission or storage.

Dead ends: none.

Check: cargo nextest run --workspace --all-targets --locked --no-fail-fast,
cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings,
cargo xtask ci, cargo deny check, guided_report fuzzing and Chromium in both locales.
