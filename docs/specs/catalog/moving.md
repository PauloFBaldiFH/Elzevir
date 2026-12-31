# Moving Items and Instances (v0)

> Status: v0, catalog UX review PR 6a (Paulo approved the nine-PR plan on 2026-12-04). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §7 and §9, [items](items.md), [holds](../circulation/holds.md), and the [MARC21 mapping](marc21-mapping.md) §1.5. Koha: `Koha::Item::move_to_biblio` (`cataloguing/moveitem.pl`, "Attach item").

An Item catalogued on the wrong record is moved to the right Instance, with its id, barcode, circulation history and holds (§1 to §3, PR 6a). An Instance catalogued under the wrong Work is moved to the right Work, with its Items (§4 to §6, PR 6b). PR 6c unlinks an authority from a Work ([authorities](authorities.md), items 17 to 27).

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
11. **Keyboard and other records.** Each Item pill has a "Move to…" icon button (shown while the pill is hovered or focused, and always on touch screens). It opens the move dialog with a field for the destination. The server resolves it to one Instance: `bf:Instance/{id}` names the Instance; otherwise the search field's own rule applies (a barcode of any Item, then an ISBN, [barcode scan](barcode-scan.md) item 4); otherwise digits alone are a record number. Any other text is searched as the catalog's search field searches it (title, agent, subject, any word of the record), and the dialog lists up to eight Instances found, each with its title, main agent, date and record number; one click on a line chooses it. Nobody has to know a record number: the field says "title or author". Text written as `bf:Instance/…` names one record or none and is not searched. An entry that names nothing and finds nothing is shown in the dialog without closing it.
12. **The move dialog** (`<dialog>`, the screen's only kind of dialog, §7.2) shows the Item (barcode and call number), the source and destination Instances (title, publication and record number), and what moves with it: its holds, by count. "Move" sends the command; "Cancel" or `Esc` closes it; it is disabled while there is no destination or the Item already belongs to it. After a move the page reloads, and the open family stays open (its `#f-` fragment), showing the Item under its new Instance. On a phone the dialog sits at the bottom of the screen.
13. A refusal is shown in the dialog in words (stale: "changed by someone else, reload"). Readers without the cataloguing permission see no drag handle and no "Move to…" button, and the route answers 403.

## 3. Out of scope

- Unlinking an authority: [authorities](authorities.md), items 17 to 27.
- Merging two Instances or Works with quarantine (§7.2 to §7.4 of the interaction spec): a later item.
- Moving several Items at once: the batch screen ([batch](batch.md)) is the place for it.
- Acquisition orders and tracked links, which Koha also moves: Elzevir has neither yet.

## 4. Moving an Instance to another Work

Koha has no Work: a biblio is one record, and "the same book under another author" is fixed by editing that record. In BIBFRAME the Instance `bf:instanceOf` its Work, so a wrong Work is fixed by pointing the Instance to the right one, not by editing the Work every other Instance shares.

### Command

14. `catalog.move_instance` (`CatalogCommand::MoveInstance`) takes the Instance, the Instance's `row_version` as the screen read it, the destination Work, and what to do with the source Work if the move leaves it without Instances (`Keep` or `Remove`). In one transaction it sets the Instance's Work and increases the Instance's `row_version`. The Instance keeps its id, its description, its source record, its Items and its holds: holds are on the Instance and Items, which do not change.
15. **The source Work emptied.** When the moved Instance was the Work's last one:
    - `Keep` leaves the Work as it is, a family with no Instance. The canvas still shows it, as a Work block that says it has no Instance, offers "+ Instance" and takes a dropped Instance.
    - `Remove` deletes the Work in the same transaction: its languages, contributions, subjects, the relations it makes to other Works, its statements and classes, and its place in saved lists. Its authorities stay, since they are shared (bibliographic-model.md, items 5 and 6). When the Work was the last Work of its Hub, the Hub is deleted too, with its statements, classes and place in saved lists. Both go to the bin, from which they can be restored ([record bin](record-bin.md), item 8).
    - When the source Work still has Instances (someone added one after the dialog read it), `Remove` is ignored and the Work stays.
16. The moved Instance gets a new `row_version` and is reindexed, so search shows it under the destination Work's title, agents and subjects. The Works' own descriptions do not change, so their `row_version` stays.
17. The audit log records the command, and the history of the Instance and of both Works shows "Instance moved". A removed Work keeps its history in the log.

### Refusals (nothing is written)

18. Unknown Instance: `CatalogRefusal::UnknownInstance`. Unknown destination: `CatalogRefusal::UnknownWork`.
19. The Instance already belongs to the destination: `CatalogRefusal::InstanceAlreadyThere`.
20. The Instance changed after the screen read it: `CatalogRefusal::Stale` with both versions.
21. `Remove` for an emptied Work that another Work relates to (a `work_relations` row or a statement whose object is the Work): `CatalogRefusal::WorkStillRelated`, since deleting it would leave the other Work's relation pointing at nothing. The dialog does not offer `Remove` then.

### MARC

22. The Instance's record exports with the destination Work's main entry, uniform title, subjects and added entries (`1XX`, `130`/`240`, `6XX`, `7XX`), built from the model as every export is (§1.5). Its `245`, `250`, `264`, `300`, notes and `952` are the Instance's and do not change.

## 5. Screen

23. **Dragging.** For cataloguers, an Instance block can be dragged by its top bar onto any Work block on the page (in the same family or another open one). While dragging, Work blocks that can take it are outlined, and its own Work is not. Dropping opens the move dialog. A drop anywhere else does nothing.
24. **Keyboard and other records.** Each Instance block has a "Move to…" button in its top bar. It opens the move dialog with a field for the destination. The server resolves it to one Work: `bf:Work/{id}` names the Work; otherwise the field is read as in item 11 (a barcode, an ISBN, a record number), and the Work of the Instance it finds is the destination. Any other text is searched as in item 11, and the dialog lists up to eight Works of the Instances found, each once, in the order of its best Instance, with its title, main agent and Work number, leaving out the Instance's own Work; one click chooses it. An entry that names nothing and finds nothing is shown in the dialog without closing it.
25. **The move dialog** shows the Instance (title, publication and record number), the source and destination Works (title, main agent and Work number), and what moves with it: its Items, by count. When the Instance is its Work's last one, the dialog says so and asks "Remove the Work?" with "Yes" and "No", neither chosen: "Move" stays disabled until one is. When another Work relates to the source Work, "Yes" is disabled and the dialog says why. After a move the page reloads with the destination's family open.
26. A refusal is shown in the dialog in words. Readers without the cataloguing permission see no drag handle and no "Move to…" button, and the routes answer 403.
27. **"+ Instance" on a Work with no Instance.** A Work block with no Instance shows "No Instance yet" and a "+ Instance" button that opens the new Instance form for that Work (record-creation.md, item 1).

## 5a. Finding a Work with no Instance

The catalog's search has one document per Instance, so a Work with none is not in it. Such a Work comes from `Keep` (item 15), from the deletion of its last Instance ([record bin](record-bin.md)), or from a record brought from another catalog before the book arrives ([copy cataloging](copy-cataloging.md), item 27).

28. These Works have an index of their own, `index/lone_works`, with one document each: the title and the names of its contributors. It follows the effect outbox as the other indexes do ([search](search.md)). A Work enters it when it is left, or stored, without an Instance, and leaves it with its first Instance or when it is deleted. A new title or a corrected name is read again. An import that creates a Work together with its Instance writes nothing there.
29. **The staff search.** On the first page of a search by words, without filters, the listing says above the results which Works with no Instance match every word, by title, at most eight, and how many there are in all. Each one opens its family, where "+ Instance" is (item 27).
30. **The move dialogs.** The dialog of an Instance (item 24) lists these Works after those of the Instances found, inside the same limit of eight, so that an Instance can be moved to a Work brought before it.
31. **Creating and copying.** The warning of [record creation](record-creation.md), item 31, and the suggestions of [copy cataloging](copy-cataloging.md), item 26a, read them too: a Work with no Instance and the same title and main contributor is offered to receive the new Instance.
32. The OPAC does not show them: there is nothing to borrow or to read yet.

## 5b. Moving a Work into or out of a Hub

A Hub gathers the Works that are versions of one work: a translation, an edition with another text. An import or a merge of Hubs can put together Works that are not, and a merge of Hubs is undone whole or not at all. Here one Work leaves its Hub, or goes to another one, and nothing else moves. No Work changes Hub by itself.

### Command

33. `catalog.move_work` (`CatalogCommand::MoveWork`) takes the Work, its `row_version` as the screen read it, the destination, which is an existing Hub or none, and what to do with the Hub it leaves if the move empties it (`Keep` or `Remove`). In one transaction it sets the Work's Hub. The Work keeps its number, its description, its relations to other Works, its Instances with their Items and holds, and its place in reading lists.
34. **The Hub emptied.** When the Work was the Hub's last one, `Keep` leaves the Hub without Works and `Remove` sends it to [the bin](record-bin.md) in the same transaction. When the Hub still has other Works, `Remove` is ignored.
35. **Saved lists** name families: a Hub, or a Work in none. A Work that enters a Hub leaves its own places to it. A Hub that is removed leaves its places to the family where the Work is now. A Hub that keeps other Works keeps its places, and nothing is added for the Work that left.
36. The Work, both Hubs and the other Works of both get a new `row_version`, and their Instances are reindexed, because their pages show the other versions of the work.
37. The history of the Work and of both Hubs shows "Work moved to another Hub or out of one".
38. **Undoing.** The move is a save of the Work block ([undo](undo.md), item 2), so it is undone from the notice, with `Ctrl+Z`, or from the History, until the next save of that Work. The Work goes back to the Hub it had, which comes back from the bin if the move sent it there, or to none, with the places in lists it had. A Hub that was merged since is the one that stayed. One that was deleted for good is said in the answer, and the Work is left in none. A list that the destination Hub entered with the Work keeps it.

### Refusals (nothing is written)

39. Unknown Work or Hub: `UnknownWork`, `UnknownHub`. The Work is already where it would go: `WorkAlreadyThere`. The Work changed after the screen read it: `Stale`. The Work has the book of a partner library: `OfPartner`. `Remove` for a Hub that another block links to: `HubStillNamed`.

### MARC

40. The Hub is the uniform title (`130`/`240`) of the export, so the records of a Work that changed Hub export the title of the new one, or none. The rest of the record does not change.

### Screen

41. Each Work block has "Move to…" for cataloguers, with or without a Hub, and can be dragged by its top bar onto a Hub block. Dropping it, or `M` and the arrows, opens the dialog with that Hub chosen.
42. **The dialog** shows the Work, the Hub it is in and where it goes. "Take it out of the Hub" chooses none, when it is in one. The field finds a Hub by its number (`bf:Hub/{id}`) or by one of its Works, as item 24 finds a Work: at most eight, each once. When the words find Works but none of them is in a Hub, the dialog says so. When the Work is the last one of its Hub, the dialog asks what happens to the Hub, with no answer chosen, and "Move" waits for it. When another block links to the Hub, it can only stay, and the dialog says which block. After the move the page opens the family where the Work is.
43. A refusal is shown in the dialog in words. Readers without the cataloguing permission see no button and no drag handle, and the addresses answer 403.

Tests: `crates/elzevir-store/tests/record_bin/work_moves.rs`, `crates/elzevir-web/tests/staff_catalog/moving.rs`, `e2e/catalog-undo.mjs`.

## 6. Out of scope (6b)

- Moving several Instances at once.
- Merging two Works (§7.3 of the interaction spec): a later item.
- Moving several Works at once, and creating a Hub for two Works that are in none.
