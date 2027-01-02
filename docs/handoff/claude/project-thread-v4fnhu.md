# Publisher and place linked to an edition (cataloging plan, PR 30)

**Goal:** the publisher, the printer, the distributor and the places of publication of an Instance are links to authorities beside the text of the book, which never changes (authorities.md, items 98 to 104).

**Done:** specification, migration 535 (`instance_places.sql`), store, web, MARC21 and BIBFRAME export, the recorded scenario O11, DEV-0114, tests.

**Next:** wait for #2319, which this branch builds on; merge `main`; delete this file; ready.

**Decisions:** one view, `subject_uses`, says where a place is used; `264` keeps the text and the links leave in `710` and `751`; the import and the OPAC wait for plan item 29, which needs a librarian.

**How to check:** `cargo test -p elzevir-store --features ready-database --test edition_places`, `cargo test -p elzevir-web --test staff_catalog`.
