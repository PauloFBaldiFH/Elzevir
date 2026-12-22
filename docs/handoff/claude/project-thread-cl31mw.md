# W3-15, part 3: what waits for the cataloger

**Goal:** two lines under "Pending" in the Catalog hub (incomplete records; titles received that wait for cataloging) and the page of the titles received. Specification: `docs/specs/catalog/quality-rules.md`, items 23 to 29. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part, with its tests and the second half of `e2e/quality-marks.mjs`.

**Next:** open after W3-15 part 2 is on main; merge main, run the checks, delete this file.

**Decisions**

- The table `instances_to_catalog` is in the migration of part 1 (`quality_rules.sql`): move it to the branch of part 1, with its rewind lines, digest entry and `DROP` lists, before that one opens.
- Receiving writes the effect `acquisitions.first_copy_received` and the catalog reacts to it in the same transaction (doc 05, section 6, rule 4).
- A title leaves by itself by a condition of the reading, not by a delete: nothing has to notice that the record became complete.
- `origin` already takes `desk`, which W3-18 writes.

**How to check:** `cargo nextest run -p elzevir-store --test order_receipts`, `cargo nextest run -p elzevir --test quality_rules_page`, `cd e2e && node quality-marks.mjs ../target/debug/elzevir chromium`.
