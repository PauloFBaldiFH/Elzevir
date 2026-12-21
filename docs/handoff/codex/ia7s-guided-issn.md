# IA7s

Goal: validate ISSNs in explicit guided serial searches.
Done: reviewed df155a13d after #1435, checked other branches and the public identifier row.
Decision: reuse review_issn and preserve the requested type across alternatives.
Dead ends: none.
Next: specify, reproduce, implement, verify.
Check: cargo nextest run -E 'test(guided_discovery)', CLAUDE.md gates and browser smoke test.
55ed11c3b opened the draft. A valid ISSN failed with no plan. Added browser, index and fuzz cases. Next implement typed alternatives.
03c38f326 added regression coverage. Each alternative now uses the first identifier marker and the existing validator. Next verify CI and browser results.
