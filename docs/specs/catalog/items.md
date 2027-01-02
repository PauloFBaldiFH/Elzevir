# Item grid (v0)

> Status: v0, task 2.7. Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §5 and §9, the [bibliographic model](bibliographic-model.md), [MARC21 mapping](marc21-mapping.md) §1.4, and [editing](editing.md). Task criterion: **50 items scanned in a row without losing a scan, with per-cell rejections**.

Task 2.7 has two parts, each in its own PR:

- **2.7a, writes:** the `catalog.save_items` command, per-row validation, and the route that writes a batch (items 1 to 11 and 13 to 16).
- **2.7b, screen:** grid reading (item 12) and the `<elz-item-grid>` grid in the items column, with keyboard navigation, barcode scans, `Ctrl+D`, and "+N rows" (items 17 to 29).

Deferred: in-grid filtering and sorting, rendering only visible rows (item 27), visible columns and widths saved per user (§5), and quick circulation (Phase 3). Deleting an Item from the grid ("Delete Item") follows its own rules in Koha (loans, holds, last item) and is specified in [item batches](item-batches.md), item 30.

## 1. Behavior

### What the grid edits

1. Each row is an item of the Instance. Editable columns are those in the item record: barcode, accession number, call number, home branch, current branch, location, collection, item type, item number, price, and replacement price (what a loss charges, [lost items](../circulation/lost-items.md), item 4). Status (available, checked out, lost, and so on) appears as an indicator and **cannot** be edited in the grid. Circulation owns it (Phase 3).
2. Acquisition date and status numbers for an existing item stay as they are. New items start with normal status (zeros) and without these fields. A batch that does not say the replacement price, as one sent by an earlier screen or a recipe, keeps the one the Item has.

### Command

3. `catalog.save_items` (`CatalogCommand::SaveItems`) writes the batch for one Instance. Rows with an `id` update that item. Rows without an `id` create new items in the order supplied.
4. The batch supplies the Instance `row_version` read when the grid opened, as with editing ([editing](editing.md), item 6). Different version: `CatalogRefusal::Stale`, no writes.
5. **Atomic:** every row goes in or none does. Rejections come back together, one per cell in `CatalogRefusal::ItemRows`, with the row position in the batch, column, and reason:
   - unknown branch (home or current);
   - unknown item type;
   - barcode already used by another item (from the database or another row in the same batch);
   - item (`id`) missing or belonging to another Instance.
6. Swapping barcodes between two items in the same batch is allowed. Uniqueness applies to the batch result instead of row order.
7. Location and collection are vocabulary terms, as in import. A new code creates the term.
8. An accepted batch increments the Instance `row_version` once and reindexes it (the index shows items). The response includes the new version and IDs of all rows in batch order, so the grid can continue editing without rereading.
9. An empty batch is accepted if the version matches, with no writes.

### Validation before the command

10. A pure app-layer function (`items.rs`) checks and normalizes rows before the command. It also rejects per cell, all together:
    - trim spaces at the ends; empty text becomes an empty field;
    - home branch and item type are required; a blank current branch defaults to home;
    - price and replacement price accept `12,50`, `12.50`, or `12` and become cents; other formats are rejected;
    - a duplicate barcode within the batch is rejected on both rows.
11. A batch has at most 500 rows (explicit input limit).

### Routes

12. `GET /equipe/acervo/instancia/{id}/exemplares` returns the grid (HTML fragment) with saved rows, version, and lists of branches and item types for selection cells. It requires a session and the `cataloguing` permission (without it: 403. Items can still be read without editing in the block, listing item 42).
13. `POST /equipe/acervo/instancia/{id}/exemplares` writes the batch. Body: `{"version": n, "rows": [{"id": 12 | null, "barcode": "...", ...}]}`. Same security as editing: session (401), CSRF and permission (403), and who wrote it in `audit_log`.
14. Accepted: 200 with `{"version": n, "ids": [...], "barcodes": [...]}`; `barcodes` holds, for each row, the automatic barcode the save gave it, or `null` ([automatic barcodes](automatic-barcodes.md), item 8), and the grid shows it in the row. Rejected in validation or by the command: 422 with `{"errors": [{"row": 3, "field": "barcode", "message": "..."}]}`. Old version: 409 with `{"current": n}`.
15. Rejection messages come from Fluent, as in editing.
16. MARC export already handles items. An edited row retains Koha subfields from `952` with the same barcode. A new row becomes a new `952` ([mapping](marc21-mapping.md), §1.4).

### Screen (2.7b)

