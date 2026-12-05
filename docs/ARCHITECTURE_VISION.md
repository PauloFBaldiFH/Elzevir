# Architecture vision: BIBFRAME 2.0 core, MARC21/Koha boundary, and frontend

> **Notice (2026-11-14):** the complete BIBFRAME directive ([ADR 0003](adr/0003-complete-bibframe.md), [spec](specs/catalog/complete-bibframe.md)) supersedes this document's material category, field profile, and property subset. The core implements the entire ontology.
>
> Status: Paulo approved this direction on 2026-11-12 (21:59 BRT), along with the new project name, **Elzevir**. Part A is his specification with all of its content retained. Part B is the plan for integration with the existing code. Where B differs from A, it states the difference and explains the reason. Paulo approved the full plan, including the choices in B.2, on 2026-11-12 (22:07 BRT).
>
> When to apply it: task 1.5 (part 3) and 1.6 (core and mapping), 1.8 and 1.9 (search and listing), 1.11 (round trip), Phase 2 (Wave 1), and after it (Wave 2). The current task can proceed uninterrupted.

## Part A. Specification (Paulo, 2026-11-12)

### Required order before implementing BIBFRAME 2.0, the MARC21/Koha boundary, or the frontend

1. **Integrated planning:** review the repository's current state and develop a technical plan that connects this specification to the existing pieces while preserving working behavior and avoiding duplicate logic (part B).
2. **Persistent project memory:** store this specification and the plan in the project's memory and link to them in `CLAUDE.md`.
3. **Implementation at the appropriate stage:** apply the plan when we reach the BIBFRAME 2.0 core, MARC21/Koha conversion, and frontend Waves 1 and 2.

### A.1 Golden rule of the data model: pure BIBFRAME 2.0 core, MARC21 only at the boundary

- **A 100% BIBFRAME 2.0 core in SQLite.** Keep MARC tag names out of all main tables (prohibit `marc_245` and `tag_952`). The chain is **Hub** (optional, for translations, adaptations, and uniform titles) → **Work** (work) → **Instance** (edition) → **Item** (physical or digital copy).
- **Normalized entities.** Agents (authors, translators, illustrators, and organizations), subjects, and identifiers (ISBN, ISSN, DOI) have their own tables. Relationship tables link them by semantic role (`written_by`, `translated_by`, `has_edition`, `exemplar_at`, `translation_of`).
- **Material category (`material_type`).** Each Work/Instance records a category (book, map, score, audiovisual, digital, serial). It determines the icon and cataloging **field profile**, with 12 to 20 relevant fields per profile and no forms with 300 fields.
- **MARC21 and Koha stay at the boundary, with lossless import and export.**
  - MARC21 exists only in the parser and serializer (`marc_to_bibframe` and `bibframe_to_marc`).
  - Map Koha conventions explicitly:
    - call number: `082$a` / `090$a` and `952$o` → `call_number`;
    - items (`952`): `$p` → barcode, `$a`/`$b` → branch and location (see B.2 for the correction), `$y` → item type, `$t` → copy number;
    - authorship (`100`/`110`/`700`/`710` with relator `$e`/`$4`), titles (`245`, `240`, `130`), publication (`260`/`264`), language (`008`/`041`), ISBN (`020$a`), and subjects (`650`/`651`).
  - Preserve unmapped MARC fields (`raw_marc_extra`, JSON or MARCXML) for a lossless round trip.

### A.2 API, search, and circulation

