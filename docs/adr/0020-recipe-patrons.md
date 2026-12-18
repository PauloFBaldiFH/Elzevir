# ADR 0020: Patrons from an import recipe

- **Status:** accepted by Paulo on 2026-12-18 for roadmap step 4n,
  increment 3 (proposed the same day in PR #1166).
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md)
  gets a section "Writing patrons";
  [patron import by source](../specs/circulation/patron-import.md) stays the
  contract of the writer this ADR reuses.
- **Basis:** [ADR 0015](0015-executable-import-recipe.md) to
  [ADR 0019](0019-recipe-links-by-role.md) and the roadmap in
  [audit part D](../evidence/import-v4/audit/part-d-roadmap.md), step 4n:
  "Patrons behind the permission boundary, reusing the class flows of
  increment 2 and the B-04 fix".

## Context

A recipe (steps 4k to 4n.2) describes a staged source set and writes Works,
Instances, Items and links. It refuses a set captured for patrons or
authorities (`batch.class.is_some()`), and it has no patron target, so the
patron table of a source can only be left out.

Elzevir already creates patrons in bulk on three paths, all through the same
native insert (`patrons::add`, which checks branch, category, card number,
former cards and CPF):

- **Registration by source** (universal import step 2,
  [patron-import.md](../specs/circulation/patron-import.md)): a version 1
  plan maps each column of one table to a patron field, with one branch,
  one category and one enrolment date for every row. The writer
  (`patron_import.rs`) checks the operator's `patrons` and
  `staff_interface` permissions in the transaction, keeps provenance in
  `patron_origins` (origin, agency and external id, removed on
  anonymization), logs only totals and the actor, and refuses the whole
  set when any row conflicts or changed since an earlier import. It takes
  at most 4,096 rows in one transaction.
- **Koha spreadsheet** (task 8.4) and **Koha migration** (Phase 5), which
  read Koha codes and are out of this track.

The plan format has no inference: the operator writes the column list by
hand. A recipe already describes members, keys and headers, proposes
targets from the header thesaurus and the detectors, and writes in reviewed
pages.

## Decision

1. **Recipe version 4.** A recipe may add `mapping.patrons`. A recipe with
   it must say `"version": 4`; a version 4 recipe without it is refused, and
   recipes of versions 1 to 3 keep their bytes and `recipe_sha256`.

2. **Two kinds of set.**
   - On a set captured for patrons (`--class patrons`, or
     `/equipe/importar/leitores`), a recipe has `mapping.patrons` and
     nothing else: no `subject`, `columns`, `items` or `links`. The
     operator needs the `patrons` permission and a staff account, as the
     registration writer requires today.
   - On a mixed set, a recipe may add `mapping.patrons` to a catalog
     mapping. The operator needs mixed access (catalog, patrons and
     circulation, B-03), and the patron member is never read by the catalog
     write. A set captured for authorities stays refused.

3. **One patron member.** `mapping.patrons` is
   `{"member": m, "agency": text, "branch": …, "category": …, "enrolled": date, "columns": [...]}`.
   Member `m` has a `primary_key`, which gives the patron's external id. A
   one-column key is the cell as read, leading zeros kept, so a patron that
   a registration plan imported with the same origin and agency is
   recognized; a composite key is its header and value pairs, as the
   catalog's row identity is written. It is not the
   subject, the item member or a member a link mapping reads. `columns` has
   one decision per column of `m`, in position order: a patron target,
   `ignore` or `pending`. Targets are those of the registration plan, each
   at most once: `cardnumber` and `surname` (required), `first_name`,
   `cpf`, `email`, `phone`, `address`, `date_of_birth`, `expires` and
   `staff_note`. There is no `preserve` for a patron member.

4. **Branch and category.** Each is a native id the operator picks for
   every row, or a column read through a value map the recipe spells out
   (for example `"A"` to category 2), as ADR 0019 does for agent kinds. A
   value the map lacks, or a map to an id that does not exist, refuses the
   row. Source codes stay in the recipe, at the boundary.

5. **Rehearsal without values.** The rehearsal checks the patron member
   (key, required targets, CPF check digits, e-mail, dates, card number and
   CPF repeated inside the set, the value maps, and a category that makes
   an additional field required, which no target fills) and counts rows,
   valid rows and refused rows by reason, with the first refused row's
   number. It never returns a cell. A refused patron row makes the recipe
   not offerable. The personal-data rule of ADR 0017 does not apply to a
   patron member, which is personal data by design and is never preserved.

6. **Proposals.** On a set captured for patrons, a new draft proposes
   patron targets from the header thesaurus (a new thesaurus version adds
   patron headers such as "Nome", "CPF", "E-mail", "Matrícula") and from
   the CPF and e-mail detectors. Everything else stays `pending`.

7. **Writing.** Patrons are written in pages of at most 1,024 rows, each
   page reviewed and confirmed with its own stamp, through the existing
   registration writer and its checks in the same transaction. On a mixed
   set the patron pages are a separate step after the catalog pages, never
   in the same confirmation.

8. **Re-import and conflicts.** A row already imported from the same
   origin, agency and external id with the same projection is `matched`
   and not written again. A row that reads differently is `differs`: it is
   counted and nothing is overwritten. A row whose card number or CPF
   belongs to another patron (or to a former card), or that fails a check
   of the writer, is refused with its row number and reason, and is not
   written; the other rows of the page are. Registration plans of version 1
   keep their all-or-nothing behavior.

9. **Privacy.** Previews, reviews, the CLI and logs show counts, row
   numbers and reasons, never names, card numbers, CPF or contact data.
   `audit_log` keeps only totals and the actor. Provenance stays in
   `patron_origins`, so anonymization removes it; no row goes into
   `import_source_rows`, which stays tied to Instances. No migration is
   needed. Tests and fixtures use fictional patrons only.

10. **CLI, Staff and search.** The CLI `import recipe` and the recipe write
    commands accept a patron recipe and show the patron counts. Staff shows
    a "Patrons" part on the recipe page and a patron write step, only to an
    operator with the `patrons` permission. Written patrons are found by
    the staff patron search like any other patron.

## Consequences

- A library's patron table can be mapped with the same inference, review
  and paging as its catalog, without writing a plan by hand.
- One writer and one provenance table keep every patron import under the
  same checks, permissions and anonymization.
- A cataloguer without the `patrons` permission never sees patron data or
  counts, on either kind of set.

## Out of scope for this increment

Passwords and password hashes, staff accounts, guarantors, additional
patron fields, reading history, loans, fines and restrictions, more than one
patron member, `preserve` on a patron member, updating a patron that
`differs`, patron members read through links or foreign keys from other
members, and Koha codes (the Koha spreadsheet and migration cover those).

## Alternatives considered

- **Keep the registration plan as the only way.** It works, but the
  operator writes every column by hand and the set is limited to 4,096
  rows in one transaction.
- **Refuse the whole page on one conflict, as plans do.** One card number
  already in use would block a thousand valid patrons, and the operator
  cannot fix it in the recipe. The catalog write still blocks a page with a
  refused title, because there a refusal (an ambiguous match, too many
  copies) is fixed in the source or the recipe.
- **Update a patron that `differs`.** A source can be older than the
  library's own edits; overwriting a patron's contact data needs its own
  review, as the catalog's "differs" does.
- **A lineage table for patrons beside `import_source_rows`.** It would
  keep a second copy of personal provenance that anonymization must also
  clear; `patron_origins` already holds what re-import needs.
