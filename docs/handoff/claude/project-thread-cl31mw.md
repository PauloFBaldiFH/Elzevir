# W3-15, part 2: where the marks show

**Goal:** the mark on the block, which leads to the first field that misses a value, and the filter "To fill in" of the staff search, decided by the database. Specification: `docs/specs/catalog/quality-rules.md`, items 16 to 22. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part, with its tests and the browser script `e2e/quality-marks.mjs`.

**Next:** open after W3-15 part 1 is on main; merge main, run the checks, delete this file.

**Decisions**

- `SearchQuery::within` takes the Instances the database names; their facet counts are never cached, since the set changes without a commit of the index.
- A rule not in force narrows nothing, as an unknown filter does; the chip then does not show.
- The form fragment carries the new mark of its block, so saving needs no other request.

**Dead ends:** the chips of the strip are drawn again by `elzevir-advanced.js` from the hidden fields of the panel; a new filter must be named there too.

**How to check:** `cargo nextest run -p elzevir --test quality_rules_page`, `cd e2e && node quality-marks.mjs ../target/debug/elzevir chromium`.
