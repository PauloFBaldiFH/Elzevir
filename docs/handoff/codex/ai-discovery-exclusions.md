# IA7h · Explicit exclusions in guided discovery

Goal: let staff exclude one or more distinct fields after a required row, with the same preview and public results as a manual search.
Done: checked #1269 merged at 536de263d with seven Main checks passing. Started on c02a84398 after panel #1270. No path overlap with #241.
050c74786 established the handoff. Specified explicit markers, public row order and refusal cases.
4070fc823 added the grammar. The new positive test failed on the existing interpreter. Malformed exclusions were rejected. Added manual Tantivy parity, browser and fuzz checks.
90d237744 reproduced the refusal. Implemented scoped exclusions and localized preview. Updated operator guidance.
50,000 fuzz runs passed. Regenerated both staff import snapshots and checked that only the shared help hint changed.
Next: verify interpreter, preview, OPAC, Tantivy and workspace gates.
Decisions: reuse the public Not operator and localized label. Keep the positive first row, input limits and unique fields.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(guided_discovery)', e2e/ai-guidance.mjs, guided_discovery fuzz target.
