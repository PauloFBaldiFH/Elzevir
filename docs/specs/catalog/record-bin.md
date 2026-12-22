# Deleting records, the bin and restoring (v0)

> Status: v0, evolution roadmap item `W3-02`. Governed by [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md). Basis: [item batches](item-batches.md) (items 22 to 33), [moving](moving.md) (items 14 to 21), [complete BIBFRAME](complete-bibframe.md), the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md), §7.4. Criterion: **deleting and restoring an Instance gives back the same public identifier, the same linked authorities and the same place in the family.**

## 1. The image

1. **What it is.** When a Hub, a Work, an Instance or an Item is deleted, the store keeps its **image**: the whole state of the entity in the terms of the model, as JSON with the number of its format (`elzevir_app::entity_image`, format 1). It is not a copy of rows, so a later migration that moves a column does not break the images already kept. A build that meets a format newer than its own refuses to read it and changes nothing.
2. **What it holds.**

    | Entity | In its image |
    |---|---|
    | Hub | Title, classes and statements, places in saved lists |
    | Work | Title, classification, summary, audience, languages, contributions (agent, role, links), subjects (with their links), relations to other Works, its Hub, classes and statements, places in saved lists |
    | Instance | Its Work, title, edition, imprint, extent, series, the OPAC flag, identifiers, notes with who may see them, classes and statements, the keys that match it in an import, its origins and source rows (with the import they came from), the covers and the outside cover address, the source record and the original record, places in library and patron lists, the purchase suggestions it answers |
    | Item | Its Instance, barcode, accession number, places, policy, call number, copy number, statuses and their dates, prices, acquisition date, last seen, serial numbering, classes and statements, origins, the serial issue and the order line it came from, the label batches it is in |

    Every one also keeps its number and its version. What the store computes from these (the sorting key, the control number, the links between hosts and parts) is computed again on the way back.
3. **References.** An authority is named by its number, its class and its heading; a branch, a policy, a shelving place, a collection, a list, an issue and a line by number and by what tells them apart from a later one with the same number. The cover's pictures, the source record and the original record are bytes: they are kept beside the image, in `deleted_instance_files`, and the image describes them.
4. **No patron data.** An image never holds the data of a patron. A place in a patron's list is the number of the list and the date; who added it is not kept, and comes back empty. Loans and holds are not in an image: an Item on loan or with holds is not deleted ([item batches](item-batches.md), item 23), and the cancelled holds of a record are in the ended holds.
5. **Nothing is left out in silence.** A test reads the schema and fails when a table that refers to a Hub, Work, Instance or Item has no declared destination: in the image, computed again, a reason to keep the entity, or history that keeps the number. Another writes an entity with every column of those tables filled and every property of the ontology, deletes it, restores it, and compares the tables row by row. A column added later fails it until the image holds it.

## 2. The bin

6. **Where it goes.** A deleted entity leaves the live tables. Its image goes to `deleted_hubs`, `deleted_works`, `deleted_instances` or `deleted_items`, with its title, when it went, who deleted it, and the `audit_log` entry of the command. The columns these tables had stay, because reports and histories read titles and barcodes there. `deleted_instances` also keeps the record as MARCXML, as before, and whether it was hidden from the OPAC.
7. **One deletion.** Everything one command deleted is one deletion: the Items of a record, the Instance, its Work and its Hub have the same `audit_log` number.
8. **Every way out goes through the bin.** The deletion of Items from a list or the grid, of the records it leaves without Items, of a serial issue's Items, of a cancelled or undone order line's record and Items, and the Work and Hub that a move empties ([moving](moving.md), item 15). A Hub turned into a series ([series](series.md), §3) leaves only its number, because its Works left it on purpose.
9. **Numbers are never given again**, for the four entities: a new one gets a number above every live and every deleted one.
10. **Records deleted before this item** have no image. They stay listed as "description only" (item 21).

## 3. Restoring