- **Responses under 1 ms:** compact JSON for on-demand graph navigation (only the node's immediate neighbors, with the full collection excluded).
- **Circulation-desk listing:** the search engine (Tantivy) returns the title, primary author, **call number**, material category, location, and copies available or on loan in the first row.
- **Circulation at the Item level only:** loans, holds, and patrons are linked exclusively to the Item.
- **Privacy (LGPD):** OPAC graph endpoints never expose patrons or loans. In staff, the Item → Loan → Patron layer is hidden by default and appears only with an authorized filter.

### A.3 Frontend (without heavy frameworks: semantic HTML, modern CSS, View Transitions API, native SVG, modular JS, 60–120 FPS)

**Wave 1: circulation desk, listing, and item grid**

1. Listing with a prominent call number, a category icon, and inline expansion of items.
2. A record view that shows **only populated fields** in read mode.
3. **In-place** editing: the block expands without a modal or page change, interleaving profile fields with the populated fields. A keyboard workflow (Ctrl+N) supports continuous batch cataloging.
4. **Spreadsheet-style item grid** on the Instance: inventory number, barcode, call number, location, and status. View, filter, add, and edit dozens at a time.

**Wave 2: horizontal node canvas ("connecting lines")**

1. Columns from left to right: Authorities/Subjects → Hub → Work → Instance → Item grid, with horizontal scrolling and dragging.
2. SVG connections with Bézier curves and labels in plain Portuguese, corresponding to "written by," "translation of," "edition," and "items."
3. Clicking a node slides the following blocks and moves the connecting lines with them without reloading the page.

### A.4 Validation criteria

1. Present and save the integration plan (this document and `CLAUDE.md`).
2. Audit the SQLite schema and MARC21 parsers against A.1.
3. Run `cargo test` with mandatory round-trip tests for `952` items, `082`/`090` call numbers, and UTF-8 accents.
4. Wave 1 starts only once the BIBFRAME 2.0 core is in place and the Rust tests are 100% green.

## Part B. Repository integration plan

### B.1 What already exists and follows the golden rule

Audit conducted on 2026-11-12 against `main` + PR #21 + part 2 of task 1.5 (local):

| Component | Location | Status against A.1 |
|---|---|---|
| Work, Instance, Item, Agent, Subject, identifiers | `crates/elzevir-store/src/schema.rs` (migration 3), `crates/elzevir-domain/src/catalog.rs` | Already typed tables without MARC tag names. Item has `call_number`, `copy_number`, branches, type, location, collection, status, and prices. |
| Contribution roles | `contributions.role` → `terms` (relator vocabulary) | Already semantic. It stores the relator code (`aut`, `trl`, `ill`). The label meaning "written by" comes from translating the code. |
| MARC only at the boundary | `crates/elzevir-marc` (ISO 2709 reading, ISO 2709/MARCXML writing, MARC-8/ISO 5426) | Already isolated. Only `elzevir-store` and `elzevir-app` can depend on it (`tools/layers.json`). The domain is unaware of MARC. |
| Preserved record | `source_records` (original MARC, byte for byte, per Instance) | More than meets the purpose of `raw_marc_extra` (see B.2). |
| Single writer and pooled reads | `elzevir-store` (writer thread + `ReadPool`) | Basis for fast graph responses. |
| Circulation on the Item | `due_date.rs`, `calendar.rs` (pure domain) | Loan table pending. When added (Phase 3), it references `items.id`. |

The plan **adds** to the existing work, which remains in place.

### B.2 Differences and corrections (for Paulo to confirm)

1. **`raw_marc_extra`.** Elzevir keeps the entire original MARC in `source_records`. Exporting an edited record regenerates mapped fields from the model and copies the others from the original. The set of mapped tags lives in a single place in the code (the mapping from task 1.6). A separate column would duplicate data and require synchronization. Keeping the entire original also lets us export an unedited record with no differences. If Paulo prefers an explicit column, it can be derived at any time.
2. **`952$a`/`$b`.** In Koha, `952$a` is the home branch (`homebranch`), `952$b` is the current branch (`holdingbranch`), and `952$c` is the shelving location (`location`). The mapping follows Koha: `$a` → `home_branch`, `$b` → `holding_branch`, `$c` → `location`.
3. **Inventory number.** In Koha the inventory number usually goes in `952$i` (`stocknumber`, "inventory number"). It is added as the `inventory_number` column in `items`.
4. **Role names.** Relationships use stable English codes in the database (`translation_of`, relator `trl`). The interface displays the labels for "translation of" and "translated by" through Fluent, as required by `CLAUDE.md`.

### B.3 Core changes (task 1.5, part 3: migration 4, before 1.6, completed on 2026-11-12, [ADR 0002](adr/0002-hub-relationships-and-category.md))

1. **`hubs`**: `id`, `title`, `extra`, `row_version`, and optional `works.hub_id` (`REFERENCES hubs`). In v1, imported records never create a Hub on their own. A Hub is created from a uniform title (`130`/`240`) only when 1.6 makes that decision with a test, or manually. Since 2026-12-05 (Paulo), import does it: a uniform title joins or creates its Hub ([MARC21 mapping](specs/catalog/marc21-mapping.md), §1.2).
2. **`work_relations`**: `(work_id, kind, related_work_id, position)` with `kind` as a stable domain `enum` (`TranslationOf`, `AdaptationOf`, `HasPart`...).
3. **`material_type`** as a stable domain `enum` (`Book`, `Map`, `Score`, `Audiovisual`, `Digital`, `Periodical`, ...) in `works` and `instances`. During import, it comes from leader positions 6/7 and `008`/`007` (task 1.6), with Koha item type excluded.
4. **`IdentifierKind::Doi`** (and whatever else 1.6 identifies, such as `ISMN`).
5. **`items.inventory_number`** (inventory number).
6. Part 2 write and read commands gain these fields, with schema tests like those in `catalog_tests`.

Affected spec: `docs/specs/catalog/bibliographic-model.md`. Decision: new ADR 0002 (Hub, Work relationships, and material category).

### B.4 MARC21/Koha boundary (tasks 1.6, 1.10, and 1.11)

- **Location:** mapping module in `elzevir-app` (pure function `marc_to_bibframe(&Record) -> NewRecord + Vec<NewItem>`) and the inverse `bibframe_to_marc`. The name follows the specification. This crate alone reads MARC tags.
- **Explicit mapping table**, tested with `insta` snapshots (already planned in 1.6), covering the list in A.1 and corrections in B.2.
- **Mandatory round-trip tests** (A.4 item 3) in `cargo test`:
  - a record with repeated `952` (multiple items), `082` and `090`, UTF-8 accents (`ç`, `ã`, `é`), and a converted MARC-8 record;
  - import → export without edits: byte-for-byte identical to the original;
  - import → edit a mapped field → export: only that field changes.
  - The `952` fixture comes from a staff export on the oracle (requires the VM to be back) with a fictional patron.

### B.5 API, search, and circulation

- **Graph (JSON):** routes in `elzevir-web` (`/api/v1/nodes/{tipo}/{id}` returns the node and its immediate neighbors), read through a new port in `elzevir-app` (`GraphReader`) implemented in `elzevir-store`. This respects the layers by keeping database access out of the web layer.
  - Performance target: < 1 ms on the server for a node's neighbors, measured with `criterion` under the rule that optimization requires a benchmark.
- **Circulation-desk listing (1.8/1.9):** the Tantivy schema stores the title, primary author, call number, category, and location. SQLite provides the available and on-loan counts in one query per page (already planned in 1.9). The circulation-desk screen is in Phase 2.
- **Circulation (Phase 3):** `loans` and `holds` reference `items.id`. Circulation columns are excluded from `works`/`instances`.
- **LGPD:** the OPAC graph port has no method that reaches patrons or loans (the type prevents it). For staff, circulation is a separate port requiring circulation permission.

### B.6 Frontend

- **Consistent with the current decision** (doc 01 §2.3, doc 04): server-side rendering with Askama + HTMX and small "islands" of vanilla JS. The specification adds View Transitions, native SVG, and modular JS, all without a framework. The stack stays the same.
- **Wave 1 = Phase 2** (catalog and editor). The editor reads field profiles by `material_type` as typed data (one file per profile, 12–20 fields). The item grid is a vanilla JS Web Component that saves through batch `catalog.*` commands.
- **Wave 2:** after Wave 1, built on the graph API (B.5).
- **Prerequisite** (A.4 item 4): starts only when part 3 of 1.5, 1.6, and the round-trip tests are green.

The detailed interaction for Waves 1 and 2 (listing, 80/20 focus, in-place editing, grid, merging, and quarantine) is in [`UI_BIBFRAME_INTERACTION_SPEC.md`](UI_BIBFRAME_INTERACTION_SPEC.md).

### B.7 Rename to Elzevir

Completed on 2026-11-12 after part 2 of task 1.5: crates `atrium-*` → `elzevir-*`, binary `elzevir`, `atrium.toml` → `elzevir.toml`, variables `ATRIUM_*` → `ELZEVIR_*`, text, and documentation. Paulo renamed the GitHub repository to `Elzevir`.

### B.8 Order

1. PR #21 (model, part 1) → part 2 (commands and reads) → **rename to Elzevir**.
2. Task 1.5 part 3 (B.3) with ADR 0002.
3. Task 1.6 with the mapping in B.4, including the round-trip tests.
4. Continue Phase 1 (1.7 through 1.12), applying B.5 in 1.8/1.9.
5. Phase 2 with Wave 1, followed by Wave 2.
