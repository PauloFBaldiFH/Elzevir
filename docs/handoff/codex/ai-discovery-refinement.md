# IA7g · Refining remembered words

Goal: offer an editable distinguishing word from each verified title when public results are ambiguous.
Done: dcc9c5926 verified #1262 passed Main. Branched at dffdb319f. Panel #1265 and #241 do not overlap.
46f80cd83 specified title-only suggestions, limits and explicit resubmission.
038046e09 added tests. HTTP returned no refinement for the two real fictional catalog hits. Chromium found no buttons in the intercepted response. Added Rust and browser coverage.
1c61630ab implemented optional title words and editable controls.
Focused tests and the browser passed in both languages. Separated test fixture setup after Clippy reported 110 lines. Integrated #1267, a review document.
e7da7dbc4 split fixture setup. Switched its sample slice to a checked range per Clippy.
21 guided tests, both Chromium runs, Clippy and workspace gates passed after the fix.
Next: close handoff and verify final CI.
Decisions: keep all original clues. No automatic search, model, query storage or new access. Respect existing budgets.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(discovery_clues)', e2e/ai-guidance.mjs and CLAUDE.md gates.
