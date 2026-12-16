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

66534dbb opened #1010. Added the specification and parser and installed
server tests. The focused parser test fails on the first supported clause
before implementation. Next implement the five comparisons, verify the
threshold is separate from definition JSON, update the fuzz invariant,
editor, localized guidance and preview evidence.

3fe8c31c recorded the failing test. Implemented bounded bilingual filter
parsing with the Studio dictionary, edited the sole preview constructor
and request consumer, extended fuzz invariants and added localized help.
The initial compile needed BlockSource::Assigned around the branch source.
Focused tests and fuzzing are running. Next verify browser behavior and
workspace checks, then remove this handoff and request review.

ae6793fd passed 40,000 guided_report fuzz runs, dependency checks,
formatting, Python tests and both browser locales. First focused run
exposed a regression on empty previews. Keep the old assertion and label
only the filter when there are no rows. Tightened the new assertions and
renamed a test binding flagged by Clippy. Full revalidation in progress.
Next confirm the updated browser flow, gates, main and competing branches.
