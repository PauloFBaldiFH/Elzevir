# W3-15, part 4b: default values of a new record

**Goal:** the library keeps the values a new record starts with, one set for each content type, saved from the form itself. Specification: `docs/specs/catalog/record-creation.md`, items 37 to 46. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part, with tests and `e2e/record-defaults.mjs`. It ends W3-15.

**Next:** open after W3-15 part 4a is on main; merge main, run the checks, delete this file.

**Decisions**

- The table `record_defaults` is in the migration of part 1 (`quality_rules.sql`): move it to the branch of part 1, with its rewind lines, digest entry and `DROP` lists, before that one opens.
- The set is saved from the form of a new family, not in a second form: the values are seen where they will be.
- What names one record (titles, identifiers, relations, administrative metadata) is never kept.
- A value from the defaults is marked until confirmed, as an inherited one is, so nobody stores unseen what nobody checked.
- Koha's own default values are not brought: they are MARC subfields, many of them local codes.

**How to check:** `cargo nextest run -p elzevir-app record_defaults`, `cargo nextest run -p elzevir-store --test quality_rules`, `cargo nextest run -p elzevir --test quality_rules_page`, `cd e2e && node record-defaults.mjs ../target/debug/elzevir chromium`.
