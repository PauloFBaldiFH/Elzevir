# IA7g · Refining remembered words

Goal: offer an editable distinguishing word from each verified title when public results are ambiguous.
Done: dcc9c5926 verified #1262 passed Main. Branched at dffdb319f. Panel #1265 and #241 do not overlap.
46f80cd83 specified title-only suggestions, limits and explicit resubmission.
038046e09 added tests. HTTP returned no refinement for the two real fictional catalog hits. Chromium found no buttons in the intercepted response. Added Rust and browser coverage.
Implemented optional title words and editable controls.
Next: run workspace and browser checks, close handoff.
Decisions: keep all original clues. No automatic search, model, query storage or new access. Respect existing budgets.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(discovery_clues)', e2e/ai-guidance.mjs and CLAUDE.md gates.
