# Moving an Item to another Instance (v0)

> Status: v0, catalog UX review PR 6a (Paulo approved the nine-PR plan on 2026-12-04). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §7 and §9, [items](items.md), [holds](../circulation/holds.md), and the [MARC21 mapping](marc21-mapping.md) §1.5. Koha: `Koha::Item::move_to_biblio` (`cataloguing/moveitem.pl`, "Attach item").

An Item catalogued on the wrong record is moved to the right Instance, with its id, barcode, circulation history and holds. PR 6b moves an Instance to another Work, and PR 6c unlinks an authority from a Work.

## 1. Behavior

### Command

1. `catalog.move_item` (`CatalogCommand::MoveItem`) takes the Item, the Item's `row_version` as the screen read it, and the destination Instance. In one transaction it sets the Item's Instance, increases the Item's `row_version`, and moves the Item's holds.
2. **Holds follow the Item**, as in Koha: every current hold that names the Item (an item-level hold, or a record-level hold already waiting for it or in transit with it) gets the destination Instance. Record-level holds that do not name the Item stay on the source Instance. Ended holds (`ended_holds`, Koha's `old_reserves`) keep the Instance they had, since they record the past. Loans, returned loans, fines, transfers and inventory readings link to the Item alone and do not change.
3. Both Instances get a new `row_version` and are reindexed, so their availability, item counts and barcodes in search follow the Item.
4. The audit log records the command, and the history of the Item and of both Instances shows "Item moved".

### Refusals (nothing is written)

5. Unknown Item: `CatalogRefusal::UnknownItem`.
6. Unknown destination: `CatalogRefusal::UnknownInstance`.
7. The Item already belongs to the destination: `CatalogRefusal::ItemAlreadyThere` (Koha returns without doing anything; Elzevir says so).
8. The Item changed after the screen read it: `CatalogRefusal::Stale` with both versions.

### MARC

9. The source record exports without the Item's `952`, and the destination record exports it as a new `952` built from the Item's fields (§1.5, item 4). Subfields only Koha maintains (`$9`, `$6`) of the original field stay with the source record's history, not with the new field.

## 2. Screen

10. **Dragging.** For cataloguers, an Item pill on the canvas can be dragged onto any Instance block on the page (in the same family or another open one). While dragging, Instance blocks that can take it are outlined, and the source Instance is not. Dropping opens the move dialog. A drop anywhere else does nothing.
11. **Keyboard and other records.** Each Item pill has a "Move to…" icon button (shown while the pill is hovered or focused, and always on touch screens). It opens the move dialog with a field for the destination. The server resolves it to one Instance: `bf:Instance/{id}` names the Instance; otherwise the search field's own rule applies (a barcode of any Item, then an ISBN, [barcode scan](barcode-scan.md) item 4); otherwise digits alone are a record number. An entry that names no stored Instance is shown in the dialog without closing it.
12. **The move dialog** (`<dialog>`, the screen's only kind of dialog, §7.2) shows the Item (barcode and call number), the source and destination Instances (title, publication and record number), and what moves with it: its holds, by count. "Move" sends the command; "Cancel" or `Esc` closes it; it is disabled while there is no destination or the Item already belongs to it. After a move the page reloads, and the open family stays open (its `#f-` fragment), showing the Item under its new Instance. On a phone the dialog sits at the bottom of the screen.
13. A refusal is shown in the dialog in words (stale: "changed by someone else, reload"). Readers without the cataloguing permission see no drag handle and no "Move to…" button, and the route answers 403.

## 3. Out of scope

- Moving an Instance to another Work, and unlinking an authority: PRs 6b and 6c.
- Merging two Instances or Works with quarantine (§7.2 to §7.4 of the interaction spec): a later item.
- Moving several Items at once: the batch screen ([batch](batch.md)) is the place for it.
- Acquisition orders and tracked links, which Koha also moves: Elzevir has neither yet.
