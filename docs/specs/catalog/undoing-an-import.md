# Undoing an import

> Status: draft, item `W3-06` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: decisions 1, 9, 10 and 11 of [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md) (the image, undoing by parts, one batch component, slices), [changing many records at once](record-batches.md) (the register), [import](import.md), [matching](record-matching.md), [universal import](universal-import.md), [import recipe](import-recipe.md), [record bin](record-bin.md).

A library imports the wrong file, or the right file with the wrong rule, and has a thousand records it does not want. Today it deletes them one selection at a time, and what the import wrote over is lost. This item gives each import a number and lets the staff undo it whole by that number, except what the library already uses, which is listed with the reason.

- **PR 1:** every import of records opens a numbered batch and keeps what it did (items 1 to 14).
- **PR 2:** undoing by the number, with the measurement of 1,000 records.
- **PR 3:** the screen: the list of imports, what goes back and what does not (items 28 to 35).
- **PR 4:** how long it lasts, with the period of the bin (items 36 to 39).

## 1. Behavior

### The number

1. **The register is the one of every batch** (ADR 0026, decision 10): a row of `operation_batches` with the domain `imports`, who imported and when, how many records there were and how many entered or changed the catalog. Its row in `import_batches` says the way in, the name of the file when there is one, and the origin. An import asked on the command line by a number that is no staff account names nobody in the register; the audit log keeps that number.
2. **Which imports have a number:**

   | Way in | Number |
   |---|---|
   | A file prepared and confirmed on the Import page, or by `elzevir import confirm` | One for the file |
   | `elzevir import` with a file | One for the file |
   | A recipe ([import recipe](import-recipe.md)) | One for each file of the set it reads, through all its pages |
   | The records of a mixed import ([universal import](universal-import.md)) | One for the selection, through all its pages |
   | The switch from Koha | None: it is undone by the backup taken before it ([Koha cutover](../migration/koha-cutover.md)) |
   | A record copied from another library, read from photographs, or created with an order line | None: it is one record, deleted like any other |
   | Patrons, loans, holds and authorities imported on their own | None: they are not records |

3. **An import made before this item has no number** and is not undone this way. Nothing kept would say what it wrote over.
4. **An import that enters nothing leaves no batch.** Its number is not given again.
5. **An import that stopped midway** keeps its number and what it kept, so what had entered can be undone. The page of its result says the number then too. The page of a prepared file that stopped leads to it, and the file can be confirmed again once it is undone ([import](import.md), items 13 and 14).
6. The import itself does not change: the same records enter, match and are refused as before ([import](import.md), [matching](record-matching.md)). The number goes in the command of each record, so the audit log names it.

### What the import keeps

7. **By record of the file** that entered or found one: the Work, the Instance and each Item, saying which the import created and which it changed. The Instance is the part of ADR 0026, decision 9: it is undone or listed as one.
8. **Of what it created, only the number and the entry of the audit log that wrote it.** Later entries on the same block say whether someone worked on it since.
9. **Of what it changed, the image before and the image after**, in the format of the bin ([record bin](record-bin.md), items 1 to 5): the Work and the Instance whose description it replaced, and each Item it replaced. With the Instance go the records it had been read from, which a replacement also exchanges.
10. A record found and left as it was, with no Item added, keeps nothing: there is nothing to undo. A recipe also ties what it found to the key of its source; when that tie is all the import did, the tie is kept, so that undoing takes it away.
11. **What came along and is not of one record:** the Hubs, the authorities (names and subjects), the terms, and the shelving places and collections the import created, by number. They are shared, so each is decided at the end of the undoing: what another record uses by then stays.
12. **The same record twice in a file.** The second time it finds what the first created. What this import created stays marked as created, and of what it changed twice the first image before stays with the last image after.
13. A record deleted for good takes what the import kept of it, as it does with the batches ([record batches](record-batches.md), item 22).

### Speed

14. Keeping what an import did is part of the transaction of each record. The cost is measured against the import without it, in section 3.

### Undoing

