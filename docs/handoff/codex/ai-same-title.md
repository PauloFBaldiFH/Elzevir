# IA7i · Refining public Works with the same title

Goal: help staff distinguish same-title matches using one literal word from the first credited name already shown. Keep the public search, permissions and manual confirmation.
Done: #1273 merged with all Main checks passing. Started on f6b52f4fb. Checked #1278, #1279 and #241 for overlap. Defer new refusal messages while #1279 edits the shared Fluent packs.
4f876c755 established the handoff. Specified same-title evidence, exclusions, display limits and explicit retry.
24226c407 specified the fallback. Chromium returned no suggestions for two fictional Works titled Vento de inverno. Added application, HTTP and browser coverage. #1281 works on upstream visibility and has no path overlap. Keep using reread visible candidates.
0842c85ed added the regression cases. Implemented the bounded fallback using only existing displayed evidence. Documented the operator action and the limits of a clue.
d1eb3d210 added the implementation and documentation. The test fixture must pass a byte slice to the generic BufRead import API. Corrected the test harness.
Next: verify local and hosted checks, then remove this file before review.
Decisions: keep the existing wire shape and grammar. The help endpoint is the only production caller of Candidate::refinement.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(discovery_clues)', Chromium and the workspace gates.
