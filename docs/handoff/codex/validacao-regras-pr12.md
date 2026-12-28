# Validate circulation rules (audit plan, step 12)

- Goal: reject unusable staff entries and report oversized amounts at cutover. Use days when the loan unit is blank.
- Done: reproduced the problems with fictional data and reviewed the specs on c169a5768d. Added regression cases for the staff page, switch, writer and rental fee. Confirmed the missing daily fee in the unit test.
- Next: confirm the other failures, implement and check. Leave the branch for Paulo's approval before opening a ready PR. No draft.
- Decisions: keep old rules readable, apply the unit default prospectively, leave duration limits for step 21. No schema changes.
- Dead ends: no live Koha available. Local tests establish Elzevir behavior only.
- How to check: run cargo test -p elzevir-domain -p elzevir-app --lib and cargo test -p elzevir --test circulation_rules.
