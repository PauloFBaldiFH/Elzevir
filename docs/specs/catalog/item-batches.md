# Item batches (v0)

> Status: v0, task 9.6 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, approved by Paulo on 2026-12-05; Paulo started it on 2026-12-07). Base: [batch actions](batch.md) (part b of task 2.17, which changes the Items of selected families), [items](items.md) (the grid and its "+N rows"), [lost, damaged and withdrawn Items](../circulation/lost-items.md) (the status rules), [holds](../circulation/holds.md), [complete BIBFRAME](complete-bibframe.md) (Item statements). Criterion: **the same barcode file changes and refuses the same Items as Koha's batch modification on the oracle, and a deletion refused in Koha is refused here with the same reason**.

Task 2.17b changes the branch, policy, location and collection of every Item of the families selected in the listing. Libraries also work from a list of barcodes: an inventory spreadsheet, a pile of books scanned at the desk, the Items of a donation. This task lets them change those Items, with more fields than 2.17b, delete them, and add several copies of an Item at once.

- **9.6a**: a list of barcodes, the change of its Items and a report per barcode (items 1 to 21), in three parts: a1 the list, the report and the catalog fields (items 1 to 14); a2 the statuses, by the circulation rules (items 15 to 18); a3 the Item notes (items 19 to 21).
- **9.6b**: deleting the Items of a list (items 22 to 33), in two parts: b1 the Items, with Koha's refusals and a record of what was deleted (items 22 to 30); b2 the Instances left without Items (items 31 to 33).
- **9.6c**: several copies at once, with incremented barcodes (items 34 to 38).
- **9.6d**: Koha's other automatic barcode formats (`annual`, `hbyymmincr`, `EAN13`), chosen on a staff screen, and the automatic barcode for Items saved without one, in [automatic barcodes](automatic-barcodes.md) (planned on 2026-12-12).
- Each part ends with its proof on the oracle (item 39) and its screen in the real binary, on desktop and phone, in light and dark.

## 1. Behavior

### The list (part a1)