17. Catalogers see "Edit items" in the focused Instance block. The grid opens in the items column, anchored to the Instance, which stays visible at a glance on the left (§5).
18. The grid follows the WAI-ARIA *grid* pattern with roving `tabindex`. Arrows move between cells, `Tab`/`Shift+Tab` move along the row, `Enter` confirms and moves down, `F2` or typing edits, `Esc` cancels the cell, and a second `Esc` closes the grid (prompting if there are unsaved changes).
19. **Barcode scanning:** the barcode reader acts as a keyboard. In the "barcode" column, `Enter` confirms and moves down. On the last row it creates a new row inheriting home branch, current branch, location, collection, item type, and call number from the previous row, with the cursor already at the barcode. This makes 50 successive scans into 50 rows without missing a scan. If scanning ends and the user presses `Esc` on the row awaiting the next scan, that row disappears. A row that was waiting for a scan and received nothing is not written.
20. Keystrokes never go to the server. The grid saves only on `Ctrl+Enter` or the "Save" button.
21. `Ctrl+D` copies the value from the cell above.
22. "+N rows" adds N rows inheriting from the last, with optional starting accession number and increment (`2026/0001` with increment 1 generates `2026/0001` to `2026/00NN`: the final number in the text increases and keeps its leading zeros). An optional first barcode gives the new rows free barcodes counted on from it, and a copy number of digits counts on from the last row ([item batches](item-batches.md), items 34 to 37).
23. A new or changed row stays marked until saved. Rejection appears in the cell (item 5) with a message, and focus moves to the first rejection.
24. A successful save updates the version and IDs and clears the marks. The family is reread so the badges show its items.
25. Leaving the grid, shifting focus, or closing the family with unsaved changes prompts first ([editing](editing.md), item 32).
26. Branch and item type are chosen from a list of known names. Location and collection are free text with suggestions from names already in use. Typing the name or code (case-insensitively) selects that code. Other text stays as typed and is checked by the command (item 5).
27. The grid renders all rows. Rendering only visible rows above 200 (§11) is deferred until measurement shows it is needed. Measured in Chromium (local server, 2026-11-14): adding 250 rows takes 89 ms, saving them 113 ms, reopening the grid with 252 rows 128 ms, and pressing arrow keys 100 times in a row 614 ms (about 6 ms per keystroke, including Playwright itself).
28. The grid is a *Web Component* (`<elz-item-grid>`) in dependency-free JavaScript, in the same module as the listing.
29. **Display names in place of codes.** Branch, location, collection, and circulation policy are stored by registry ID. Every screen displays names (`branches.name`, `sublocations.name`, `collections.name`, `circulation_policies.name`): the grid, listing badges, field sheet, and OPAC. In the grid, the cell shows the name and stores the ID, which the batch sends. The location and collection list shows "branch · name." Names come from Koha and are edited in a dedicated screen (next task). Since the OPAC caches pages by record version, renaming a code will need to invalidate those pages.

### Batch values and refusals in text (evolution roadmap item W1-21)

30. **Values for the whole batch.** Above the grid, beside "+N rows", a select for each column that chooses from a list (home branch, current branch, location, collection, circulation policy) gives the value once for the whole batch. Each new row starts with the batch values, and the row above gives only what the batch leaves on "as the row above". Changing a batch value fills that column in every row not yet saved; saved Items are not changed from here (changing many saved Items is [batch editing](batch.md)).
31. A batch value starts, in this order: with the only name of the list, for the home branch and the policy, when the library has exactly one, so a library with one branch and one policy is never asked; with the value chosen last in this browser tab; empty otherwise. Location and collection never start alone, because leaving them empty is a valid choice, and they offer only the places of the batch's home branch.
32. Opening the grid of an Instance from an acquisitions receipt, with the order line's values, is left to the receiving item (Pass 3, S-BLK-06, fourth source); the grid does not invent it.
33. A refused cell says why, in text: the message under the grid lists every refusal as "Row 3, Home branch: This column cannot be empty.", and the refused cell under the focus repeats its own line, which a screen reader reads with the cell (`aria-describedby`).
34. A refusal never loses what was typed: every row stays as it was, with its marks, so fixing the refused cell and saving again sends the whole batch, the rows before and after it included.
35. Measured by the Pass 3 script (six Items scanned into an Instance with none, in a library with one branch and one policy): 35 keys besides the scans before this item, `Ctrl+Enter` alone after it (`e2e/item-grid-batch.mjs`).

### Pasting from a spreadsheet (evolution roadmap item W3-10)

