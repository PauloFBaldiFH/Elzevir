# IA7e guided name filters

Goal: let staff review explicit public name fields in English and pt-BR.
Done: 79bfa2985 verified #1258 and Main, branched at e28d0dd13. Panel PRs #1259 and #241 have no overlap.
Specified typed name filters and eight-row boundary.
Next: demonstrate failing tests, implement and verify, close this handoff.
Decisions: reuse Person (including Family), Organization and Meeting from advanced search. Reject a ninth row in full. Keep the OPAC and remembered words unchanged.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(guided_discovery)', the Chromium guidance check and all CLAUDE.md gates.
