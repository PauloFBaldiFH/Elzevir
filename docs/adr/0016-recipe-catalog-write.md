# ADR 0016: First catalog write from an import recipe

- **Status:** proposed for roadmap step 4l, waiting for Paulo's approval.
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md)
  gets a "Writing a recipe" section once this decision is accepted.
- **Basis:** [ADR 0015](0015-executable-import-recipe.md), the roadmap in
  [audit part D](../evidence/import-v4/audit/part-d-roadmap.md), step 4l,
  and finding B-06 in [part B](../evidence/import-v4/audit/part-b-findings.md).

## Context

Step 4k ends with a reviewed, canonical recipe that lives in a private
source-set batch and can be rehearsed against every row (ADR 0015). Nothing
inferred has reached a writer yet. Step 4l is the first write, and its exit
conditions are: CLI and Staff write the same records for the same recipe; a
second import of the same source creates no duplicates; a changed source
shows its differences in the preview; records are found by title and
identifier; each confirmation is one transaction that rolls back on
failure; and no column the staff did not map is written.

Three write paths exist today and none fits as is:

1. **Table batches** (sheet form). Rows become records through
   `sheet::DescriptionMapping`, are previewed with a stamp and confirmed as
   `CatalogCommand::ImportRecord` with the ISBN, ISSN or Koha biblionumber
   rule. A row has no identity of its own: a source without identifiers
   is created again on every import.
2. **Joint catalog pages** (source sets, phase 3). Pages of up to 1,024
   records, a cursor in `import_catalog_cursors`, a two-call approval stamp
   and source identities in `import_identities`. It reads MARC records only
   and compares the stored original record on re-import.
3. **Registrations** (patrons and authorities). Same stamp pattern, other
   classes.

## Decision

1. **What can be written.** Only a recipe whose status is complete (no
   `pending` column) and whose rehearsal of the same `recipe_sha256` on the
   same batch revision is offerable. The write reads the subject member
   from the source-set batch itself; the batch is not converted into a
   table batch, so the member digest the recipe names is the one read.

2. **Same projection as the sheet form.** Each subject row becomes one Work
   and one Instance through `sheet::DescriptionMapping`, the code the sheet
   form already uses. A recipe and a sheet profile with the same decisions
   build the same record. Version 1 writes only the native targets of
   ADR 0015 (title and other Work and Instance properties, ISBN, ISSN,
   DOI). `preserve` columns and other members are not written.

3. **Each row has a source identity.** A write needs a primary key on the
   subject member, and the rehearsal must show no blank and no duplicate
   key. The row identity is stored in `import_identities` with the batch
   origin (typed by staff when the source set was staged), the system
   `tabular.key`, and an external id that is the canonical JSON array of
   the key columns' headers and values. No migration is needed. A sheet
   with no key column keeps using the sheet form, which matches by
   identifiers as today.

4. **Re-import without duplicates.** For each row the preview reports one of:
   - *new*: no identity and no identifier match; it will be created;
   - *already imported*: the identity exists and the mapped values equal
     the stored record; nothing is written;
   - *differs*: the identity exists but a mapped value differs from the
     stored record (a changed source or a later edit in Elzevir); the row
     number and the property names are listed, and nothing is overwritten
     in version 1;
   - *matched*: no identity, but an identifier matches a stored record
     under the existing matching rules (ISBN or ISSN, chosen by staff as in
     the sheet form). The default keeps the stored record and binds the row
     identity to it, so the next import reports it as already imported;
     staff can choose "create anyway", as today;
   - *refused*: the row cannot be written (for example, an ambiguous
     match); its number and reason are listed.

5. **Confirmation through the writer.** The preview returns a stamp that
   binds the actor, batch, revision, `recipe_sha256`, member digest, page
   and the catalog evidence observed for each row. Confirming repeats the
   call with that stamp, as registrations and catalog pages do. Rows are
   written in pages of at most 1,024, each page one writer transaction
   with `AddRecord`, the identities and the cursor; the writer checks the
   observed evidence again and refuses the page if the catalog changed.
   A failed page leaves nothing behind, and the next confirmation resumes
   at the cursor. A different recipe after a committed page is refused, as
   a changed mapping is today.

6. **Permission and audit.** Writing needs the source permission that
   staging needs and the cataloguing permission that table batches need.
   The actor is recorded in `audit_log` (step 0).

7. **CLI and Staff.** `elzevir import recipe <batch> --write` prints the
   preview and its stamp; `--approve <stamp>` confirms one page. Staff gets a
   "Write to catalog" step on the recipe page with the same counts, the
   first records as they will be written, and a confirmation button.

8. **Unmapped data is said to be lost (B-06 interim fix).** Until step 4m,
   the preview and the confirmation say how many `preserve` columns and
   other members are not kept in the catalog, and that they disappear with
   the batch.

9. **Search.** New records go through the existing reindex effect; a test
   finds them by title and by identifier.

## Consequences

- The first inferred write reuses the sheet projection, the stamp pattern,
  the cursor and the identity table; the new code is the recipe binding,
  the `tabular.key` identity and the row comparison.
- Re-importing a corrected export never overwrites catalog records in
  version 1. Updating changed records is a separate decision.
- Spreadsheets without a key column cannot use the recipe write yet.

## Alternatives considered

- **Allow sources without a key.** Matching would rely on ISBN and ISSN
  only, and rows without identifiers would be created again on every
  import, which fails the step 4l exit.
- **Convert the member into a table batch.** It reuses the table preview
  but loses the member digest binding and the source identity.
- **Overwrite rows that differ.** A later edit in Elzevir would be lost
  silently; it needs its own review step and stays out of version 1.
- **Store a digest of each source row.** It would tell a changed source from
  a later edit in Elzevir, but it needs a migration and belongs with the
  import lineage of step 4m.