11. **The command.** `catalog.restore` takes the entity and, for an Instance, which Items come with it: the ones that went in the same deletion (the default), none, or chosen ones, as Koha's restore page lets staff choose. In one transaction it writes the entity back under the **same number**, with its version one above the image's, so that no page or form read before the deletion passes for the current one, and takes it out of the bin.
12. **What comes along.** An Instance brings back its Work, and the Work its Hub, when they are in the bin. An Item needs its Instance in the catalog: with the Instance in the bin, the refusal says so and names it.
13. **What no longer fits is not guessed, and is listed** in the answer:

    | Since the deletion | What happens |
    |---|---|
    | The barcode was given to another Item | The Item comes back without a barcode |
    | An authority was merged into another | The one that stayed is linked |
    | An authority was deleted for being unused | One with the same class, heading and source is linked, created if there is none; its variant forms do not come back |
    | The Hub became a series | The Work comes back without a Hub |
    | A related Work, or an entity a statement names, is gone; a class or property left the ontology | That relation, statement or class is left out |
    | A shelving place or a collection was deleted | The Item takes the one with the same name in its branch, if there is one now, else comes back without it |
    | The branch or the policy of an Item was deleted | The Item takes the one with the same name, if there is one now; else it stays in the bin, and the record comes back without it |
    | A list, a label batch, a suggestion, a serial issue or an order line is gone, or another entity has the external number | That link is left out |

    A number is trusted only while it still names the same thing: a registry row or an authority deleted since may have given its number to another.
13a. **An image older than the linking entries.** One made before Elzevir read `760` to `787` as relations ([linking entries](linking-entries.md), item 11) does not hold them. The Instance reads them from its own source record as it comes back, so its MARC export does not lose the fields. An image made since keeps what the catalog said, removed relations included.
14. **Holds cancelled by the deletion stay cancelled**, because their patrons may have been told. An order line that kept the number of the deleted record points to it again, and an Item goes back to its order line while the line has fewer Items than the copies it orders: a line received again since has others in their place.
15. **Search and harvest.** The Instance is indexed again by the writer's effect. Its OAI-PMH date is that of the return.
16. **Refusals.** Not in the bin (never deleted, already restored by someone else, or purged); description only, for now (item 21); an image written by a newer version; an Item whose Instance is not in the catalog; an Item whose branch or policy is gone. A refusal writes nothing.
17. **Permission.** "Delete records" for a Hub, a Work or an Instance, and "Delete Items" for an Item alone: whoever may delete may restore, whoever deleted it (ADR 0026, choice 2). Koha has a permission of its own, `editcatalogue.records_restore`; here undoing one's own mistake never waits for someone else.
18. **History.** The command is in the History of every entity it brought back, as "Restored from the bin"; an Item that came back alone shows as "Item restored from the bin" in its own History and in its record's. The Items a record lost stay named there after they return.

## 4. What the next slices bring

19. **Slice 2** is section 5: deleting a block, with the preview of what stands in the way and of what goes along (ADR 0026, decision 5). Its second part, items 32 to 34, deletes a selection of families.
20. **Slice 3** is section 6: the "Bin" screen in the Catalog hub, restoring from it one block or a whole deletion; its second part is section 7, deleting for good. Its third part is section 8, how long the bin keeps, a choice of the library; the purge of what is past the period, by a person or, when the library asks for it, by itself, comes after it.
21. **The fourth part of slice 3** restores the records of item 10: an Instance from its MARCXML, an Item from the columns of `deleted_items`, saying what was not kept. Until then the screen lists them and says that only the description was kept.
22. **Slice 4:** the public addresses of ADR 0026, decision 7 (410, OAI-PMH `deleted`, SRU and Z39.50). Until then a deleted record answers 404, as today.

## 5. Deleting a block

