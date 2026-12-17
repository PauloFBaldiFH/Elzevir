# ADR 0019: Contributions, subjects and places from an import recipe

- **Status:** proposed for roadmap step 4n, increment 2. Paulo approves it
  before any code; a merge alone is not approval.
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md).
  Once this ADR is accepted, a section "Writing links" is added there
  before any code.
- **Basis:** [ADR 0015](0015-executable-import-recipe.md),
  [ADR 0016](0016-recipe-catalog-write.md),
  [ADR 0017](0017-import-preserved-data-and-lineage.md),
  [ADR 0018](0018-recipe-items.md) and the roadmap in
  [audit part D](../evidence/import-v4/audit/part-d-roadmap.md), step 4n:
  "N:N relations and authorities by role (contribution, subject, place)".

## Context

Steps 4k to 4n.1 write one Work and one Instance per row of the subject
member, with its Items, preserved cells and lineage. A recipe has no target
for authors, subjects or places, and neither has the sheet form:
`contribution`, `subject` and `provisionActivity` are typed properties, so
`description_targets()` leaves them out and an author column can only be
`ignore`d. The names a source lists are lost.

Sources give these names in three shapes:

- **On the title row**, one or more values in a column (a spreadsheet's
  "Autor" column, often with a separator such as `;`).
- **In an authority table the title row points to** (N:1), such as a table
  of publishers or places.
- **Through a junction table** (N:N): one row per link between a title and
  an entry of an authority table, sometimes with the contributor's
  function on the link row (SLiMS `biblio_author` and `mst_author`, PMB
  `responsability`). Step 4f already finds these junctions as evidence,
  and `from_junction_plan` turns one into a recipe whose links are left
  `pending`.

What the catalog already has:

- `contributions` (Work, position, agent, relator, main entry) and
  `work_subjects` link a Work to `agents` and `subjects` rows. The store
  resolves a heading to a row in one place for every import
  (`link_contributions_at_from`, `link_subjects_at_from`): first by the
  heading's identifiers (`$0`/`$1` in MARC), then by an agent or subject
  already beside the same Work, then by kind, heading and identity. So the
  same name in two rows of a batch, or in an earlier import, becomes one
  record, as a Koha or Biblivre migration does.
- The place of publication is text on the Instance (`instances.place`),
  and the link-by-role command writes a place heading there too. A place
  as a subject is a `subjects` row of kind Place.
- `NewRecord` already carries `contributions` and `subjects`, and MARC
  export writes them as 1XX, 7XX and 6XX.

## Decision

1. **Recipe version 3.** A recipe may add `mapping.links`: a list of link
   mappings. A recipe without `links` keeps its version, bytes and
   `recipe_sha256`; a recipe with `links` must say `"version": 3`.

2. **One link mapping, one role.** Each link mapping has a `role`:
   - `contribution`, with a fixed agent `kind` (person, organization,
     meeting or family, the `AgentKind` list), or a `kind` column read
     through a value map the recipe spells out (for example `"p"` to
     person). A value the map lacks refuses the link row;
   - `subject`, with a fixed subject `kind` (the `SubjectKind` list) and a
     `thesaurus` code the recipe states (for example `lcsh` or `local`), or
     `uncontrolled: true`. There is no default: until it is chosen the
     mapping is `pending`;
   - `place`, the place of publication of the Instance.

   A `contribution` mapping may say `"primary": true`; the first link it
   gives a title is then the main entry. At most one mapping says so.

3. **Three shapes.** A link mapping names where its headings are:
   - **On the subject member:** `{"member": subject, "heading": column}`.
     Each non-blank value of that column, split by the column's
     `separator` when it has one, is one link, in order.
   - **N:1:** `{"member": a, "heading": column}` where the subject member
     has a foreign key to member `a`'s primary key. The row it points to
     gives one link.
   - **N:N:** `{"member": a, "heading": column, "via": j}` where member
     `j` has one foreign key to the subject's primary key and one to member
     `a`'s primary key. Each row of `j` gives one link, in the order of
     `j`'s rows. A column of `j` may be the relator (point 4).

   Columns of an authority member or a junction member take only
   `ignore`, the heading, the identifier, the kind and the relator in this
   increment; `preserve` is out of scope there.

