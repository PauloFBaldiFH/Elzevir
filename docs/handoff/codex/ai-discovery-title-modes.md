# IA7f guided title matching

Goal: explicit whole title, title prefix and phrase in the staff preview, matching public search.
Done: 3d3e36ace verified #1261, branched at 6f01768d1. Panel #241 has no overlapping paths.
Specified three explicit modes alongside the existing all-words row.
Next: reproduce with tests, implement and check, close this handoff.
Decisions: reuse advanced title modes and their localized labels. Preserve ordinary quoted values and the public link.
Dead ends: none.
How to check: cargo nextest run --workspace -E 'test(guided_discovery)', Chromium, fuzz guided_discovery and run all CLAUDE.md gates.