23. **The command.** `catalog.delete_block` deletes a Hub, a Work or an Instance with everything under it: a Hub with its Works, a Work with its Instances, an Instance with its Items. It is one transaction and one deletion (item 7), and it is whole or nothing: one obstacle keeps the whole block. Deleting only some Items stays with [item batches](item-batches.md).
24. **What stands in the way** is read by the same function in the preview and in the writer, in this order, for each block:

    | Block | Obstacle | Where it is solved |
    |---|---|---|
    | Item | The reasons of [item batches](item-batches.md), item 23: on loan, fills a hold, has holds, linked, the last Item for a hold, in transit | The Item's circulation page; the transfers for one in transit; the block that names it |
    | Instance | The reasons of [item batches](item-batches.md), item 31: subscription, host or part, deposit, linked, order | The subscription, the other record, the deposit, the block that names it, the order line |
    | Work | Another Work relates to it, or another block names it | That block |
    | Hub | Another block names it | That block |

    A link between two blocks that both go is no obstacle: a translation and its original leave together when their Hub does. "The last Item for a hold" is said once for each record, because all its Items go: a hold is cancelled only when the record has no Item that could still fill it.
25. **What goes along.** The preview counts the Works, Instances and Items that go, the holds the deletion cancels (only a record without Items has them, item 24), and the places in lists of the library, of patrons and of the catalog. A place in a list comes back with the block (item 2); a cancelled hold does not (item 14). It says so.
26. **The blocks left empty above.** When the Instance is the last of its Work, the person says what becomes of the Work, and of its Hub when that Work is the last of the Hub: they stay, the Work goes, or both go. The same for a Hub when a Work is deleted. No answer is chosen beforehand, and one that an outside link prevents (item 24) is disabled with the reason. A block that stays shows as today, without Instances or without Works, and can be deleted later by its own button.
27. **What was read is what goes.** The command carries the version of every Hub, Work and Instance the preview read, whether Items go, and the answer of item 26. The writer refuses, changing nothing, when the block no longer exists (someone else deleted it), and when any of these differs: a version, a block more or less, or a block above that is now empty and was not asked about. The dialog then reads the preview again and says why. An Item added, moved or deleted since counts, because it raises the version of its Instance.
28. **Limit.** At most 1,000 blocks and Items in one deletion, as in a list of Items. Above it the preview says the count and the limit, and asks to delete the Works one at a time.
29. **Permission.** "Delete records", and "Delete Items" too when Items go. The button shows only with the first. Without the second, the preview of a block with Items says which permission is missing, and does not offer to delete.
30. **The screen.** "Delete…" in the top bar of the Hub, Work and Instance blocks opens the dialog of item 25. With obstacles it lists them, the first 20 with the total, each with its link, and offers no deletion. After the deletion the same dialog says what went to the bin and what stayed, and closing it reads the listing again. The focus starts on Cancel: a deletion is never confirmed by the `Enter` that opened it. On a button or a link of a block, `Enter` is that button's, and focuses the column only on the block itself.
31. **History.** The deletion is in the History of everything that went, for when it comes back, and of the Work or Hub that stayed above it, as "Deleted: Instance 12" (or Work, or Hub).
32. **Deleting a selection.** "Delete…" in the selection bar ([batch](batch.md), item 3) shows only with "Delete records". Its dialog reads the preview of every selected family (item 24) and says how many go, what goes with them (item 25), and which stay: the first 20 with the total, each with its first obstacle, how many more it has, and the link where it is solved. A family over the limit of item 28, or with Items for whom may not delete Items, stays too, with that reason.
33. **One family, one deletion.** Confirming, by a button that names the count, sends one `catalog.delete_block` for each family that goes: whole or nothing for each, as Koha's batch does for each record, never for the selection. Each family is a deletion of its own (item 7), so each is restored on its own, and the desk's writes go between them. What changed since the preview stays (item 27). When the catalog stops answering, the rest is not tried, and the dialog says how many are left.
34. **After it,** the dialog says how many went and which stayed, with the reason. Those that went leave the selection; those that stayed remain in it, to be solved and tried again. A family kept only because another of the selection names it stays the first time, and goes the second.

## 6. The "Bin" screen