4. **Relator.** A contribution mapping may fix one relator for every link
   (for example `aut`) or read it from a column of the heading member or of
   the junction. As MARC `$4` and `$e` are read today, a value on the LC
   relator list is the code, and any other value is kept as the relator
   term as written. Source codes from other lists (such as UNIMARC function
   codes) are not translated in this increment.

5. **Identifier.** A link mapping may name an identifier column (an IRI or
   a control number, such as a VIAF or LC name IRI). It is passed to the
   store as a MARC `$0` would be, so the same authority found in two
   sources becomes one record.

6. **Same resolution as every import.** Each link becomes a
   `NewContribution` or a `NewSubject` of the row's `NewRecord`, or a
   place on its `NewInstance` (several places joined with ` ; `, as MARC
   `260`/`264` `$a`). Headings are cleaned as MARC headings are, and the
   store links them through the path above, in the page's writer
   transaction. Nothing new resolves a heading, and no authority row is
   created outside that path.

7. **Re-import.** Links are part of the record the preview compares: a
   title already imported whose contributions, subjects or place read
   differently is `differs`, naming `contribution`, `subject` or `place`,
   and nothing is overwritten. A `matched` title keeps the stored record
   and gets no links, as in step 4l.

8. **Rehearsal.** The rehearsal checks each link mapping: its members and
   keys exist, the heading column is set, the kind map covers every value
   read, and a fixed relator is on the LC list. It counts, per mapping,
   link rows, blank headings and refused link rows; a refused link row
   makes the recipe not offerable, as an invalid item row does.

9. **Pages and memory.** A page stays at most 1,024 titles. A title with
   more than 512 links over all mappings is refused, and a page ends
   before the title that would pass 16,384 links. Links of the N:1 and N:N
   shapes are read through an index beside the batch, built as the item
   index is (one pass, spilling within the 1 GB per analysis of ADR 0014),
   with one more join from the junction to the authority member. The stamp
   covers each link member's digest.

10. **CLI, Staff and search.** The CLI preview adds link counts per
    mapping and the first links of the page. Staff shows a "Links" part on
    the recipe page (each mapping, its role, shape and columns) and the
    write step shows the link counts. Written contributions and subjects
    are found by staff and OPAC search, and MARC export writes them as for
    any record.

## Consequences

- Authors, subjects and places a source lists reach the catalog in the
  same confirmed page as their titles, through the same authority
  resolution as the Koha and Biblivre migrations.
- A source code list (agent kinds) stays in the recipe, at the boundary,
  never in the core.
- A recipe without links keeps its bytes and its digest.

## Out of scope for this increment

Patrons (increment 3); `preserve` columns of authority and junction
members; authority records with their own data (variant names, notes,
dates) beyond the heading and one identifier; translating other relator
lists; series and other Work-to-Work relations; updating a record that
`differs`; and more than one subject member.

## Alternatives considered

- **Authority members as their own import.** Writing authority records
  first and linking titles later needs a second review and a second
  identity system; the store already creates and reuses them while it
  writes a record.
- **A default thesaurus or kind.** Convenient, but a wrong default
  silently mislabels every subject of a catalog; the recipe states it once.
- **A place authority table.** The catalog keeps the place of publication
  as text, and the link command writes it there; a new table would change
  the model for one import path.
- **Match headings across the catalog with fuzzy folding.** It would join
  different people who share a name; the store's identity rules stay the
  only matching, and staff merge duplicates with the authority tools.

## Numbers for Paulo to confirm

- 512 links per title and 16,384 links per page.
