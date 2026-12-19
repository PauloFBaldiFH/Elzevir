# IA7g · Refining remembered words

Goal: offer an editable distinguishing word from each verified title when public results are ambiguous.
Done: #1262 passed Main. Branched at dffdb319f. Panel #1265 and #241 do not overlap.
Next: specify, reproduce with tests, implement, run workspace and browser checks, close handoff.
Decisions: keep all original clues. No automatic search, model, query storage or new access. Respect existing budgets.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(discovery_clues)', e2e/ai-guidance.mjs and CLAUDE.md gates.