36. Pasting (`Ctrl+V`) a block of cells copied from a spreadsheet fills the grid from the focused cell: each line goes to one row, each column to the next one in the grid's order. A line past the last row adds a row. Pasting while a cell is being typed in does the same when the block has more than one cell; a single value goes into the text being typed, as in any field.
37. A row the block adds starts as any new row (items 19 and 30), except in the columns the block covers: there a blank cell takes the batch value, when there is one, or stays blank. It never takes the value of the row above, which the spreadsheet showed as blank. An unsaved row that the block goes over is treated the same way.
38. Over a saved Item, a blank cell of the block changes nothing. A paste may cover many rows at once, so it never erases a stored value; erasing is done in the cell. A wholly blank line passes over its row, and adds none.
39. A column that chooses from a list takes the **name** the screen shows, in any letter case; a location or collection is looked for among those of the row's home branch. Stored numbers are not accepted, because the screen never shows them.
40. A name the list does not have, a name two options share, and a text over 256 characters stay in the cell as pasted, marked as refused with the reason in text (item 33). The batch is not sent while one of them remains, so a wrong name is never guessed or dropped.
41. Nothing is cut in silence. A block with more columns than the grid has from the focused cell on, or one that would leave more than 500 rows to save (item 11), is refused whole: nothing is pasted, and the message gives both numbers. Blank columns and lines at the end of the block do not count.
42. After a paste the message says how many rows were filled and how many of them are new, and that nothing is saved yet. The focus goes to the first refused cell or, without one, to the first pasted cell. Saving is still `Ctrl+Enter`, with the same checks for every row (items 5 and 10).
43. Giving a refused cell another value takes its mark and its reason away; the next save checks it again.

### Where new Items start (evolution roadmap item W3-10)

44. Each branch may choose, under **Branches and policies** (`/equipe/admin/cadastros`, permission `cataloguing`), one of its own locations as the **location of new items**, such as "Processing". It is empty until the library chooses. The choice is a detail of the branch, like its barcode prefix, and is in the branch's History. A location chosen this way is in use, so it is not deleted.
45. A new Item saved **without a location** takes the one of its home branch: in this grid, in the copies of an order line, whether typed, repeated from another line or read from the vendor's file, and in the Items of a serial issue. A location the Item names always wins, the row above and the batch values included (items 19 and 30). In the grid a new row with an empty location shows, in gray, where the save puts it.
46. It decides only when the Item is made. Editing a saved Item and clearing its location leaves it without one, setting or changing the choice moves no Item, and an Item brought by an import, by the switch from Koha or by a restore stays as its source has it.
47. The switch reads Koha's `NewItemsDefaultLocation`, which is one `LOC` code for the whole installation: every branch gets its own location of that code, created in the branches that have none, as an Item with that code would create it.
48. **A type Koha did not lend** (audit of rules, finding KOH-3; Paulo, 2026-12-28). Koha's `itemtypes.notforloan` keeps every Item of a type at the library. The switch gives that status to each Item that came ([cutover](../migration/koha-cutover.md), item 8c), and a new Item of the type starts available, like any other. So the grid says it as soon as a row not yet saved has such a type, naming the type and what to do: give the Item the status "not for loan" under Item status. The line stays after the save, when the status is given. The forms that make Items when an order, a gift or a serial issue arrives say it next to the type in their list. Which types they are comes from the report the switch recorded, so a library that did not come from Koha never sees any of this.

### Where an Item came from, its prices and its address