35. **The screen.** `/equipe/acervo/lixeira`, "Bin", is in the Catalog hub for whoever may delete records or Items. It lists the **deletions** (item 7) that still have something in the bin, the newest first, 50 a page with the total: the title of what went, how many more like it, how many Hubs, Works, Instances and Items are still there, when, and who deleted it. What went before the bin kept images (item 10) has no deletion to belong to, and each is a line of its own, marked "description only". The search takes words of a title, a barcode, an accession number, or the number of a block; it ignores accents and case. Two dates limit it to what was deleted between them, as on Koha's page. A deletion shows when anything in it is found.
36. **Restoring a deletion.** `catalog.restore_deletion` brings back everything of a deletion that is still in the bin, from the Hubs to the Items, each as item 11 says, in one transaction. The links between two blocks that both come back come back with them: they are written after every block is in the catalog. Restoring one block alone leaves out what names a block still in the bin (item 13), and restoring the rest later does not put it back; so the page of a deletion offers the whole first, and says it.
37. **What keeps an Item.** An Item whose record went in another deletion, or whose branch or policy is gone (item 13), stays in the bin and is listed; the rest comes back. Anything else that refuses (item 16) refuses the whole: a deletion is not left half restored by an image that cannot be read.
38. **The page of a deletion** shows its blocks as the family they were, each Item with its barcode, and offers: the whole deletion; a Hub, a Work or an Instance alone; and, for an Instance, which of its Items come with it, all chosen at first, as Koha's page lets staff choose. An Item whose record is in the catalog is restored by itself. A block that came back, or was purged, is not there any more.
39. **Permission** is that of item 17, for each button: "Delete records" for a deletion that took a Hub, a Work or an Instance, and "Delete Items" for one of Items only. Without it the button is not offered, and the page says which permission is missing. The command says which of the two it is, and the writer refuses one that says "only Items" of a deletion that took more.
40. **The answer** says what came back, each block with its link to the catalog, and lists what no longer fits (item 13), in words. With nothing left of the deletion, because someone else restored it first, it says so, and changes nothing.
41. **History.** Restoring a deletion is in the History of everything that came back, and of the records that got Items back, as "Everything deleted together restored from the bin".

## 7. Deleting for good

42. **The command.** `catalog.purge_deletion` deletes for good what a deletion still has in the bin, whole, in one transaction: the images, the MARCXML of an Instance with the pictures and records kept beside it (item 3), and the statements of an Item. The line of each block stays, dated: its number, its title, the codes, the places and the prices of an Item, whether an Instance was hidden, and who deleted it and when. They are what the past loans, the ended holds, the order lines and the reports read of a deleted record, the number is never given again (item 9), and the public address keeps its answer (ADR 0026, decision 7). Nothing brings it back but a backup, and the screen says so before.
43. **What another deletion needs waits.** An Instance does not come back without its Work, nor an Item without its Instance (items 12 and 16), and a Work would come back without its Hub. While something of another deletion, still in the bin, needs a block of this one, the command refuses the whole and names each block, what needs it and its deletion: that one is restored, or goes for good, first. One deleted before the bin kept images (item 10) counts too, because its record can still take it back; until the fourth part of slice 3 it is only named. What was deleted later never needs what was deleted before it, so there is always one to begin with. The page and the writer read this with the same function.
44. **Permission.** `purge_bin`, "Delete for good what is in the bin", apart from deleting and restoring because it is the one that cannot be undone ([staff profiles](../operations/staff-profiles.md), item 43e). Koha has no permission for it: `cleanup_database.pl --deleted-catalog DAYS` does it on the server, for whoever may schedule jobs there. Whoever has it sees the bin.
45. **The screen.** The page of a deletion has "Delete for good…" for whoever may. It opens a page that says what goes, that nobody can bring it back, and what stays; the focus starts on Cancel. With something of item 43 it lists it instead, the first 20 with the total, each with the link to its deletion, and offers nothing to confirm. The answer says what went. When someone else restored it or deleted it for good meanwhile, it says that nothing of it is in the bin.
46. **History.** The command is in the History of every record of the catalog that its Items were of, as "Items deleted for good from the bin: FICT-01", and stays in `audit_log` for each block that went, by number.

## 8. How long the bin keeps

