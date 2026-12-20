# Find Studio columns

- Goal. Locate available fields and measures while keeping the projection visible.
- Done. Specified local search behavior.
- Next. Exercise keyboard and mixed measures in Chromium, then implement.
- Decisions. Search is transient and uses only the current dictionary.
- Dead ends. None.
- How to check. Run the Report Studio browser journey.
- Red. Chromium in pt-BR found zero matching search boxes. Added English keyboard and projection checks in 7584393b9 and fixed a duplicate test variable.
- Implementation. After 72d4d47eb, added local matching, localized hints, focus recovery, and filtering for the empty measure selector. Browser and workspace suites running.
