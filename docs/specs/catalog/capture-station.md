# Capture station: drafts from sources in a new family (v0)

> Status: v0, task 4.2. Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §6.3 and §17.1, [draft sources](draft-sources.md), [creation](record-creation.md), [barcode scanning](barcode-scan.md), and [matching](record-matching.md). Task criterion: **an approved draft becomes a new family only after "Create," with the MARC received as its source record and the origin `sru:<servidor>` on the Instance; an ISBN already in the catalog leads to the existing grid**.

A cataloger working on a book the library does not have opens "+ New family," searches for the book across the configured sources from within the form, chooses a draft, and checks the prefilled fields before creating the family.

## 1. Behavior

### Station

1. With at least one server of bibliographic records in the library's list, in use or listed ([copy cataloging](copy-cataloging.md), items 4a to 4f), the new-family form has a **"Search sources"** button. With none, the button is hidden and the routes in this spec respond with 404.
2. The button replaces the body of the form with the **capture station**. The Work and Instance blocks disappear and return when the station is closed ("← Back" or `Esc`). Everything entered in the form is preserved.
3. The station has ISBN, ISSN, title, author, and "any field" fields, and the rest of Koha's form under **More search fields** ([copy cataloging](copy-cataloging.md), item 16c). It comes prefilled with the ISBN and title already entered in the form. `Enter` in a field or the **"Search"** button runs the query.
4. The station lists the servers the operator asks, in the order of the library's list. One search asks them all ([copy cataloging](copy-cataloging.md), items 13 to 15b), and each response appears when it arrives. A slow source does not hold up the others (§17.1). While waiting, the source displays "searching."
5. The response for a source shows:
   - **matches**: the total, one row per draft (title; author, edition, and publication; ISBNs) with a **"✓ Approve"** button, the number of unreadable records, the number of records the server did not send, and **"Next page"** if more pages are available (up to page 50);
   - **no matches** when the total is zero;
   - **no response**, with the step that failed and the time it had ([copy cataloging](copy-cataloging.md), item 14), or **refused**, with the server message.
6. A new family opened by scanning an ISBN missing from the database ([barcode scanning](barcode-scan.md), item 4.3) opens with the station already visible and the ISBN search already performed (§6.3, item 2). The query field that takes the focus has its text selected, so another reading replaces it; `↓` goes to the first draft and, with `↑`, walks the drafts of every source in the order shown.

### Routes

7. `GET /equipe/acervo/fontes/{id}?isbn=&title=&author=&any=&page=`, with the other fields of item 3 by their names in the [query](draft-sources.md), queries only the server with that number in the list, among the ones the operator asks, and returns the HTML fragment for the response. An empty or overly long query returns 422 with the message ([draft sources](draft-sources.md), item 6). An unknown source returns 404.
8. `GET /equipe/acervo/nova?rascunho={chave}` returns the new-family form prefilled from the draft (item 11).
9. `POST /equipe/acervo/nova` accepts `"draft": "{chave}"` in the body, linking the new family to the draft (item 13).
10. All three routes require a session and the `cataloguing` permission, as with record creation ([creation](record-creation.md), item 7).

### Approval

11. "✓ Approve" **writes nothing**. It opens the new-family form prefilled from the draft. The MARC data goes through the same mapping as in import (`marc_to_bibframe`), except for:
    - the local `9XX` fields (items `952`, type `942`, the other library's record number `999`), which describe the holdings of the library that lent the record rather than the book;
    - the items.
12. The form shows the origin of the draft ("Draft from <server>"). If an ISBN from the draft is already in the database (matching key, [matching](record-matching.md), item 3), the form warns the user and leads to the existing Instance's grid (§6.3, item 5), along the same path as scanning (`/equipe/acervo?q=<ISBN>`). The user can still create a new family.
13. **Create** saves the family like any other new family ([creation](record-creation.md)), with the fields as shown in the form, and adds the source record: the MARC received in ISO 2709 (UTF-8), with the `9XX` fields removed. The Instance gets the origin `sru:<servidor>` (`NewInstance.origin`, written to `instance_origins`, the same provenance marker used in import). The matching keys are those of the saved family.
14. Search drafts are kept **only in server memory**, by random key, for up to 2 hours and at most 1,000 at a time (oldest first to be evicted). For an unknown or expired key, the form (item 8) responds with 404 and creation (item 9) responds with 422 and "The draft has expired. Search again." The browser never receives or sends MARC data.

### Logging

15. Each query to a source records the source's **position** among the servers the operator asks, the result (`found`, `no_response`, `refused`), and elapsed time in milliseconds in the operational log. The query terms and the server name are omitted from the log, which accepts only numbers (draft sources, item 22).

## 2. Origin in Koha

- Search: `cataloguing/z3950_search.pl` (with `C4::Breeding::Z3950Search`), which opens in a separate window.
- Approve: `cataloguing/addbiblio.pl?breedingid=`, which opens the editor with the record from the reservoir (`import_records`). Nothing is written before "Save."
- Intentional differences: the station sits inside the form, with no separate window. The draft lives only in memory, with no reservoir. The source `9XX` fields are discarded (Koha brings them into the editor, and the `999` field is overwritten on save).

## 3. Parity

`livre` (interface). Tests: `crates/elzevir-app/src/drafts.rs` (approved draft without `9XX` fields or items) and `crates/elzevir-web/tests/staff_catalog.rs` (station, response per source, prefilled form, duplicate ISBN warning, creation with source record and Instance origin, expired key), using a fake source and never the network.

## 4. Outside this version

- Station in already saved Work and Instance blocks (replace or complete the description) and in Authority (task 4.4).
- Suggest linking the Instance to an existing Work (another edition). This needs a Work matching rule.
- Enabling and disabling servers from the screen ("⚙️ Servers").
