# W3-15, part 4a: what Koha required, as suggested rules

**Goal:** the required fields of the Koha frameworks come back as rules the library may turn on, and none turns on alone. Specification: `docs/specs/catalog/quality-rules.md`, section 6 (items 30 to 33). Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part. No migration.

**Next:** open after W3-15 part 3 is on main; merge main, run the checks, delete this file. Then part 4b, default values.

**Decisions**

- The table of MARC21 fields is in the Koha boundary (`koha_left_behind/required.rs`), and a store test imports a record with each field and asks the database whether the rule is met, so the table cannot promise what the import does not do.
- A Koha in UNIMARC suggests nothing: the switch reads MARC21.
- Fields no rule answers for are named on the page, only while there is something to suggest.

**How to check:** `cargo nextest run -p elzevir-app required::`, `cargo nextest run -p elzevir-store --test quality_rules`, `cargo nextest run -p elzevir --test quality_rules_page`.
