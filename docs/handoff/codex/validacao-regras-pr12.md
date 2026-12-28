# Validate circulation rules (audit plan, step 12)

- Goal: reject unusable staff entries and report oversized amounts at cutover. Use days when the loan unit is blank.
- Done: 1298806288 captured the regressions and DEV-0055. The old code failed the staff validation, daily fee, import and report tests. 5ab7425f42 added staff checks, normalized money, the day default and the report reasons. f6be6f84f0 corrected the applied list and followed the glossary. The domain suite (880), selected migration and rule cases (248), and focused Cargo run (52, overlapping) passed. Corrected the Clippy punctuation finding in the test.
- Next: finish Nextest and Clippy, integrate the icon changes from main and recheck. Leave the branch for Paulo's approval before opening a ready PR. No draft.
- Decisions: keep old rules readable, apply the unit default prospectively, leave duration limits for step 21. No schema changes.
- Dead ends: no live Koha available. Local tests establish Elzevir behavior only.
- How to check: run cargo test -p elzevir-domain -p elzevir-app --lib and cargo test -p elzevir --test circulation_rules --test koha_switch_page. Also run the rental fee cases in cargo test -p elzevir-store --test checkout rental_fee.
