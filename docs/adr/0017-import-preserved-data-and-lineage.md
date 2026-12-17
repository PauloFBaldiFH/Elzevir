# ADR 0017: Preserved import data, import lineage and batch retention

- **Status:** accepted by Paulo on 2026-12-17 for roadmap step 4m (proposed
  the same day in PR #1085).
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md),
  section "Keeping preserved cells and lineage".
- **Basis:** [ADR 0016](0016-recipe-catalog-write.md), the roadmap in
  [audit part D](../evidence/import-v4/audit/part-d-roadmap.md), step 4m,
  and findings B-05 and B-06 in
  [part B](../evidence/import-v4/audit/part-b-findings.md).

## Context

Step 4l writes one Work and one Instance per row of a recipe's subject
member. Columns marked `preserve` and the other members are not written,
and the preview says that they disappear with the batch (ADR 0016, point 8).
Nothing records which import created a record, with which recipe and engine,
or from which source row, apart from the row identity in
`import_identities`. A row that `differs` cannot say whether the source
changed or someone edited the record in Elzevir.

Staged originals also have no retention limit (B-05): a source set lives
until its owner cancels it, and the batch quota is shared by every operator.

The step 4m exit is: a preserved cell survives batch cancellation and
expiry; it is visible to staff on the record and in export; retention per
batch kind is specified. Its entry asks for a check against BIBFRAME
administrative metadata before choosing the model.

## BIBFRAME check

The LC ontology (as generated in `elzevir-data`) has `bf:AdminMetadata`,
"metadata about the metadata, especially provenance information", with
`bf:generationProcess` (range `bf:GenerationProcess`, "the program or
process used to generate the description"), `bf:generationDate` ("date of
conversion of the metadata from another format"), `bf:derivedFrom` ("a
description that was derived from another description"), `bf:creationDate`
and `bf:changeDate`. These cover lineage. The ontology has nothing for the
raw cells of a source row that no property received, so those need a
separate entity (implementation rule 4).

## Decision

1. **Import activity.** A new table `import_activities` records one import
   of one member: batch kind, origin, member SHA-256, recipe SHA-256, the
   engine (reader, detector definition and recipe versions), the staff
   member who confirmed it, and the start and end. The first confirmed page
   creates it; the last page ends it. It outlives the batch.

2. **Source row per record.** A new table `import_source_rows` keeps, for
   each row a page writes or binds: the activity, the Instance, the row
   identity (`tabular.key` external id), the SHA-256 of the row as read
   (all cells, in column order), and the preserved cells as a JSON array
   of `[header, value]` pairs, blanks left out. Columns of other members
   stay out until step 4n reads them. A cell is limited by the existing
   input limits, so the table cannot grow beyond what the batch held.

3. **Lineage on the record as BIBFRAME.** Each Instance an import creates
   gets one `bf:AdminMetadata` with `bf:generationProcess` naming the
   Elzevir import engine and its version, `bf:generationDate`, and
   `bf:derivedFrom` pointing to the source row (origin, system and external
   id). A matched record that the row binds keeps its own description and
   gets no new AdminMetadata; the source row still links to it.

4. **Changed source or local edit.** On re-import, a row that `differs`
   compares its row SHA-256 with the stored one: equal means the record was
   edited in Elzevir, different means the source changed. The preview says
   which. Nothing is overwritten (ADR 0016 still holds).

5. **Staff display.** The staff record view shows an "Import origin"
   panel: activity, date, staff member, source row identity and the
   preserved cells. It needs the cataloguing permission. The OPAC never
   shows it, and the public protocols (OPAC, OAI-PMH, SRU, Z39.50) never
   send it.

6. **Export.** Staff MARC export writes each preserved cell as a field 887
   (non-MARC information) with `$a` holding `header: value` and `$2`
   `elzevir-import`, at the MARC boundary only. Staff RDF export writes the
   AdminMetadata of point 3. A MARC import of an 887 with that `$2` reads it
   back as preserved cells, so the round trip holds.

7. **Lifetime.** Activities, source rows and preserved cells live as long
   as the record: deleting an Instance deletes its source rows; an activity
   with no source rows left is deleted with the last one. Cancelling or
   expiring a batch never touches them.

8. **Batch retention per kind (B-05).** In `elzevir.toml`, `[import]`:
   - a catalog or table batch is cleaned on confirmation, as today, or
     after `batch_retention_days` (default 30) without activity;
   - a source set is cleaned after `source_set_retention_days`
     (default 30) without activity; a source set whose recipe is being
     written is not expired between pages while its cursor is open;
   - the scheduler runs the cleanup daily, and staff with source inventory
     permission can list every operator's batches with their age and
     cancel one. The quota becomes per operator.
   Before expiry the batch page shows its date of removal.

9. **Personal data.** Preserved cells come only from catalog batches, whose
   SQL dumps are already limited to the closed list of catalog tables
   (B-04). Elzevir has no detector for personal data in catalog columns
   yet, so this step adds one under the ADR 0013 contract: a `preserve`
   column whose cells mostly read as e-mail addresses, phone numbers or
   valid CPFs makes the recipe not offerable, with the column named. The
   write review also lists each preserved header, so staff see what is
   kept before confirming. Patron columns wait for step 4n's permission
   boundary.

10. **Migration.** One migration adds `import_activities` and
    `import_source_rows`, with indexes on Instance and row identity, and
    their rewind file. Existing records get no lineage; they were imported
    before it existed.

## Consequences

- A `preserve` column means what it says, and the interim wording of
  ADR 0016 point 8 can be removed.
- Every recipe-written record can be traced to its import, engine and
  source row, and a re-import can tell a changed source from a local edit.
- Staged originals stop living forever, and one operator can no longer
  fill the quota for everyone.
- The database grows by the preserved cells of each import; a source with
  many preserved columns costs that much space for as long as its records
  exist.

## Alternatives considered

- **Preserved cells as BIBFRAME notes (`bf:note`).** They would show in the
  OPAC and in every export as if they were description, and a header is
  not a note type.
- **Keep the original file instead of the cells.** It keeps everything,
  including columns nobody chose to keep and possible personal data, and
  ties catalog data to a file outside the database and backups.
- **Lineage only in `audit_log`.** The audit log says who did what, but it
  is not linked to the record, not exported and not meant to be read per
  record.
- **No expiry, only a manual cleanup command.** It leaves B-05 open for any
  library that forgets to run it.