47. **The choice.** For how many days the bin keeps a deletion before listing it for review: 1 to 36,500, or for ever. It is `catalog.bin.bin_days` in the [choice registry](../operations/policy-choices.md), item 28, kept in `catalog_settings.bin_days` (0 is for ever, empty the default). The default is for ever, as in a new Koha, where nothing purges the deleted records until someone schedules the job. **Being past the period deletes nothing**: it only lists (ADR 0026, choice 1).
48. **The screen.** `/equipe/admin/lixeira`, "How long the bin keeps", in Administration for whoever has the catalog policy permission ([staff profiles](../operations/staff-profiles.md), item 43d): "for ever" or a number of days, the period in force with its source, and how many deletions are past it now. "Preview" says how many would be with what was typed, saving nothing and keeping what was typed. "Use the default" shows only when the library saved a period. What is not a whole number in the range is refused, saying the range. When someone saved the catalog settings meanwhile, nothing is saved and the page shows what is stored now.
49. **Last change, undo and History.** The screen says the last change, with who, when, what it was and what it became. "Undo" is a new command that writes the earlier value, over the version read. Every change is in the History of the catalog settings, as "Choice saved: ... 90 days".
50. **What is past.** A deletion is past when the day of the deletion is before today less the period, as Koha compares (`filter_by_last_update` with `days`: `<` the day so many days ago). The day is in UTC, as the bin shows and filters it. The Catalog page counts, under "Pending", the lines of the bin past the period, and opens the bin with only them; the bin says its period, the same count, and, for whoever may change it, where. Lines with only a description (item 10) count too, because the list shows them. With the period for ever, or nothing past it, there is no line. The period counts from each deletion, so shortening it reaches what is already in the bin.
51. **What the period does not touch.** Restoring, and deleting for good one deletion, do not depend on it: a deletion past the period can still be restored, and one within it can go for good.

## 9. Source in Koha

- `Koha::Old::Biblio::restore` and `Koha::Old::Item::restore` (26.05): the rows go back from the deleted tables to the live ones under the same number, all the Items, some or none, skipping those of a library the person may not edit; the record is indexed again and the action logged. An Item whose record is not there is refused.
- The record page (`cat-toolbar.inc`, `confirm_deletion` in `catalog.js`) refuses to delete a record with Items or subscriptions, and asks for confirmation with the count of its orders or holds. `Koha::BackgroundJob::BatchDeleteBiblio` deletes Items and record together, whole or nothing for each record: it refuses when an Item is on loan, and cancels every hold and order line. Here the Items go with the record as in the batch, but a hold an Item could still fill keeps the record, as `Koha::Item::safe_to_delete` does for the last Item, and so does an order line still waiting ([item batches](item-batches.md), item 31).
- `tools/restore-records.pl` ("Restore deleted records", 26.05, permission `editcatalogue.records_restore`) lists the deleted records and the deleted Items apart, by the dates of the deletion, and restores one record with all its Items, some or none, or one Item. Here the list is by deletion, so what went together comes back together, with the links between its parts.
- `C4::Biblio::DelBiblio` and `Koha::Item::move_to_deleted` are the deletion; `cleanup_database.pl --deleted-catalog DAYS` the purge: it deletes the rows of the deleted tables older than so many days, each table on its own, so an Item can outlast its record there, and what named them loses the title.
- Koha restores the MARC, the Items' columns and nothing else: lists, covers (`cover_images` go with the record) and orders are lost. Skipping the Items of branches a person may not edit comes with the reach of [staff profiles](../operations/staff-profiles.md), item 42.

## 10. Parity

`livre`: not a parity area. The cancellation of holds is unchanged and stays as recorded on the oracle ([item batches](item-batches.md), item 39).

## 11. Out of scope

- The bins of authorities, patrons and acquisitions.
- The rows of Koha's `deletedbiblio` and `deleteditems`: they are the history of another system and do not come in the switch; the report for the library counts them (`W3-01`).
- Undoing the last change of a block (`W3-03`) and merging (`W3-04`), which use the same image.

Tests: `crates/elzevir-store/tests/record_bin/`, `crates/elzevir-app/src/entity_image.rs`, `crates/elzevir-web/tests/staff_catalog/deleting_blocks.rs`, `crates/elzevir-web/src/block_deletion.rs`, `crates/elzevir-domain/src/bin_period.rs`, `crates/elzevir/tests/item_history/bin_period.rs`, `e2e/catalog-delete-block.mjs`.
