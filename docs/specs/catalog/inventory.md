# Inventory by barcode scanning

> Status: task 5.5 complete, parts a (model and command) and b (screen and CSV); evolution roadmap item W3-17, parts 1 (live inventory, section 6) and 2 (what is missing and what needs attention, one shelf order, more filters). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.5).

## 1. Behavior

1. Each item stores the date it was last seen during an inventory scan (`items.last_seen`, migration 67). The field is empty until the first scan.
2. **Scanned codes.** The scan text is split into codes by spaces, line breaks, commas, or semicolons. Codes containing control characters, codes longer than an item code (64 characters), and duplicates (case-insensitive) are excluded and counted separately. Codes stay in scan order. A scan has at most 20,000 codes. Anything above that is rejected.
3. **Area counted.** The area combines the supplied criteria, each optional: branch (the item's home or current branch), location, collection, and call number range. The range follows the shelf order the form names (item 9), as item 16 says. With only the start number, the range is what starts like it (`869` captures `869.1` and `869.93`).
4. **Expected on shelf.** Of the items in the area, the expected list includes items that pass the selected filters: unseen since a given date (or never seen), excluding checked-out items, excluding items set aside for a hold, only the items of the circulation policies marked, and only the items in the situations marked. A situation is one number of a status the library names ([lost items](../circulation/lost-items.md)): lost, damaged, withdrawn, not for loan. Each status also offers "none". Marking nothing of a status leaves it out; marking several takes any of them; and an item has to pass every status with a mark.
5. **Scanning.** Each scanned code finds the item case-insensitively. If the item is found and not withdrawn, `last_seen` is set to the scan date and the item stops being lost (the item version increases only if it was lost, and the OPAC record is rebuilt). A withdrawn item is not marked. A checked-out item is marked but stays checked out. Check-in takes place at the desk.
6. **Report.** First, in scan order, codes with issues:
   - code not assigned to any item;
   - withdrawn item;
   - checked-out item (reported only as checked out, even if it is out of place or was lost);
   - item outside the area (item 3), meaning "out of place";
   - item that was lost and has been found;
   - if order checking was requested, an item that should stand before the preceding scanned item or after the next one (withdrawn items do not count as neighbors, and a call number that does not read by the order is not compared).
   Then, if comparison was requested, expected items (item 4) that were not scanned, in shelf order: "not scanned" or "no barcode" for items without barcodes. Each row gives the item, code, title, and call number.
7. With no scanned codes and no comparison, the command is rejected. With only comparison, it returns the expected unscanned items without marking anything.
8. The command is `catalog.inventory`, requires cataloging permission, and is written in full to `audit_log`, including scanned codes.
9. **Shelf order.** The form names the order of the shelves: Dewey, UDC, Library of Congress, or another one, which is not checked. The order is the one contract of [shelf order](shelf-order.md), in this mode and at the shelf (item 15). Koha compares every call number by its **Dewey sort key**, which Elzevir keeps for the search and the hold queue: Uppercase. Replace `/` with a space. A letter prefix becomes a component of its own. Components are separated by periods and spaces. The first digit group stays as it is, and a second group immediately following it is padded with trailing zeros to 15 digits. With only one group, append `_000000000000000`. Join components with `_` and remove anything other than letters, digits, and `_`. In comparisons, `_` sorts below any letter or digit, as in Koha's database collation.

### Screen

10. **Inventory** at `/equipe/acervo/inventario` requires cataloging permission and is listed in the staff bar's tools. The form has the area (branch, with the option to use current instead of home branch; location and collection, each with its branch name; call number range), the shelf order, the filters for expected items (unseen since, excluding checked-out items, excluding items set aside for a hold, circulation policies, situations), the scan date (today by default), the code box, and the options to compare (checked by default) and check order.
11. Submitting runs the scan (items 2 to 7) and shows a summary above the form (scanned, marked as seen, expected), exclusions while reading the text (duplicates, overlong codes, nonprinting characters), and the issues table with code, title, call number, and issues in full. The form keeps the area and options and clears the code box, ready for the next shelf. A rejected request (no codes and no comparison, too many codes, invalid date) returns to the form with the message and the entered values (422).
12. The "Scan and download report (CSV)" button runs the same scan and returns `inventario.csv` with a header in the page language. **Every CSV file of a list or of a fixed report is written alike**, so that a double click opens it in columns and with its accents: UTF-8 with the mark by which Excel knows it (a byte order mark), CRLF-terminated lines, and between the cells a semicolon where the page's language writes a decimal comma (Portuguese) or a comma where it writes a decimal point (English), as the files of the report studio start ([reports](../operations/reports.md)). A cell with the separator, a quote, or a line break is enclosed in quotes. A cell starting with `=`, `+`, `-`, or `@`, after any spaces or tabs, gets a leading `'` so spreadsheets do not interpret it as a formula.
13. The text box accepts at most 1,300,000 characters (20,000 codes of 64 characters and a separator). Anything longer is rejected without being read.

## 2. Origin in Koha

- `tools/inventory.pl` (scan, marking `datelastseen`, lost item found, issues `wrongplace`, `checkedout`, `out_of_order`, `not_scanned`, `no_barcode`) and `C4::Items::GetItemsForInventory` (area and filters).
- `C4::ClassSortRoutine::Dewey::get_class_sort_key` and `t/ClassSortRoutine_Dewey.t`.

## 3. Parity

`livre` (inventory is outside the required parity areas). Evidence: unit tests in `elzevir-domain::inventory` (cases from `t/ClassSortRoutine_Dewey.t`, issues for each scanned item, unscanned items), in `elzevir-domain::shelf_reading` (range and order) and in `elzevir-app::inventory` (splitting codes), and `crates/elzevir-store/tests/inventory.rs` with the Koha sample catalog (out of order, lost item found, out of place, withdrawn, unknown code, not scanned, no barcode, marking as seen, "unseen since" filter, rejection without codes). Screen coverage is in `crates/elzevir/tests/patrons.rs` (permission, link in the bar, rejection, summary, duplicates, unknown code, CSV, and marking as seen) and the unit test for CSV cells.

## 4. Edge cases

1. Scanning the same code twice: scanned once and counted as a duplicate.
2. Lowercase code for an item registered in uppercase: found.
3. Scanning a withdrawn item: unmarked and excluded from "not scanned."

## 5. Deviations

- Koha checks in a checked-out item scanned in inventory (unless `dont_checkin` is set). Elzevir only reports it so check-in goes through the desk, with fine and hold handling.
- Koha scans a duplicate code twice and includes scanned withdrawn items under "not scanned." Elzevir scans the code once and omits the withdrawn item from that list.
- Koha stores the date and time in `datelastseen` and also changes it on checkout and check-in. Elzevir stores the date of the inventory scan.
- Koha accepts a file of codes. Here, the file contents are pasted into the box or read directly with a barcode scanner.
- Koha compares by one classification, the default of the installation, whatever the shelf holds. Here the shelf order is a choice of each count (item 9), and Dewey is the one offered first.
- Koha filters by item type; the circulation policy is what takes its place in Elzevir (item 4).

## 6. Live inventory at the shelf (W3-17)

Reading a whole range and looking at the report later (items 10 to 13) leaves the person far from the shelf when a problem shows. At the shelf, each reading answers at once, with the book still in hand.

### The session

14. **"At the shelf"** (`/equipe/acervo/inventario/estante`) opens a session and lists the open ones, each with what it counts, who opened it and when, and how many books were read; then the last 20 that ended. It needs the cataloguing permission, like the rest of the inventory. An open session is continued from any device and any day until somebody ends it.
15. A session counts an area (item 3: branch, by default the active one of the person's session, location, collection, range of call numbers) with the filters of item 4, and says by which **shelf order** its books stand: Dewey, UDC, Library of Congress, or another one. The order is the one contract of [shelf order](shelf-order.md), the same the call number generator uses; Koha compares every call number as Dewey. With "another", Elzevir knows no order, so it does not check any.
16. **The range follows the shelf order too.** `860` to `869` takes in what stands between them and everything that starts like either end, so `869.93` is in. With only the first number, the range is what starts like it, as in item 3. A book without a call number, or whose call number does not read by the order chosen, is in the area only when there is no range, or, the second, when it starts like an end. A range that ends before it starts is refused.

### Each reading

17. The screen is one field that follows the [operate by barcode](../interface/interaction-patterns.md) pattern: after each answer it is empty and focused, and each reading gives one line, the latest on top. Nothing has to be pressed between readings, so the shelf is covered with the reader alone.
18. **The answer** is one line with the barcode, the title, the call number and one of these, in words and with a mark of its own:

    | The book | What the line says |
    | --- | --- |
    | stands where it should | in place |
    | comes after a book it should come before | out of order, which book was read right before it (either of the two may be the one out of its place), and between which two books it belongs: the ones right before and after among the books expected on those shelves |
    | belongs elsewhere | the branch, location and collection of its record, which are not the ones being counted, or its call number out of the range |
    | is set aside for a hold | it belongs on the hold shelf |
    | is on loan | on loan, never to whom; it is not checked in |
    | was lost | found: it is lost no more, with what the rules say about its charge ([lost items](../circulation/lost-items.md)) |
    | is withdrawn | withdrawn, and not marked as seen |
    | is unknown | no Item has the barcode |

    Except for the last two, the Item is marked as seen on the day of the reading, as in item 5. The order compares each book with the last one the same person read in place. A place is only called wrong when both call numbers read by the order chosen, and withdrawn books and books of other shelves are nobody's neighbors.
19. **Reading a book again** in the same session stores nothing and changes nothing: the line says when it was read first, and by whom.

### Nothing is lost

20. **When the network drops, the readings wait on the device.** Each reading gets a name of its own there, is kept in the browser's storage until the server answers it, and is sent in the order it was made. Its line says that it waits. The field goes on taking readings, and the screen says how many wait; they go by themselves when the connection is back, also after the page is reloaded, the browser closed, or the person signs in again. A reading that reached the server but whose answer was lost is sent again with the same name and stored once.
21. **Two people on the same range** may read in the same session at the same time, from opposite ends if they like: what one reads counts for both, a book both read counts once (item 19), and the order of each person's shelf is checked by itself. Opening a second session for an area is allowed, since a wing may be counted twice on purpose, but the list of open sessions stands above the form so that joining is the easy way. Nothing is locked.
22. The screen shows how many books were read and how many need attention, and the last 50 lines, also when the session is opened again on another device.
23. Without scripts, the field is an ordinary form: each reading loads the page again with its line on top. Readings do not wait for a lost network then.
24. **"End the session"** closes it for new readings; one that still waits on some device is refused with the reason and stays there, to be read in another session. What was marked as seen stays marked.

### What is missing and what needs attention

27. **"Missing"** (`/equipe/acervo/inventario/estante/{id}/faltantes`) lists the books the session expects (its area and filters, item 4) that nobody read in it, in shelf order: the ones without a call number, or whose call number does not read by the order, come last. Each line gives the barcode, or that there is none, the title, the call number, the day the book was last seen, and what the record already says about its absence: on loan, set aside for a hold, or the name of its status. A book on loan says so and never to whom. The list opens at any moment, also while people read, and again after the session ended, when it is computed from the collection as it is then.
28. **"Needs attention"** (`…/atencao`) lists the readings of the session with something to solve, in the order they were read, with who read each one and when. It is what the answers said then: solving a case does not erase its line.
29. Both lists show the total, 100 lines a page, and a file with every line (CSV, as in item 12). The title leads to the Item; a book on loan leads to the checkin at the desk with its barcode typed in, for who may operate it.
30. The form of a new session comes with "leave out items on loan" and "leave out items waiting for a hold" marked, because neither is on the shelf.
31. **A sound for attention**, off until the person turns it on, and remembered on the device: a low tone when a line needs attention, so that the eyes stay on the shelf. What it says is always written too.

### Records

25. A session and its readings are kept in the database (`inventory_sessions`, `inventory_readings`): what it counts, who opened and ended it, and for each reading the barcode, the Item, who read it and when, and what the answer was. A deleted Item leaves its reading, by the barcode. The reading keeps the Item's number, so an Item restored from the bin is still one that was read. There is no patron in it. The commands are `inventory.open_session`, `inventory.read` and `inventory.close_session`; each reading is in the History of its Item.
26. Koha has no live mode: `tools/inventory.pl` compares a file or a box of barcodes with the expected Items once the reading is over. Its order check looks at both neighbors, which needs the next reading; at the shelf the comparison is with the book just read.
