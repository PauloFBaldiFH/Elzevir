# Contributors of one edition (cataloging plan, PR 28)

**Goal:** an authority can be linked to one Instance, and every use of an authority counts that link (authorities.md, items 90 to 97).

**Done:** specification, migration 528 (`instance_contributions.sql`), store, web, tests.

**Next:** run the checks, browser script, then ready. Delete this file in the last commit.

**Decisions:** the link belongs to the Instance and never to the main entry; the view `authority_uses` is the one place that says who uses an agent; MARC, the OPAC and the search wait for the next PR of the plan (29), which needs a librarian.

**How to check:** `cargo test -p elzevir-store --features ready-database --test edition_contributors`, `cargo test -p elzevir-web --test staff_catalog`.
