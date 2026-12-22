# W3-18, part 1: a minimal record at the desk

**Goal:** the desk writes the short, hidden record of a book nobody has cataloged, and the cataloger finds it on a list. Specification: `docs/specs/circulation/desk-record.md`. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part: permission `fast_cataloging`, commands, the desk's page, the cataloger's list with its line in the Catalog hub, History, and tests.

**Next:** open after W3-15 part 4b is on main; merge main, run the checks, delete this file. Then part 2, the flow in the patron's card (`staff_patron.html`; look for open pull requests on it first).

**Decisions**

- No migration: the list is `instances_to_catalog` of W3-15 part 3, with origin `desk`.
- No account gets the permission on update (staff-profiles.md, item 43h): the work did not exist.
- A record leaves the list by a person's decision, never by being complete: it would stay hidden with nobody told.
- Every finding is shown while one is not confirmed; `Enter` never confirms, and a barcode in use is never confirmed.

**How to check:** `cargo nextest run -p elzevir-app desk_record`, `cargo nextest run -p elzevir-store --test desk_records --test permissions`, `cargo nextest run -p elzevir --test desk_record_page --test page_index`.