49. **Who it came from** is a text in the library's words, up to 256 characters: a shop, another library, "Donation". It is the `$e` of a `952` (Koha: `items.booksellerid`), and is the staff's: the record's fields show it under the acquisition date, item batches change it, and the reports have it. It comes with the import and with the switch, and the staff's exports give it back. No public page and no public copy of the record has it ([opac visibility](opac-visibility.md), items 11a and 11b), since it may name whoever gave the book.
50. It says nothing about **how** the Item came. Whether it was a purchase, a gift or an exchange is known only when an order or an entry of Elzevir made it ([gifts](../acquisitions/gifts.md), item 24), and is never guessed from this text. An Item made from a gift does not get the donor's name here: the entry has it, where it can be erased. An Item received from an order gets the vendor's name and, as the day of its replacement price, the day it was received, as in Koha.
51. **A vendor's number.** Koha writes the vendor's number here when an order is received, and shows the vendor's name in its place. Once the switch has brought the vendors, an Item whose text is the number of one of them gets its name, and the report counts them. A number that is no vendor's stays as it is. From then on the exported `$e` has the name.
52. **The day of the replacement price** is the `$w` of a `952` (Koha: `items.replacementpricedate`). Changing the price does not change the day by itself, as in Koha, where the cataloger writes it; item batches change both. An Item that came without the day has none: Koha writes the day of the import there, which says nothing about the price.
53. **The Item's own address**, the `$u` of a `952` (Koha: `items.uri`), is a `bf:electronicLocator` of the Item, as the Item form already writes it: the digital copy of this copy, say. The OPAC shows it as "Open online" beside the copy, when it may become a link ([search and record](../opac/search-and-record.md), item 23). An address that is not of the web is not taken, and the import says so ([what an import leaves out](marc-left-out.md)).
54. **Prices as people write them.** A price is read as `45.90`, `45,90`, `R$ 45,90`, `1.234,56` and `1,234.56`, in a record, in a spreadsheet and in item batches. With two different separators the last one is of the cents; the same one twice is of the thousands. A single one before three digits (`1.234`) is a thousand for some and a fraction for others, so it is not read, and the import says which Items have such a price. Koha keeps only `45.90`, and drops the others without a word.
54a. **Koha's way, by choice** (`technical.cataloging.koha_item_prices`, off at first; Paulo, 2027-01-02). With it on, an import of MARC records keeps a price only when it is digits, with a point before the cents or without cents, and an Item that brings no day for its replacement price gets the day of the import, in the library's time zone, even when it brings no price, as Koha does. The prices left out are counted in what the import says it did not read, and are only in the original record from then on: a `952` written again does not have them. A review of a file does not show that day, since the import may come later. It changes no Item already stored. A spreadsheet and item batches read prices as in item 54 either way, and the switch from Koha brings what the Koha database holds.
55. **Nothing is taken off in silence.** A price or an address that was not read stays in the `952` that goes out, also after the Item is changed, until a value takes its place. Items stored before these fields existed get them from the record they came in, found by their barcode, or else by their inventory number, or else by their call number, when only one Item has it there and here. What could not be told apart stays in the original record.
56. **An Item that came without a call number** (`technical.cataloging.call_number_from`). The call number of its record (`090 $a` and `$b`) comes first. Without one, the library chooses the classification that gives its number: Dewey (`082 $a`, at first), the Universal Decimal Classification (`080`: the class and its auxiliaries, `$a` and each `$x`, written together, and then the item number, `$b`), or none. The record may have both numbers, and only the library knows by which one its shelves are ordered, so the other is never taken in its place. An import counts the Items that stay without a call number, in the review and in the result. It changes no Item already stored, and what a `952` says is never changed.

## 2. Origin in Koha

- Adding and editing items: `cataloguing/additem.pl` (`C4::Items::AddItemFromMarc`, `ModItemFromMarc`; `Koha::Item->store`).
- Batch: `tools/batchMod.pl` (batch editing) and "Add multiple copies" in `additem.pl`, which increments the barcode (`C4::Barcodes`).
- Where new Items start: `NewItemsDefaultLocation` in `Koha::Item->store`, only for an Item being created and only when it has no location (`t/db_dependent/Koha/Items.t`, "location NOT passed to ->store").
- Where it came from: `booksellerid`, `replacementpricedate` and `uri`, recorded on the oracle by `tools/koha-parity/item_origin.pl`; the vendor's name in the place of its number in `Koha::Item::strings_map`; what receiving writes, in `acqui/finishreceive.pl`.
- Unique barcode: `itembarcodeidx` constraint on `items.barcode`.
- Permission: `editcatalogue` (`edit_items`).

## 3. Parity

Items 44 to 47 follow Koha's rule, with two differences. The place is chosen per branch, because a location belongs to a branch here. Koha also applies it to the Items of a staged MARC import, which here keep what the file says (item 46): a file that names no location says so, and [batch editing](batch.md) gives one to all of them at once. Koha keeps the shelf an Item will go to in a second field, `permanent_location`; that belongs to the roadmap item that moves Items out of processing (`W2-28`).

Items 49 to 53 keep what Koha keeps. Two differences are of the import: it reads more ways of writing a price (item 54), and invents no day (item 52): DEV-0115.

`livre`: the grid is interface. Required parity remains MARC export (`952`), which item 16 preserves. Koha has no pasting into items; its `additem.pl` only repeats one item with counted barcodes. Intentional difference: Koha saves one item at a time. Elzevir saves the whole batch or nothing.

Tests: `e2e/item-grid-batch.mjs` (batch values, refusals in text, the key count, pasting), `crates/elzevir-app/src/items.rs` (validation), `crates/elzevir-store/tests/items.rs` (command, atomicity, barcode swap, version, export), and `crates/elzevir-web/tests/staff_catalog.rs` (routes).
