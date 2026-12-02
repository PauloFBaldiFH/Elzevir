# Inventory by barcode scanning

> Status: task 5.5 complete, parts a (model and command) and b (screen and CSV). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.5).

## 1. Behavior

1. Each item stores the date it was last seen during an inventory scan (`items.last_seen`, migration 67). The field is empty until the first scan.
2. **Scanned codes.** The scan text is split into codes by spaces, line breaks, commas, or semicolons. Codes containing control characters, codes longer than an item code (64 characters), and duplicates (case-insensitive) are excluded and counted separately. Codes stay in scan order. A scan has at most 20,000 codes. Anything above that is rejected.
3. **Area counted.** The area combines the supplied criteria, each optional: branch (the item's home or current branch), location, collection, and call number range. The range compares using Koha's Dewey sort key (item 9). With only the start number, it extends to that number followed by `Z`, which captures all numbers starting with it (`869` captures `869.1` and `869.93`).
4. **Expected on shelf.** Of the items in the area, the expected list includes items that pass the selected filters: unseen since a given date (or never seen), excluding checked-out items, and excluding items set aside for a hold.
5. **Scanning.** Each scanned code finds the item case-insensitively. If the item is found and not withdrawn, `last_seen` is set to the scan date and the item stops being lost (the item version increases only if it was lost, and the OPAC record is rebuilt). A withdrawn item is not marked. A checked-out item is marked but stays checked out. Check-in takes place at the desk.
6. **Report.** First, in scan order, codes with issues:
   - code not assigned to any item;
   - withdrawn item;
   - checked-out item (reported only as checked out, even if it is out of place or was lost);
   - item outside the area (item 3), meaning "out of place";
   - item that was lost and has been found;
   - if order checking was requested, an item with a key lower than the preceding scanned item's or higher than the next scanned item's (withdrawn items do not count as neighbors).
   Then, if comparison was requested, expected items (item 4) that were not scanned, in shelf order: "not scanned" or "no barcode" for items without barcodes. Each row gives the item, code, title, and call number.
7. With no scanned codes and no comparison, the command is rejected. With only comparison, it returns the expected unscanned items without marking anything.
8. The command is `catalog.inventory`, requires cataloging permission, and is written in full to `audit_log`, including scanned codes.
9. **Dewey sort key.** Uppercase. Replace `/` with a space. A letter prefix becomes a component of its own. Components are separated by periods and spaces. The first digit group stays as it is, and a second group immediately following it is padded with trailing zeros to 15 digits. With only one group, append `_000000000000000`. Join components with `_` and remove anything other than letters, digits, and `_`. In comparisons, `_` sorts below any letter or digit, as in Koha's database collation.

### Screen

10. **Inventory** at `/equipe/acervo/inventario` requires cataloging permission and is listed in the staff bar's tools. The form has the area (branch, with the option to use current instead of home branch; location and collection, each with its branch name; call number range), the filters for expected items (unseen since, excluding checked-out items, excluding items set aside for a hold), the scan date (today by default), the code box, and the options to compare (checked by default) and check order.
11. Submitting runs the scan (items 2 to 7) and shows a summary above the form (scanned, marked as seen, expected), exclusions while reading the text (duplicates, overlong codes, nonprinting characters), and the issues table with code, title, call number, and issues in full. The form keeps the area and options and clears the code box, ready for the next shelf. A rejected request (no codes and no comparison, too many codes, invalid date) returns to the form with the message and the entered values (422).
12. The "Scan and download report (CSV)" button runs the same scan and returns `inventario.csv` (UTF-8, comma-separated, CRLF-terminated lines) with a header in the page language. A cell with a comma, quote, or line break is enclosed in quotes. A cell starting with `=`, `+`, `-`, or `@` gets a leading `'` so spreadsheets do not interpret it as a formula.
13. The text box accepts at most 1,300,000 characters (20,000 codes of 64 characters and a separator). Anything longer is rejected without being read.

## 2. Origin in Koha

- `tools/inventory.pl` (scan, marking `datelastseen`, lost item found, issues `wrongplace`, `checkedout`, `out_of_order`, `not_scanned`, `no_barcode`) and `C4::Items::GetItemsForInventory` (area and filters).
- `C4::ClassSortRoutine::Dewey::get_class_sort_key` and `t/ClassSortRoutine_Dewey.t`.

## 3. Parity

`livre` (inventory is outside the required parity areas), with the same sort key as Koha. Evidence: unit tests in `elzevir-domain::inventory` (cases from `t/ClassSortRoutine_Dewey.t`, range, issues for each scanned item, unscanned items) and in `elzevir-app::inventory` (splitting codes), and `crates/elzevir-store/tests/inventory.rs` with the Koha sample catalog (out of order, lost item found, out of place, withdrawn, unknown code, not scanned, no barcode, marking as seen, "unseen since" filter, rejection without codes). Screen coverage is in `crates/elzevir/tests/patrons.rs` (permission, link in the bar, rejection, summary, duplicates, unknown code, CSV, and marking as seen) and the unit test for CSV cells.

## 4. Edge cases

1. Scanning the same code twice: scanned once and counted as a duplicate.
2. Lowercase code for an item registered in uppercase: found.
3. Scanning a withdrawn item: unmarked and excluded from "not scanned."

## 5. Deviations

- Koha checks in a checked-out item scanned in inventory (unless `dont_checkin` is set). Elzevir only reports it so check-in goes through the desk, with fine and hold handling.
- Koha scans a duplicate code twice and includes scanned withdrawn items under "not scanned." Elzevir scans the code once and omits the withdrawn item from that list.
- Koha stores the date and time in `datelastseen` and also changes it on checkout and check-in. Elzevir stores the date of the inventory scan.
- Koha accepts a file of codes. Here, the file contents are pasted into the box or read directly with a barcode scanner.
- Koha's filters by status (`notforloan`, `itemlost`, `withdrawn`, `damaged`) and item type are excluded. The area and the filters in item 4 suffice for shelf counts.
