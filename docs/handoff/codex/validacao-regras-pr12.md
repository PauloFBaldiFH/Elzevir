# Validate circulation rules (audit plan, step 12)

- Goal: reject unusable staff entries and report oversized amounts at cutover. Use days when the loan unit is blank.
- Done: 1298806288 captured the regressions and DEV-0055. The old code failed the staff validation, daily fee, import and report tests. Added staff checks, normalized money, the day default and the report reasons.
- Next: run the updated tests, check the branch and review the diff. Leave the branch for Paulo's approval before opening a ready PR. No draft.
- Decisions: keep old rules readable, apply the unit default prospectively, leave duration limits for step 21. No schema changes.
- Dead ends: no live Koha available. Local tests establish Elzevir behavior only.
- How to check: run cargo test -p elzevir-domain -p elzevir-app --lib and cargo test -p elzevir --test circulation_rules.
