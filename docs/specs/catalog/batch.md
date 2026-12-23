# Batch actions in the listing

> Status: task 2.17, parts a (selection and export), b (changing items), and c (named lists). Based on [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 2 table, row 2.17), [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §20 items 8 and 11, [listing](listing.md), and [facets](facets.md).

## 1. Behavior

### Selection (part a)

1. Each family row in the listing has a checkbox before the icon. Clicking it selects or deselects the family without opening the row.
2. The selection belongs to the browser tab. It persists across pages, searches, filters, and worklists, and clears when the tab closes (`sessionStorage`). Rows that arrive when the next page loads are already checked if they were selected.
3. When at least one family is selected, a bar below the strip shows the number of selected families, available actions, and "Clear selection." The bar is hidden without a selection.
4. A selection can contain up to 500 families. A checkbox that would exceed the limit stays unchecked, and the bar warns about the limit.

### Export selection (part a)

5. The bar exports the selection in MARC21 (ISO 2709), MARCXML, or UNIMARC ([UNIMARC](unimarc.md), item 16) for any staff member, as with single-record export ([listing](listing.md), items 33 to 36).
6. `GET /equipe/acervo/lote/marc?format=marc21|marcxml|unimarc|unimarcxml&head=h12&head=w7` requires a staff session. `head` identifies a family as in the listing: `h` and the Hub number, or `w` and the Work number. A duplicate family counts once, malformed families are ignored, and families beyond 500 are ignored. No valid family or an unknown format returns 400.
7. All Instances of each family are exported, in selection order and, within each family, in listing order (Work, then Instance). Each record follows the same rule as single-record and command-line export. MARCXML is a collection (`<collection>`), as with Koha batch export.
8. The file is an attachment, `elzevir-lote.mrc` (`application/marc`) or `elzevir-lote.xml` (`application/marcxml+xml`). Records that cannot be written are omitted, and the `X-Elzevir-Not-Exported` header lists the omitted Instances. A family that no longer exists is ignored.

### Change items (part b)

9. For users allowed to catalog, the bar has "Change items." It opens a dialog with five fields: home branch, current branch, circulation policy, location, and collection. Each starts at "No change." Location and collection also have "None," which removes them. Locations and collections appear with their branch names.
10. Apply sends a single command, `catalog.change_items { instances, set }`, with all Instances from the selected families and the chosen changes. The command changes **all items** of those Instances in one transaction. All change or none do.
11. Each resulting item is checked by the same rule as in the grid ([items](items.md), item 5). Branches and the policy must exist, and location and collection must belong to the item's home branch after the change. Changing the home branch while keeping a location from the old branch rejects that item. Rejections are returned **per item** with its barcode (or accession number, or ID), the field, and the reason, all together.
12. Whole batch rejections: no changes chosen, no Instance, an unknown Instance, or more than 5,000 items in the batch.
13. The version of each changed Instance increases and the Instance is queued for reindexing, as in the grid. The command is recorded in `audit_log` with the person who ran it, and each Instance's history shows "Items changed in batch."
14. `POST /equipe/acervo/lote/exemplares` receives `{"heads": [...], "set": {...}}` in JSON with a session, cataloging permission, and CSRF token, as with other edits ([editing](editing.md), item 17). It returns `{"instances": n, "items": m}` or 422 with the rejections. After applying changes, the page reloads and the selection remains.

### Delete records

The selection bar deletes the selected families, after a preview: [record bin](record-bin.md), items 32 to 34.

### Change a property of the records

One property of many Works or Instances changes in a numbered batch: [changing many records at once](record-batches.md).

### Named lists (part c)

15. A named list stores families to revisit later: "2026 donations," "To review." Lists belong to staff. Everyone on staff can see all lists, and catalogers can create, add to, remove from, and delete lists.
16. In the selection bar, catalogers choose an existing list or "New list…" (with a name) and send the selection to it. The page then opens the list. A family already in the list is not duplicated.
17. Names have 1 to 100 characters, with no leading or trailing spaces, and cannot duplicate another list's name case-insensitively. A list holds up to 5,000 families. Exceeding that rejects the whole change.
18. After the worklist buttons ([facets](facets.md), item 13), the listing strip has a saved menu (`Salvos`) whose Lists part has the name and family count of each list in name order; its Searches part holds the saved searches ([advanced search](advanced-search.md), item 55). The open list is marked and supplies the menu label.
19. Each list has its own address, `/equipe/acervo?list=s` followed by the list number, and behaves like other worklists (facets.md, items 14 and 17): no text or filters, 30 families per page, families that no longer exist are removed. The most recently added family comes first.
20. In a saved list, the selection bar has "Remove from this list," and the strip has "Delete list," which asks for a second click. Deleting removes only the list. The families stay in the catalog.
21. A single command, `catalog.change_saved_list`, has four changes: create with families, add, remove, and delete. It is recorded in `audit_log` with the person who ran it. It does not appear in an Instance's history or in "My recent" because it does not change the record.
22. `POST /equipe/acervo/listas` receives JSON `{"action": "create", "name": ..., "heads": [...]}`, `{"action": "add" | "remove", "list": n, "heads": [...]}`, or `{"action": "delete", "list": n}`, with a session, cataloging permission, and CSRF token. It returns `{"list": n, "url": ...}`, 422 with the `name` field and reason if the name is rejected or the list would exceed its limit, or 404 if the list does not exist.

### Identifier review (IA9a)

An explicit selection action checks stored Instance identifiers against the
[ISBN and ISSN field rules](editing.md#isbn-review-ia8a). This local review
is outside Koha parity. It never submits an edit or contacts a provider.

- POST a JSON array of family names to `/equipe/acervo/lote/identificadores`
  (4 KiB maximum). Require the staff session, matching CSRF token and
  cataloguing grant. Check the active directory identity and rights before
  reading and again before returning private, non-cacheable results.
- Reject empty or malformed selections (400). Read each family once in
  selection order. Limit the request to 30 names and the review to 60
  Instances, 1,000 identifier rows and 100 findings. Reject excess (413)
  without a partial report. These limits do not change other batch actions.
- Compare the family, Work, Instance and revision between the listing and
  record reads. Missing or changed records require a new review (409).
  Storage errors yield 503. No result authorizes a later change.
- Count Instances and ISBN/ISSN fields examined. Ignore other identifier
  kinds but count their positions. For each finding identify the family,
  Instance title, ID, revision and one-based row in Instance.identifiedBy.
  Show a conditional comparison, an ISSN placeholder note or a request
  for manual inspection. Never quote unsupported input. Include valid
  identifiers only in the totals. A clean review makes no assignment claim.
- Render text safely. Closing cancels the pending response. A new review
  reads current records and never reuses earlier findings.

### Verified identifier correction (IA9b)

From an IA9a checksum mismatch, a cataloguer can propose one ISBN or ISSN
transcribed from the publication. This staff-only action is independent of
providers and Koha. A checksum cannot establish the correct replacement.

- POST JSON to `/equipe/acervo/lote/identificadores/proposta` with the same
  session, grant and CSRF protection as the review. Limit requests to 1 KiB.
  A preview names the Instance, revision, one-based position and verified
  number. Reread the record. Accept only bounded IA8 comparisons and valid
  replacements of the same kind. Exclude placeholders. Show the exact old
  and normalized new values. A preview never writes.
- Keep one pending proposal per login session for at most ten minutes.
  Approval or rejection supplies only its random token and the decision.
  Consume it atomically before dispatch. Reject stale, expired, replaced,
  cross-session and repeated decisions. Rejection makes no catalog change.
- The writer checks the actor, active grants, expiry, revision, identifier
  kind, position, original value and validation rules in the same savepoint.
  Refuse an existing match key, including another edition. Preserve qualifiers
  and unrelated identifiers. Use the normal Instance edit, revision, history,
  match keys and reindex effect. Audit the operator and exact correction once.
- A lost reply requires a fresh review and inspection of history. Never
  resubmit automatically. A stale command cannot apply at a newer revision.
  This single-row protocol remains available.

### Verified subset (IA9c)

The same proposal endpoint also accepts `action: "batch"` with `rows`
containing one to five preview inputs, one per distinct Instance. Keep the
1 KiB limit. Validate the entire selection before issuing one session token.
Return the count, publication verification instructions, edition titles,
revisions, positions, schemes and exact before/after values from the server.
Reject stale rows and duplicate editions. Unselected findings stay untouched.

Use the same single-use decision and deadline. Commit multiple corrections in
one writer savepoint with the same per-row checks as IA9b. A stale revision,
lost grant or key collision (including within the selection) rolls back
every change, match key, history link and reindex effect. Record one audit
event with the approved transcriptions linked to every affected Instance.
One-row decisions retain the original command and audit format.

## 2. Origin in Koha

Koha batch item modification (`tools/batchMod.pl`, `Koha::Items::batch_update`) takes barcodes or item numbers, shows a form with `952` subfields, and applies them to each item, skipping failures. In Elzevir the change starts from selected families, only changes branch, policy, location, and collection in this part, and is all or nothing.

Koha gathers records in the cart (`opac-basket.pl`, `basket/basket.pl`) and lists (`virtualshelves/shelves.pl`), and exports via `basket/downloadcart.pl` and `virtualshelves/downloadshelf.pl`, with `Koha::Exporter::Record::export` (MARC21, MARCXML, and others). Elzevir selects families without a server-side cart. Koha lists (`Koha::Virtualshelves`) are private or public and store records. Elzevir staff lists belong to staff, store families, and do not appear in the OPAC. Lists of Instances that the library publishes in the OPAC, and each patron's own lists, are a separate model ([lists in the OPAC](../opac/lists.md), task 9.8).

## 3. Parity

`livre` (interface). Evidence:

- `elzevir-app` (unit): read selection from parameters with no duplicates and a limit, Instances of each family in order, MARCXML with multiple records in one collection.
- `crates/elzevir-web/tests/staff_catalog.rs`: checkbox on each row, hidden bar, export requires a session, invalid format and empty selection give 400.
- `elzevir-store` (unit): 500 items change in one transaction, a location from another branch rejects the entire batch and identifies the items, version and reindexing of Instances, `audit_log` with touched Instances.
- `crates/elzevir-web/tests/staff_catalog.rs`: changes require cataloging permission and CSRF, rejections are returned per item.
- `crates/elzevir/tests/batch.rs`: selection export on the test database yields the same bytes as exporting each record in sequence.
- `elzevir-store` (unit): create, add without duplicates, remove, and delete, reject case-insensitive duplicate names and too many families, read the list in order of addition, the command is excluded from "My recent."
- `crates/elzevir-web/tests/staff_catalog.rs`: "Saved lists" menu in the strip, list page, changes require cataloging permission and CSRF, rejected name is returned with the field.
