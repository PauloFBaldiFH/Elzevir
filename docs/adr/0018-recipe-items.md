# ADR 0018: Items from an import recipe

- **Status:** accepted by Paulo on 2026-12-17 for roadmap step 4n, increment
  1 (proposed the same day in PR #1108).
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md),
  section "Writing items". The specification places the Item targets of the
  subject member in `mapping.columns`, so `mapping.items` always names
  another member and no column has two decisions.
- **Basis:** [ADR 0015](0015-executable-import-recipe.md),
  [ADR 0016](0016-recipe-catalog-write.md),
  [ADR 0017](0017-import-preserved-data-and-lineage.md) and the roadmap in
  [audit part D](../evidence/import-v4/audit/part-d-roadmap.md), step 4n:
  "Items and 1:N relations from the 4c to 4f evidence".

## Context

Steps 4k to 4m write one Work and one Instance for each row of one member,
keep the `preserve` cells with the record and record each import's
lineage. Item targets are refused (ADR 0015), so a source that lists its
copies, either in the same sheet or in a second table that points to the
titles, loses them. Most library exports have copies: the `items` table
in Koha, or one row per copy in a spreadsheet.

What exists already:

- The recipe declares each member's `primary_key` and `foreign_keys`, and
  the rehearsal checks every foreign key against every row (step 4k).
- The sheet form writes Items from the ten `Item.catalog.*` columns
  (barcode, inventory number, home and holding branch, circulation policy,
  call number, shelving location, collection, copy number, price). Branches,
  policies, locations and collections are named by the readable name of a
  record staff created; an unknown or ambiguous name refuses the row, and
  an Item without a barcode is refused unless staff accept Items without
  one.
- `item_origins (origin, system, external_id, item_id)` stores source
  identities of Items; the Koha and Biblivre migrations use it.

## Decision

1. **Recipe version 2.** A recipe may add `mapping.items`:
   `{"member": m, "columns": [...]}`, one decision per column of member `m`
   in position order. A recipe without `items` stays version 1 and keeps
   its bytes and `recipe_sha256`; a recipe with `items` must say
   `"version": 2`. Version 1 still refuses Item targets.

2. **Which member holds the copies.** Either the subject member itself
   (one Item for each row that has any item value) or another member whose
   `foreign_keys` include one whose columns point to the subject's
   `primary_key` (any number of Items for each subject row). Exactly one
   item member per recipe in this increment. The item member needs its own
   `primary_key` unless it is the subject member, whose key is reused.

3. **Decisions on item columns.** The ten `Item.catalog.*` targets, each at
   most once, plus `preserve`, `ignore` and `pending`. The foreign key
   columns may be `ignore`. Item Work and Instance targets stay on the
   subject member. A `pending` item column makes the recipe incomplete, as
   on the subject member.

4. **Same item rules as the sheet form.** Each item row goes through the
   code the sheet form uses for the same ten columns: names resolve against
   the records staff created, nothing is created, a taken barcode is
   refused, and an empty barcode is refused unless staff accept Items
   without one, a choice the stamp covers. A
   refused item cell refuses its item row, and a page with a refused row
   cannot be confirmed, as in step 4l. Registries keep no institutional
   codes: the recipe names what the library typed, never a code list.

5. **Item identity.** The item row's identity is the batch origin, the
   system `tabular.key` and the canonical JSON array of `[header, value]`
   pairs of the item member's key, stored in `item_origins`. No migration.

6. **Re-import.** Each item row gets an outcome, beside its title's:
   - `new`: no identity; it will be created on the row's Instance (a new
     one, or the one the title row kept or matched);
   - `imported`: the identity is known and every mapped field has the same
     value on the stored Item; nothing is written;
   - `differs`: the identity is known but a mapped field differs; the row
     number and field names are listed and nothing is written;
   - `matched`: no identity, and the barcode belongs to an Item of the
     row's Instance; the identity is bound to it, nothing else is written;
   - `refused`: with its number and reason, for example a barcode that
     belongs to an Item of another Instance, or a title row that is
     itself refused.

   An Item never moves to another Instance, and nothing is deleted when a
   copy is missing from a later export.

7. **Pages.** A page is still at most 1,024 title rows, with all their
   copies, in one writer transaction, and at most 8,192 Items. A page ends
   before the title row that would pass 8,192; a single title row with more
   than 8,192 copies is refused. The stamp also covers the item member
   digest and each item row's observed evidence; the writer refuses the page
   when any of it changed.

8. **Reading copies by title.** The first write preview groups the item
   member by its foreign key in one pass, spilling to disk within the 1 GB
   per analysis of step 4j (ADR 0014), and keeps that index beside the
   batch until the batch ends. Later pages read their copies from it
   instead of reading the whole member again. An item row whose foreign key
   points to no title row is already a rehearsal key violation.

9. **Preserved item cells and lineage.** `preserve` cells of an item row are
   kept in `import_source_rows` under the row's Instance, with the system
   `tabular.item-key` and the item identity as external id, so the
   "Import origin" panel, MARC 887 and RDF export, retention and the
   personal-data rule (ADR 0017) cover them without a new table. The
   personal-data refusal applies to preserved item columns the same way.

10. **Proposal.** The recipe proposal suggests an item member when a member
    has a candidate foreign key to the subject's primary key and at least
    one header the thesaurus maps to an `Item.catalog.*` target. As on the
    subject member, every decision starts `pending`; the suggestion only
    picks the member.

11. **CLI, Staff and search.** The CLI prints item counts and the first
    Items in the same JSON preview; Staff shows an "Items" part on the
    recipe page with the member choice and its column decisions, and the
    write step shows item outcomes. Created Items are found by barcode in
    staff search and appear on the record and in the OPAC like any Item.

## Consequences

- Copies arrive in the same confirmed page as their titles, with the same
  review and the same refusal rules as the sheet form.
- Re-importing a corrected export never moves, overwrites or deletes an
  Item in this increment.
- A recipe without items keeps its bytes and its digest.

## Out of scope for this increment

N:N relations and authorities by role (increment 2), patrons (increment
3), holdings statements, item status (lost, damaged, withdrawn), loans and
their history, notes on Items, more than one item member, and updating an
Item that `differs`.

## Alternatives considered

- **Several item members.** Some sources split copies across tables (for
  example one per branch). Each would need its own refusal and paging
  rules; one member covers the samples we have.
- **A separate table for preserved item cells.** Cleaner keys, but it needs
  a migration and a second path in the origin panel, export and retention.
  The parent Instance already owns the Item, so its lineage is the
  natural home.
- **Match copies by barcode across the whole catalog.** It would move or
  rebind Items of other records silently; a barcode on another Instance
  stays a refusal for staff to resolve.
- **Read the item member again for each page.** Simpler, but 1,000 pages of
  a member with a million copies would read it 1,000 times.
- **Create missing branches, locations or collections.** Convenient, but it
  turns source abbreviations into catalog records without review, which
  the architectural boundary forbids.