1. **Where.** The staff tool "Item batches" is at `/equipe/acervo/exemplares/lote`, with the cataloguing permission (403 without it). It has two tabs, "Change" and "Delete" (part b). The selection bar of the listing ([batch](batch.md), item 9) keeps "Change items" for selected families. A new "Open as a batch" entry sends the barcodes of the selection's Items to this tool, so both ways meet in one screen. It is a link (`?head=…`, the same heads as the export), because reading the list changes nothing (item 6): the screen opens with the box filled and the report read. The barcodes come in listing order; when an Item of the selection has no barcode, or one with a space, that the box cannot carry, the box holds the Item numbers of all of them instead (item 3), so no Item is left out. A selection without Items is refused as an empty list.
2. **Barcodes in.** The staff paste barcodes into a text box, or upload a text file (UTF-8, at most 1 MiB). The barcodes are split on spaces, tabs and line breaks (Koha's `BarcodeSeparators` default `\s\r\n`, fixed here). Each barcode is trimmed and nothing else, as Koha's `barcodedecode` does with `itemBarcodeInputFilter` empty, its default. A barcode met twice is kept once, at its first place. Empty pieces are ignored.
3. **Item numbers in.** A file may hold Item numbers instead, one per line (Koha's `itemid_file`), picked by a choice beside the upload. Item numbers are Elzevir's own, and the screen shows them only to staff.
4. **Limit.** One list holds at most 1,000 distinct barcodes or numbers (Koha's `MaxItemsToProcessForBatchMod` default, fixed here). A longer list is refused whole, with the count, before anything is read.
5. **Matching.** Barcodes are matched without regard to case, as Koha does (`lc` on both sides). The Items are kept in the order of the list.
6. **Report before the change.** The screen lists each line of the list:
   - found: the barcode, title, call number, home branch, status and whether it is on loan;
   - not found: the barcode as typed, under "Not found";
   - repeated: the count of repeated lines, shown once.

   Nothing has changed yet. The list stays in the form, so a correction re-reads it.
7. **The change form.** Under the report, each field starts at "No change":
   - home branch, current branch, circulation policy, location and collection (as in [batch](batch.md), item 9);
   - call number, copy number, accession number;
   - price, replacement price (`12,50`, `12.50` or `12`, as in [items](items.md), item 10);
   - acquisition date;
   - the statuses (part a2) and the notes (part a3).

   A text field offers "No change", a value, or "Clear", which empties it (Koha: `disable_input`). The barcode is not in the form, as in Koha (`kohafields_to_ignore`): one barcode cannot go to several Items.
8. **The command.** "Apply" sends one command, `catalog.change_item_list { items, set }`, with the Item numbers read in the report and the chosen changes. Koha runs each Item in its own transaction and skips the Items that fail (`Koha::Items::batch_update`). Elzevir checks each Item by the rule of the grid ([items](items.md), item 5, and [batch](batch.md), item 11) and writes, in one transaction, every Item that passes.
9. **The result.** The result lists each Item:
   - changed, with the fields that changed;
   - unchanged, when the new values were the ones it had (Koha does not count it as modified);
   - refused, with the field and the reason (for example, a location from another branch).

   The counts lead the page: "38 changed, 2 unchanged, 1 refused, 3 not found".
10. **Gone meanwhile.** An Item deleted between the report and "Apply" is listed as not found. The command takes Item numbers, not barcodes, so a barcode given to another Item meanwhile changes nothing.
11. **Versions and index.** Each Instance with a changed Item has its version increased once and is queued for reindexing, as in [batch](batch.md), item 13. Its history shows "Items changed in batch (list)".
12. **Audit.** The command goes to `audit_log` with who ran it, the Items and the changes.
13. **Keyboard and size.** A barcode scanner types into the box like a keyboard, and `Enter` adds a line, so a pile of books is scanned straight into the list. The report and the result are tables that scroll inside the page, with the counts and the buttons always in view.
14. **API.** `POST /equipe/acervo/exemplares/lote/leitura` (the report) and `POST /equipe/acervo/exemplares/lote/alteracao` (the change) take the form with the session's CSRF token. Without scripts, the page works by plain forms: the report is drawn by the server, and so is the result.

### Statuses (part a2)

15. The form offers the five statuses of an Item (not for loan, damaged, lost, withdrawn and restricted), each with "No change", 0 or the named numbers ([lost items](../circulation/lost-items.md), item 2). Restricted has no names in Elzevir yet, so it offers 0 and 1 with its generic name. The command takes numbers from 0 to 99, as the desk does.
16. Statuses change by the rules of [lost items](../circulation/lost-items.md), items 4 to 8, run once per Item, as the desk does. Koha's batch modification calls `LostItem` with `batchmod`, which is in `MarkLostItemsAsReturned` by default:
    - marking lost an Item on loan charges the patron and ends the loan;
    - an open transfer is cancelled;
    - a lost Item set back to 0 is found ([lost items](../circulation/lost-items.md), items 9 to 15), with the desk's branch taken as no desk (the Item's branch);
    - `batch_update` calls `LostItem` only when an Item goes from 0 to lost, after writing the other fields, so a change from one lost number to another changes the number alone (no transfer is cancelled, unlike the desk), and the charge uses the replacement price and branch the same batch sets;
    - each status keeps the moment it went from 0 to a number and loses it at 0, as at the desk; a status written with the number it had is not written at all, so the Instance's availability is not touched.

    The command carries the moment of the change, given by the server, as the desk's does. The result lists, per Item, what the rules did: the charges, the loan ended, the transfer cancelled, the refunds of a found Item.
17. A status change needs the circulation permission as well, as the desk does. Without it, the status fields are not offered, and a hand-made request that carries one is refused whole (403).
18. Koha's batch form also has "Mark items returned" and "Exclude from local holds priority". Elzevir does not have Koha's local holds priority (`LocalHoldsPriority`, off by default), so that box is left out. "Mark items returned" ends the loans of the listed Items at the Item's branch without a checkin, so no fine is calculated and no hold is filled (Koha: `MarkIssueReturned`, not `AddReturn`). It needs the circulation permission and is listed in the result as "returned". In detail:
    - it may be the whole change, with no field set; an Item with no loan is then unchanged;
    - it runs after the fields and the status rules of the same change, as in `batch_update`, so the loan is returned at the holding branch the change sets, and an Item the same change marks lost has no loan left to return;
    - the overdue fine is neither calculated nor closed: it stays as the last daily run left it, and the daily run no longer grows it, because there is no loan (Koha leaves the fine `UNRETURNED` the same way);
    - no check-in notice is sent, no transfer is started and the hold queue is not run;
    - the returned loan keeps its patron only when the patron keeps a reading history, as every returned loan does;
    - an Item whose loan was returned counts as changed, so its Instance's version moves and it is reindexed once (item 11).

### Item notes (part a3)

19. An Item has a **public note** (Koha `itemnotes`, `952$z`), shown in the OPAC, and a **staff note** (Koha `itemnotes_nonpublic`, `952$x`), shown only to staff. Both are `bf:note` statements of the Item: a `bf:Note` whose label is the text. The staff note has the `bf:noteType` "internal", the label of `mnotetype/internal` (the official list has no "staff" type), so it is left out of the OPAC, the OAI and the public API. The public note has no note type. The OPAC record page shows the public note on a line of its own in the Item's pill ([search and record](../opac/search-and-record.md), item 19), and the API gives it as the Item's `note` ([API](../opac/api.md), item 7). The OAI leaves every `952` out, and the staff see both notes in the Item form. When an Item has several notes, the first untyped one is its public note and the first "internal" one its staff note; notes of any other type (written in the Item form) are neither and stay as they are.
20. The import and the switch bring `952$z` and `952$x` into these notes; the Koha switch reads them from the `itemnotes` and `itemnotes_nonpublic` columns. A note that is only spaces is left out, and one longer than 10,000 characters (a statement's limit) is cut there. An import that replaces Items sets the notes the incoming `952` has and keeps the ones it does not have, as it does for the other columns. Export writes them back to the same subfields. Items stored before this part get their notes from the `952` kept in their source record, by migration 157: an Item is found by a barcode met once in that record, as for the issue designation, and a kind of note it already has is kept.
21. The change form offers each note as "No change", "Replace with the text", "Add to the end" or "Clear", next to a text box (up to 2,000 characters). "Add to the end" puts the text after a space; it is Koha's regular expression `s/$/ text/`, the one libraries use in practice, and behaves like it: a note that is missing, empty or "0" is left as it is (Koha's `batch_update` skips a false old value), and the text goes before a final line break, where `$` matches. Notes are kept trimmed, so that line break goes; a note longer than 10,000 characters after the addition is cut there, as in item 20. "Replace" sets the first note of its kind, "Clear" removes every note of its kind, and notes of other types stay. A text with "No change", "Replace" or "Add to the end" with no text, and "Clear" with a text are refused with the form kept. An Item counts as changed only when a note's text differs. The rest of Koha's regular expressions are out of this version (section 5).

### Deleting Items (part b1)

22. **Permission.** The "Delete" tab needs a new permission, **delete Items** (`delete_items`; Koha: `tools.items_batchdel`). Migration 164 gives it to every account and profile with cataloguing, and the command line gives it with cataloguing, as for the other permissions split out of it ([staff profiles](../operations/staff-profiles.md)). The switch gives it to the staff who had that Koha permission, or the whole `tools` module. The deletion sits under the report of the same list (item 2), after the change form, and only for staff with this permission. Staff who have it without cataloguing open the screen and read the list, and see the deletion but not the change.
23. **Refusals.** For each Item, the first reason that applies, in Koha's order (`Koha::Item::safe_to_delete`):
    1. **on loan** (`book_on_loan`);
    2. **a hold it fills**: waiting, in transit or in processing (`book_reserved`);
    3. **a hold on this Item**: an item-level hold not yet filled (`item_has_holds`);
    4. **linked from another description**: a statement of another entity has the Item as its value (`linked_analytics`, which counts the records whose `773$9` names the Item; Elzevir's host links name Instances, [parts and host](parts-and-host.md), so only a statement can name an Item);
    5. **the last Item of a record with holds**: the Instance has holds on the record and this is its only Item (`last_item_for_hold`).

    Koha's other reason does not apply: "not same branch" (`not_same_branch`) needs `IndependentBranches`, which Elzevir does not have.
24. **One more refusal.** Elzevir also refuses an Item **in transit** between branches, which Koha deletes along with its transfer. Deleting it would leave the receiving branch waiting for an Item that no longer exists. It comes after Koha's reasons, so an Item Koha keeps is kept for Koha's reason. This is a deviation (`docs/known-deviations.md`, DEV-0006).
25. **Last Item, counted in the list.** Item 23.5 counts the Items left in the Instance after the deletions already accepted in the same list, so deleting the two Items of a record with holds refuses one of them. Koha reads the database once per Item, inside the same transaction, and gives the same answer. The Items go **by Item number**, whatever the list's order, as Koha's job sorts the numbers before it starts (`BatchDeleteItem::process`): of the two, the one with the higher number is refused, and the result lists the Items in that order too.
26. **The command.** "Delete" asks for a second click that names the count. The first click reads the list again, so the count and the Items are what the list finds at that moment, and "Cancel" goes back to the report. The second click sends `catalog.delete_items { items, delete_empty }` (`delete_empty` comes with part b2). The Items that pass are deleted in one transaction; the others are reported with their reason. The result counts "40 deleted, 2 refused (1 on loan, 1 last Item of a record with holds), 1 not found".
27. **What is kept.** Each deleted Item is moved to `deleted_items` with its columns, its statements, when and by whom (Koha: `deleteditems`). The history that names it keeps its number: ended loans, ended holds, ended transfers, notices sent and local uses. Reports read the barcode and title from `deleted_items`. Migration 164 creates `deleted_items` and rebuilds those five tables so that their Item number refers to an Item that may be gone. Since that history keeps the number, a number is never given again: a new Item gets a number above every Item's, deleted ones included, as Koha's `AUTO_INCREMENT` does.
28. **Index and versions.** Each Instance that lost an Item has its version increased once and is reindexed: availability, facets and the OPAC no longer show the Item.
29. **Audit.** The command goes to `audit_log` with who ran it and the Items listed, by number; `deleted_items` keeps each deleted one's barcode under that number, with who deleted it. The Instance's history shows "Items deleted" with the barcodes of its own Items (else their accession numbers, else their numbers), read back from `deleted_items`.
30. **One at a time.** The grid ([items](items.md)) gets "Delete Item" for its current row, only for staff with `delete_items`. The first click asks, naming the row's barcode; the second sends `POST /equipe/acervo/instancia/{id}/exemplares/{item}/exclusao` with the grid's version, and the server sends the same command for that Item, with the same refusals. As when saving the grid, an older version is refused (409) before anything is sent, and an Item that is no longer one of the record's is reported gone without a command. A deleted Item leaves the grid, which takes the record's new version, and closing the grid reads the family again. A row not saved yet is no Item to delete, and pending changes in the grid are saved or discarded first, so the deletion never mixes with them.

### Instances left without Items (part b2)

31. The Delete tab has a box, "Also delete records left without Items" (Koha: `del_records`), not ticked, offered only to staff who also have the cataloguing permission, as Koha shows it only with `edit_catalogue`; the writer refuses the command with the box for anyone else, and the page answers 403. The box keeps its state through the second click, which sends it. With it ticked, each Instance whose last Item was deleted in this list is deleted too, unless:
    - it has a subscription (Phase 10), which keeps it, as Koha's record page refuses to delete a record with subscriptions;
    - it hosts parts or is a part of another record ([parts and host](parts-and-host.md)), which keeps it, so the links do not turn into descriptions without anyone asking;
    - it has a deposit in the digital repository ([deposit](../repository/deposit.md)), whose files belong to it (Koha has no repository);
    - a statement of another entity has it as its value, as for an Item (item 23.4), so no description is left pointing at nothing.

    The reasons are checked in this order, and the first that applies is the one given. An Instance that kept an Item, or that lost none in this list, is not looked at. The Instances are looked at once each, in the order their first deleted Item has in the result (Koha: the record numbers of the deleted Items, each once). The result lists each Instance looked at, by its title, deleted (saying whether its Work went too) or kept with its reason, under the Items, with its own counts ("1 record deleted, 2 records kept"); without the box, none. The command carries the box as `delete_empty` (Koha: `delete_biblios`), off when absent.
32. A deleted Instance goes with its statements, its holds (cancelled, as Koha's `DelBiblio` does, though item 23.5 leaves none; each moves to the ended holds as cancelled, at the database's time in UTC), and its list memberships ([batch](batch.md), item 19). Its Work goes too, with its statements and its places in saved lists, when no other Instance is left and no other Work refers to it, by a relation or a statement ([moving](moving.md), item 21); the result names it. A Hub is never deleted here, even one left without Works. A patron's hold history and data export read the title of a deleted Instance from `deleted_instances`, and the barcode of a deleted Item from `deleted_items`. Each deleted Instance moves to `deleted_instances` with its title, its Work's number and its MARC as exported, as MARCXML (Koha: `deletedbiblio_metadata`), so it can be read back. Its ended holds keep its number, as Koha's `deleted_biblionumber` does: migration 171 creates `deleted_instances` and rebuilds `ended_holds` so that its Instance number refers to an Instance that may be gone. As for Items (item 27), a number is never given again: a new Instance gets a number above every Instance's, deleted ones included, and a new Work one above every deleted Instance's Work.
33. A deleted Instance's address answers 404 in the OPAC and the staff interface, as in Koha, and the search index drops it through the writer's effect, as for any change.

### Several copies at once (part c)

34. In the grid, "+N rows" ([items](items.md), item 22) gets a "First barcode" field, next to the starting accession number. The barcodes count on by one, as Koha's do (Koha has no step for barcodes). The grid asks the server for the run (item 36) before it adds the rows, and adds none when the server refuses, showing why. The new rows inherit from the last row, as today.
35. **The next barcode** follows Koha's rule for its default `autoBarcode` format (`C4::Barcodes::next_value`): the last run of digits is the counter. It grows by one and keeps its width (`ABC0099` gives `ABC0100`); a run of nines widens (`ABC99` gives `ABC100`). A barcode with no digit at the end cannot be continued and is refused, as Koha refuses with `no_next_barcode`.
36. **Barcodes already used** are skipped, as Koha does: the starting barcode is the first new copy's when it is free (Koha's `additem.pl` puts the typed barcode on the first copy), a taken one is passed over and the count goes on from it, and the grid says how many it skipped. A barcode is taken when an Item has it in any case, as Koha's database finds it. The server gives the free barcodes, `GET /equipe/acervo/exemplares/codigos?de=ABC0099&quantos=20`, to staff with the cataloguing permission, so the grid never saves a taken one: `200` with the barcodes, the number skipped and the message, or `422` with the reason (`bad-start`, `bad-count`, `no-number`, `too-many-taken`). It tries at most 10,000 barcodes, and refuses past that (Koha keeps trying and can loop for ever).
37. The copy number also grows when it holds digits only (Koha: `$copynumber++` when it matches `^\d+$`): the new rows count on from the last row's copy number, keeping its width (`09` gives `10`, `099` gives `100`), with or without a first barcode.
38. At most 500 copies at once, the grid's batch limit ([items](items.md), item 11). Koha caps at 1,000.

### Proof on the oracle (each part)

39. Each part proves itself against Koha with **fictional** Items made in a rolled-back transaction on the oracle, never Paulo's data, as the earlier oracle proofs did:
    - **a1:** one barcode file run through Koha's batch modification (`Koha::Items::batch_update`), recording each Item's changed fields and the unchanged ones. Recorded on 2026-12-11 by `tools/koha-parity/item_batch.pl` into `koha-item-batch-oracle.tsv`: four scenarios (set seven columns, clear six, prices as stored, prices written otherwise) over twelve fictional Items, with the list read as `batchMod.pl` reads it (a stored lower-case barcode found from upper case, and `FICT-C1` not finding `FICT-Ç1`, which the database's collation matches but `lc` does not). Locations and collections are left out: Koha's are authorised values and Elzevir's belong to a branch, so they have no shared fictional setup yet;
    - **a2:** marking lost an Item on loan, recording the charge and the return. Recorded on 2026-12-11 by `tools/koha-parity/item_batch_status.pl` into `koha-item-batch-status-oracle.tsv`: seven batch steps over six fictional Items, four of them lent by raw rows with an overdue fine of 1.00 still accruing, and a processing fee of 3.00. The steps are: lose one on loan and one on the shelf (the patron charged 3.00 and the replacement price, the fine turned `LOST`, the loan ended); the same again (nothing modified, nothing charged); another lost number (both modified, nothing charged); found (both charges `FOUND` and refunded with `LOST_FOUND` and `PROCESSING_FOUND`); "Mark items returned" alone (the loan ended and the fine left `UNRETURNED`; the Item on the shelf not modified); lost and returned at once (the loss ends the loan, so `modified_fields` counts 1); damaged and returned (2). `item_list_status.rs` replays them and compares each Item's flag, statuses, loans and every account line, matched on the first run;
    - **a3:** the notes changed by `batch_update`, "Add to the end" as `batchMod.pl` sends it (the regular expression `$` replaced by a space and the text). Recorded on 2026-12-11 by `tools/koha-parity/item_batch_notes.pl` into `koha-item-notes-oracle.tsv`: three scenarios over eleven fictional Items. "Add to the end" changes a note with text and one ending in a line break (the text before it), and leaves an empty note, a note "0" and a missing one. Replace sets both notes and leaves an Item that already holds them. Clear empties both and leaves an Item without notes. `item_notes_oracle.rs` imports Koha's MARCXML and replays them, comparing each Item's flag, both notes and `modified_fields`. It matched on the first run, apart from the two choices in section 5 (the trailing line break, and an empty note);
    - **b1:** `safe_to_delete` for one fictional Item in each of the refusals Koha has (on loan, set aside, item-level hold, last Item for a hold; Koha links an Item through `773$9`, which the switch does not bring as a statement, so "linked" is proven by the store tests only) and one that passes. Recorded on 2026-12-12 by `tools/koha-parity/item_batch_delete.pl` into `koha-item-batch-delete-oracle.tsv`: twelve scenarios over nineteen fictional Items, each one record and one run of Koha's own job (`Koha::BackgroundJob::BatchDeleteItem::process`, in the recording process): free, on loan, on loan and waiting (on loan wins), waiting, a hold in transit (both `book_reserved`), an Item-level hold, the last Item of a record with a hold, both Items of such a record listed backwards (the lower number deleted, the higher refused), one of two, an Item in a transfer (deleted by Koha, kept by Elzevir: DEV-0006), a hold on the record's other Item (deleted), and all reasons in one list. `IndependentBranches` was off. `item_deletion_oracle.rs` replays them and compares the Items deleted and refused, in order, with the reasons, the Items left and those kept in `deleted_items`. It matched once Elzevir took the Items by number (item 25): before, it went in the list's order;
    - **b2:** "Also delete records" (`delete_biblios`) in the same job, over records left without Items. Recorded on 2026-12-12 by `tools/koha-parity/item_batch_delete_records.pl` into `koha-item-batch-delete-records-oracle.tsv`: eight scenarios over fictional records: a record whose only Item goes (deleted, its MARC kept in `deletedbiblio_metadata`, and an ended hold that keeps naming it), one of two Items (kept), both Items listed backwards (deleted), one Item refused for a loan (kept), two records listed backwards (deleted in the order of the Items taken), a record with a subscription and the host of a part (deleted by Koha, kept by Elzevir as section 5 says; the part stays in both), and the box not ticked (kept). `item_deletion_records_oracle.rs` replays them and compares the Items deleted and refused, the records deleted in order, the records kept, the MARCXML kept in `deleted_instances` and the ended hold that names a deleted record. It matched on the first run, apart from the two choices in section 5;
    - **c:** `C4::Barcodes::next_value` for a set of barcodes (`ABC0099`, `99`, `X-1`, `ABC`, `2026-0009`).

    The recordings stay in `crates/elzevir-store/tests/data/`, and the tests replay them.

## 2. Edge cases

1. A list with `000123`, `000123 `, `000123` and `ABC` gives one Item for `000123` (repeated twice) and `ABC` under "Not found".
2. `abc001` finds the Item with barcode `ABC001`, as in Koha.
3. A list of 1,001 distinct barcodes is refused whole; a list of 1,000 is read.
4. A file with bytes that are not UTF-8 is refused with the reason, before anything is read.
5. A change of home branch to a branch where the Item's location does not exist refuses that Item (`NotInBranch`) and changes the others.
6. A change that sets every field to what one Item already has lists it as unchanged, and its Instance's version stays.
7. Marking lost an Item on loan in a batch charges its patron once, as at the desk; running the same batch again changes nothing (already lost) and charges nothing.
8. A batch with a status change sent by staff without the circulation permission is refused whole (403).
9. Deleting an Item on loan, an Item with a waiting hold, an Item with an item-level hold and the only Item of a record with a record-level hold gives the reasons of item 23, in that order of priority when one Item has several.
10. Deleting both Items of a record that has a record-level hold deletes the first and refuses the second (`last_item_for_hold`).
11. A deleted Item's ended loans still show its barcode and title in the reports, read from `deleted_items`.
12. With "Also delete records" ticked, an Instance with a subscription loses its Items and is kept, listed with "has a subscription".
13. `ABC0099` with 3 copies, when `ABC0100` is taken, gives `ABC0099`, `ABC0101` and `ABC0102`, and says one barcode was skipped. When `ABC0099` itself is taken, the copies start at `ABC0100`.
14. `ABC` with 2 copies is refused: "this barcode has no number at its end to continue".

## 3. Origin in Koha

- `tools/batchMod.pl` (the list, the not-found barcodes and numbers, the form, `MaxItemsToProcessForBatchMod`, `del_records`), `koha-tmpl/intranet-tmpl/prog/en/modules/tools/batchMod-edit.tt` and `batchMod-del.tt`.
- `Koha::Items::batch_update` (per Item, `modified` only when a value differs, `LostItem` with `batchmod`, `mark_items_returned`), `t/db_dependent/Koha/Items/BatchUpdate.t`.
- `Koha::BackgroundJob::BatchDeleteItem` (`safe_delete` per Item, then `DelBiblio` for the records left empty when asked), `Koha::Item::safe_to_delete` and `t/db_dependent/Koha/Item.t` (the reasons and their order), `C4::Biblio::DelBiblio`.
- `cataloguing/additem.pl` ("Add multiple copies", at most 1,000, skipping taken barcodes, copy number incremented) and `C4::Barcodes::next_value` and `parse`.
- Permissions `tools.items_batchmod`, `tools.items_batchdel` and `tools.items_batchmod_restricted` (`installer/data/mysql/mandatory/userflags.sql`).

## 4. Parity

Parity is required for which Items a batch changes, the reasons a deletion is refused and the next barcode, each recorded on the oracle as item 39 says. The screen is free to improve on Koha's (interface). The VM is restored after each recording: the fictional rows removed and the counters (`AUTO_INCREMENT` of `items`, `biblio`, `action_logs`) reset.

## 5. Deviations and choices

- Koha runs a batch as a background job, one transaction per Item. Elzevir writes the accepted Items in one transaction and answers in the request, since a list holds at most 1,000 Items.
- Koha counts a column as modified when the text it reads back differs from the text typed, so a price of `45.9` over a stored `45.90` (or `60` over `60.00`) changes the Item, its timestamp and its record's index, with the same amount. Elzevir compares amounts and dates, so that Item is listed as unchanged and its Instance keeps its version (edge case 6). The oracle recording shows it (`price written otherwise`, item 39); every other Item of the recording changes or stays as in Koha.
- Koha's "Add to the end" on a note that ends in a line break keeps the line break after the added text; Elzevir keeps notes trimmed, so the line break goes (item 21). Koha's note has no length limit; Elzevir cuts a note at 10,000 characters, a statement's limit.
- Koha stores an empty note as a text apart from no note, and clearing it counts the Item as modified. Elzevir has no empty note (the import leaves it out, item 20), so clearing it leaves the Item unchanged. The oracle recording shows it (`FICT-L03`, item 39).
- Koha deletes an Item in transit; Elzevir refuses it (item 24).
- Koha deletes a record with subscriptions in a batch when asked; Elzevir keeps it, as Koha's record page does (item 31). Elzevir also keeps a host, a part, a record with a deposit and a record another entity links to (item 31): Koha's host and part links are `773` text that stays behind, and Koha has no repository or statements.
- `BarcodeSeparators`, `MaxItemsToProcessForBatchMod`, `MaxItemsToDisplayForBatchMod` and `MaxItemsToDisplayForBatchDel` are fixed at their Koha defaults (`\s\r\n`, 1,000, all of them shown).
- Koha's restricted batch modification (`items_batchmod_restricted` with `SubfieldsToAllowForRestrictedBatchmod`) is out of this version. Elzevir's staff profiles give or withhold the whole tool.

## 6. Out of this version

- Koha's regular expressions on any field, beyond "Add to the end" for the notes (item 21).
- Koha's other `autoBarcode` formats (`annual`, `hbyymmincr`, `EAN13`) and barcodes made without a starting one: planned as part d, in [automatic barcodes](automatic-barcodes.md).
- Changing the barcodes themselves in a batch.
- Deleting serial issues with their Items (Koha: `del_serial_issues`); an Item of a received issue is refused until Phase 10 says what to do with it.