15. **An import is undone whole, by its number.** What it created goes to the [bin](record-bin.md), with the refusals of deleting; what it wrote over is as it was, by the images it kept. Works also for an import that stopped midway: the undoing ends it first, and a program still writing it is refused from then on.
16. **The record of the file is the part** (ADR 0026, decision 9): its Instance, the Items the import brought, and what it wrote over with them. It goes back whole, or is left whole and listed with the reason.
17. **A record is left when it is no longer what the import made:**
    - it left the catalog, or was merged into another record;
    - someone changed it in the catalog after the import: its Work, its Instance or an Item the import brought. What the desk does with an Item (lending it, moving it between branches) is not such a change;
    - it has Items the import did not bring.
18. **A record is left when it is in use:** an Item on loan, on hold, in transit or named by another description ([batches of Items](item-batches.md), items 23 to 25), or a hold on the record. A deletion made by a person cancels the holds of a record; the undoing does not, because nobody looks at each record.
19. **What was written over goes back part by part,** as when a save is undone ([undoing a change](undo.md), items 8 to 12): the parts the import changed, in the Work, in the Instance and in the Items it replaced. When one of them changed since, the record is left. With the Instance go back the records it had been read from, and its keys, origins and numbers of then. A barcode another Item has by now, or a branch or policy that is gone, leaves the record too.
20. **A part and its host go together.** A record another one keeps (a subscription, an order, a deposit, a host or a part, a description that names it) is left, unless what keeps it is also of this import and goes too. When one of a set tied like this stays, the others it keeps stay.
21. **The ties of a recipe** to records that were already there (item 10) are taken back, with the rows of the source kept for them. A record they were all the import did is as before, and counts as undone.
22. **What came along** (item 11) is looked at when no record waits any more. A Hub without Works, an authority no Work names, a term, a shelving place or a collection nothing uses goes; one that another record uses, that has an authority record, or that someone renamed or merged, stays. The names of ontology terms and of concepts of the Library of Congress stay in the dictionaries the catalog looks them up in: they are no one's data.
23. **History.** Each record that went back says which import was undone and by whom. Restoring one from the bin gives it its headings again: one that went with the undoing is created again by its name, never taken for what has its number by then.

### Slices

24. The undoing runs in slices of 5 records, and of 100 headings, terms and places after them, each one transaction: the desk waits for a slice, never for the import. It goes from the last record written to the first, so that a Work two records of the file wrote over goes back through both.
25. An undoing that stopped midway keeps what it did. Asking again goes on from there, and looks only at what was not looked at yet.
26. **Permission:** the one that deletes records, because that is what it does. Importing asks for cataloging.
27. **Refused, with the reason:** a number that is no import, an import already undone, and one of which nothing is kept.

### The screen

28. **Imports of records** (`/equipe/acervo/importacoes`), reached from the hub of the catalog and from the Import page: every import with a number, the newest first, 50 to a page, with the total. Each line says the number, the way in with the name of the file and the origin, who imported and when, and how many records entered or changed.
29. The list says what is not in it: the switch from Koha, undone by the backup made before it, and the imports from before this item.
30. **The page of an import** says what it created, what it changed and how many records the file had, and leads to its undoing. The answer of the Import page leads there. One confirmed whole that has more to write says how far it went and where it goes on ([import-recipe.md](import-recipe.md), "Confirming everything at once", item 8a). After an undoing it says who asked for it and when, how many records were undone, and the ones that stayed: how many for each reason, and every one by name, 100 to a page.
31. **Nothing is undone without seeing what goes.** The page of the undoing says how many records go to the bin, how many go back to what they were, and which ones stay and why, by the same rules as the writer and with nothing written. It names the first 100 that stay. The button says how many records it undoes. Between the page and the button the catalog may change: each record is judged again when its turn comes, and what stayed is on the page of the import.
32. When no record can go, there is no button, and the page says so.
33. **A long undoing does not hold the browser.** The button waits 5 seconds. An undoing that takes longer goes on by itself, and the page of the import shows how far it is, read again every 3 seconds. A second click, or another person, is led to the one that goes on.
34. An undoing that stopped (the program was closed, the writer refused) is said on the page of the import, with how many records are still to be looked at, and the same button goes on from there (item 25).
35. **Permissions:** who catalogs sees the list and the pages; undoing needs the permission to delete records (item 26), and without it there is no button.

### How long it lasts

