# Bibliographic model (v0)

> **Attention (2026-11-14):** the complete BIBFRAME directive ([ADR 0003](../../adr/0003-complete-bibframe.md), [spec](complete-bibframe.md)) supersedes items 8 (item types), 12 (`extra`), and 16 (`material_type`) in stages 3 and 4 of that spec.
>
> Status: v0, task 1.5. Based on decisions 4 and 5 of [doc 04](../../architecture/04-decisions.md) (relational model inspired by BIBFRAME 2.0, with the original MARC preserved), [ADR 0001](../../adr/0001-bibliographic-model.md), [ADR 0002](../../adr/0002-hub-relationships-and-category.md), and the [architecture vision](../../ARCHITECTURE_VISION.md). This version defines entities and tables. Task 1.6 defines what each MARC field populates.

## 1. Behavior

1. A **Work** (`works`) is the intellectual content: preferred title (uniform title), languages, contributions (authors and collaborators), subjects, classification, summary, and target audience (`521`, task 2.1).
2. An **Instance** (`instances`) is a published edition of a Work: title as published, edition, place, publisher, date, physical description, series, identifiers (ISBN, ISSN, LCCN, EAN), and notes (`instance_notes`: general, contents, and local, task 2.1). Each Instance belongs to exactly one Work.
3. In v1, each imported record creates **one Work and one Instance**. The schema already accepts multiple Instances per Work, but nothing merges them automatically.
4. An **Item** (`items`) is the physical copy of an Instance: barcode, home and current branches, item type, call number, location, collection, status, and prices. It is what circulation lends.
5. An **Agent** (`agents`) is a person, corporate body, event, or family, identified by type and heading. The same heading of the same type always identifies the same Agent when no authority link (`$0`, `$1`, Koha's `$9`) says otherwise, whether it was typed or imported: one node with an edge to each Work, as in a BIBFRAME graph. Headings imported with links are told apart by their links and their origin, so two Koha authorities with the same heading stay two Agents. Migration 103 joins the Agents earlier imports had created once per occurrence of an unlinked heading.
6. A **Subject** (`subjects`) is identified by type, heading, source thesaurus and subdivisions, with the same rule for links and the same migration as Agents.
7. **Source record** (`source_records`): MARC as received, byte for byte, one per Instance. Export of an unedited record returns these bytes.
8. **Numeric identities**: vocabulary is always stored as numbers, never repeated as text.
   - Branches (`branches`) and item types (`item_types`) have their own tables because circulation depends on them.
   - Other codes go in `terms`, separated by vocabulary: language, contributor role (relator), location, collection, classification scheme, and thesaurus.
   - Fixed types (agent type, subject type, identifier type, note type, source-record format) are domain `enum`s with one stable number each.
9. Order matters and is stored (`position`). Languages, contributions, subjects, identifiers, and notes are returned in the order they entered.
10. Item status (`not_for_loan`, `damaged`, `lost`, `withdrawn`, `restricted`) is numeric, with 0 = normal. Other values are defined by the library, like Koha authorized values.
11. Money is an integer in cents. Dates are ISO 8601 text.
12. Rarely used properties go in the entity's `extra` (JSON) column instead of having a column each.
13. `works`, `instances`, `items`, `branches`, `item_types`, and `hubs` have `row_version` (doc 05, §3).
14. A **Hub** (`hubs`) groups Works of the same origin (translations, adaptations, uniform title). It is optional: a Work points to at most one Hub (`works.hub_id`).
15. **Relationships between Works** (`work_relations`): type (stable `enum`: translation of, adaptation of, part of, supplement to, continuation of) and the related Work, in order. Stored in one direction only: the row belongs to the Work that is the translation, adaptation, or part.
16. ~~**Material category**~~ (removed in stage 7c of [complete BIBFRAME](complete-bibframe.md), item 14b. The following is historical) (`material_type`, stable `enum`: book, serial, map, score, sound recording, video, digital, visual material, mixed) on the Work and Instance. An Instance without its own category receives the Work's category. A digital edition of a printed book is `livro` on the Work and `digital` on the Instance. The category selects the icon and the cataloging field profile.
17. **Accession number** (`items.inventory_number`, `952$i` in Koha): optional and may repeat, like Koha's `stocknumber`.
18. Identifiers also include DOI, ISMN, and the OCLC number (`bf:OclcNumber`, MARC `035` with the `(OCoLC)` prefix).

### Commands and reads

19. All writes go through the writer thread as `WriteCommand::Catalog`: create a branch, an item type, or a Hub, add a record (Work + Instance, with category, Hub, and relationships), add an Item, and edit a Work or Instance ([editing](editing.md), task 2.2).
20. Commands reference standard vocabularies by **code** (language `por`, relator `aut`) and library registries (branch, location, collection) by **ID**. Koha codes exist only at the MARC boundary (`koha_codes` table, [complete BIBFRAME](complete-bibframe.md) item 23b).
    - Branch and item type must already exist. An unknown code is rejected.
    - Other vocabularies (language, relator, location, collection, scheme, thesaurus) are created on first use, with the code itself as the label.
21. Existing Agents and Subjects are reused (items 5 and 6) without duplication.
22. Rejections, with no writes: branch or item type code already in use, unknown branch or item type, nonexistent Hub, related Work, or Instance, duplicate barcode, or an edit based on an old version (`Stale`).
23. Reads (`CatalogReader`) return an Instance with its Work, Hub, categories, relationships, contributions, subjects, identifiers, notes, and languages in stored order, and the Items of an Instance in creation order.
24. Adding a record or Item writes the effect `catalog.reindex_instance` (`{"instance": id}`) to `effect_outbox` in the same transaction, so the indexer (task 1.8) rebuilds the document for that Instance after commit. A rejected command leaves no effect.

## 2. Origin in Koha

The model is Elzevir's, but each column must have a source for migration and a destination for export. Tables in `reference/koha/installer/data/mysql/kohastructure.sql`:

| Elzevir | Koha |
|---|---|
| `works` + `instances` | `biblio`, `biblioitems` |
| `source_records` | `biblio_metadata` |
| `items` | `items` (unique `barcode`, `stocknumber` → `inventory_number`, `homebranch`, `holdingbranch`, `itype`, `itemcallnumber`, `notforloan`, `damaged`, `itemlost`, `withdrawn`, `restricted`, `price`, `replacementprice`) |
| `hubs`, `work_relations`, `material_type` | absent in Koha: Hub and relationships come from `130`/`240`/`7XX`, and category from leader and `008`/`007` (task 1.6) |
| `branches` | `branches` |
| `item_types` | `itemtypes` |
| `sublocations`, `collections` per branch, with the code in `koha_codes` (migration 15) | `authorised_values` (`LOC`, `CCODE`) |
| `terms` (classification scheme) | `class_sources` |

Koha has no Agent or Subject bibliographic table. It stores `biblio.author` as text, and the rest only in MARC.

## 3. Parity

`livre`: this is an internal model. Parity is required for **MARC export** (tasks 1.6 and 1.11), which this model supports by preserving the source record.

Tests: `crates/elzevir-store/src/schema.rs` (`catalog_tests`, schema) and `crates/elzevir-store/tests/catalog.rs` (commands and reads).

## 4. Edge cases

1. Deleting a Work with Instances, an Instance with Items, or a branch or item type in use: rejected by the database.
2. Deleting an Instance with no Items also deletes its identifiers, notes, and source record.
3. Two Items with the same barcode are rejected. Multiple Items with no barcode are accepted.
4. The same code in different vocabularies (for example `REF` as a location and as a collection) denotes two terms.
5. Subjects with the same heading and type, one with a thesaurus and the other without, are two Subjects. Two without a thesaurus are the same.
6. `extra` with invalid JSON is rejected.
7. Unknown fixed-type number read from the database (a database from a newer version) is an error, never a default value.
8. A Work related to itself is rejected by the database. Deleting a Work mentioned in a relationship by others, or a Hub with Works, is rejected. Deleting a Work also deletes its relationships.
9. Records written before migration 4 have no category. Reads return `None` for them. Commands always write the category.

## 5. Deviations

None (unrestricted parity).

## 6. Out of scope

- Variant titles and structured series in MARC21 mapping.
- Editing and deleting Works, Instances, and Items through commands: when cataloging in the interface exists.
- Authorities (authority record per Agent and Subject), merging Works, and serializing BIBFRAME to RDF: later phases.
- Loans, holds, and patrons: Phase 3.
