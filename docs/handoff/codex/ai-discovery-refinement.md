# IA7g · Refining remembered words

Goal: offer an editable distinguishing word from each verified title when public results are ambiguous.
Done: dcc9c5926 verified #1262 passed Main. Branched at dffdb319f. Panel #1265 and #241 do not overlap.
Specified title-only suggestions, limits and explicit resubmission.
Next: reproduce with tests, implement, run workspace and browser checks, close handoff.
Decisions: keep all original clues. No automatic search, model, query storage or new access. Respect existing budgets.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(discovery_clues)', e2e/ai-guidance.mjs and CLAUDE.md gates.