36. **The period of the bin** ([record bin](record-bin.md), items 47 to 56) holds for an import too (ADR 0026, decision 1), counted from the day it began, as it does for the changes of many records ([record batches](record-batches.md), items 47 to 50). Within it, or with the bin keeping for ever, nothing changes. Being past it deletes nothing by itself unless the library asked for that.
37. **Emptying an import**, `catalog.purge_import`, takes away the images and the source records it kept, up to 200 blocks in a transaction. From the first slice on it cannot be undone, and its page says since when. What stays is the number, what it created and changed, and what an undoing had left.
38. **Where.** The page that deletes for good what is past the period counts the imports with the changes of many records, says that they can no longer be undone afterwards, and leads to both lists. The daily purge does it when the library turned it on. The permission is the one to delete for good.
39. The page of an import that can still be undone says for how long the bin keeps, when it is not for ever.

## 2. In Koha

Koha stages each file in `import_batches` and `import_records`, keeps the record it wrote over in `marcxml_old`, and reverts the batch with `C4::ImportBatch::BatchRevertRecords` (`tools/manage-marc-import.pl`). It deletes the items the batch added and the record it created, and puts `marcxml_old` back over a replaced one, even when it was edited since. An item on loan is not deleted and its record stays, counted without being named. The differences here are to list what stays with the reason, and never to write over a later edit. Its `import_batches` do not come in the switch.

Undoing an import is outside the required parity.

## 3. Evidence

**PR 1 (N2).** `import_register` in `crates/elzevir-store/tests/matching.rs`: what a file of 200 records keeps, a description and Items written over, Items added, a record twice in a file, an import that enters nothing and one that stopped midway, and the refusal of a record for an import that is not going on. `import_recipe_write.rs` and `crates/elzevir/tests/staff_import/selection.rs`: one number through all the pages of a recipe and of a mixed import. `import_detection.rs`: the number in the answer of the command and on the page.

**Cost (item 14),** on a cloud machine with 4 cores, 2026-12-24, 20,000 records in an empty library, 10 runs each (`cargo bench -p elzevir --bench import`, filter `import/import`):

| | Mean | Records per second |
|---|---|---|
| Without a number | 14.05 s | 1,424 |
| Under a number | 15.74 s | 1,270 |

That is about 0.08 ms for each record, 12% of the writing itself, and less of a whole import, which also builds the index.

**PR 2 (N2).** `import_register/undoing.rs` in `crates/elzevir-store/tests/matching.rs` compares every row of every table before an import of 150 records and after its undoing, and covers the records left (on loan, on hold, edited, with other Items), the headings another record uses, a replacement given back, an undoing stopped midway, a part with its host, and a restoration from the bin. `import_recipe_write.rs`: the ties of a recipe. `crates/elzevir/tests/import_undone.rs`: 1,000 records imported and undone leave the counts of the database and of the index as before; with one Item on loan, 999 are undone and 1 is listed.

**The desk beside the undoing** of imports of 1,000 records, in a library with 5,200 records (`cargo bench -p elzevir --bench writer_queue`, filter `nothing else|undoing`; budget: p95 of a checkout under 50 ms):

| | p50 | p95 | p99 | The whole undoing |
|---|---|---|---|---|
| Nothing else, first run | 10.7 ms | 17.0 ms | 18.9 ms | |
| Slices of 10, first run | 32.0 ms | 50.5 ms | 65.1 ms | 3.4 s |
| Nothing else, second run | 11.8 ms | 20.2 ms | 25.8 ms | |
| **Slices of 5**, second run | 24.5 ms | 45.2 ms | 57.9 ms | 5.2 s |

Before the correction below, an undoing took 128 s and kept a checkout waiting 1.4 s: the deletion of any record read the whole table of statements twice. The index of what a statement names, and asking only for the first statements of a record, are for every deletion, not only for the undoing.

**PR 3 (N2).** `past_import_pages.rs` in `crates/elzevir/tests/item_history/`: the list, the page, a preview that writes nothing, the undoing from the button, the record that stays with its reason, and who may not delete records. `e2e/past-imports.mjs`: the same path by keyboard, with the focus of each page, in Chromium and Firefox.

**PR 4 (N2).** `bin_purge_run.rs`: the purge that runs by itself takes away what an import past the period kept, tells still what it did, and refuses its undoing with the reason. `batch_emptying` in `crates/elzevir-store/tests/` keeps proving the same loop for the changes of many records.
