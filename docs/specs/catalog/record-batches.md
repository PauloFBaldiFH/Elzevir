# Changing many records at once

> Status: draft, item `W3-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: decisions 9 to 11 of [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md) (undoing by parts, one batch component, slices), [changing many patrons](../circulation/patron-batches.md) (the batch component), [complete BIBFRAME](complete-bibframe.md), the measurement [T-MED-01](../../performance/t-med-01-writer-queue.md).

A library writes "Ed. Atica" in 500 records and wants "Ática"; a donation of 300 theses arrived without their genre; a subject was given to the wrong 40 books. Today each is an edit of one record, or a file prepared outside and imported again. This item lets the staff change one property in many records in one operation, see beforehand what will change, and undo the operation by its number.

- **PR 1:** the change as a command, in slices, with the measurement of 500 and 5,000 records (items 1 to 25).
- **PR 2:** the screen, with the choice of the records and the preview.
- **PR 3:** undoing by the number of the batch, and the list of batches.
- **PR 4:** templates of changes, and how long what is kept for the undoing lasts.

## 1. Behavior

### The batch

1. **The register is the one of every batch** (ADR 0026, decision 10): a row of `operation_batches` with the domain `records`, the change as it was asked, who asked and when, how many records it was asked for and how many changed. A merge of records has the same domain and rows of its own ([record merge](record-merge.md), item 13): a batch of this item is told by its row in `record_batches`, never by the domain alone.
2. **A batch changes one property of one kind of entity**, Works or Instances. Two changes are two batches, each with its preview and its reversal. Items have their own batch ([item batches](item-batches.md)).
3. **Slices** (ADR 0026, decision 11). A first command opens the batch and gives its number. The records then go to the writer in commands that name the batch, each one a transaction, sent one after the end of the other, so that the desk waits for one slice and not for the batch.
4. A batch takes at most 5,000 records, the size of a saved list ([batch actions](batch.md), item 17). A larger or an empty one is refused before anything is written.
5. **A batch that stopped midway** keeps the slices that ended. It can be undone, or asked again: a record that already has the change counts as already right.
6. The permission is the one to catalog (Koha asks for `tools.records_batchmod`).

### What can be changed

7. **The name is the property of the ontology**, never a MARC field. The publication is named by its parts, `provisionActivity.place`, `provisionActivity.agent` and `provisionActivity.date`, as the [quality rules](quality-rules.md) name them, and the subclasses of the entity by `type`. Every property the ontology gives the Work or the Instance is offered, with or without a field of its own, except those of item 8.
8. **Not offered**, because no two records have the same value: what identifies a record (`identifiedBy`), its cover (`coverArt`) and what ties the blocks of one family (`expressionOf`, `hasExpression`, `hasInstance`, `instanceOf`, `hasItem`). The host of an Instance (`relation`) has its own command, which checks each host ([parts and host](parts-and-host.md)).
9. **Whether the public sees the record** is offered too, for Instances: hide, or show again.

### The five actions

10. **Add** a value. A record that has it is already right. A property of one value (the summary, the edition statement) is only filled when it is empty; a record with another value is left out, with that reason.
11. **Remove** a value, wherever it is. A record without it is already right.
12. **Swap** one value for another, in its place. A contributor swapped keeps being the main entry, and a note keeps its visibility. A record that already had the new value keeps it once.
13. **Set**: the values become the ones given. With none, the property is cleared.
14. **Replace text** in whatever the property holds as text: the value itself, and inside a described resource its label, its texts and its addresses. Everywhere it appears, or only where it is the whole text. Capital letters count. A value left empty is removed.
15. **The title** takes only the replacing of text, since two records do not share a title by command. The other titles of the entity (variant, parallel) are values of the same property and change with it. A title that would be left empty leaves the record out, with that reason.
16. **Names and subjects** are added, removed, swapped and set, and never have their text replaced: correcting a heading is done once, in Authorities, for every record ([authorities](authorities.md)). A value chosen from Authorities keeps its link.
17. **The same rules as the form.** The value goes through the validation of the record form before the batch opens, and one that does not pass is refused with the form's message. In each record the result goes through the check of the description; a record where it does not fit is left out, with that reason. The writer uses the same functions as the form, so what follows from an edit follows from a batch.

### Each record

18. **The same function decides in the preview and in the writer**, so what one counts the other does.
19. **The version seen.** The command carries the version at which each record was read. When the record is at another one, someone changed it in the meantime: it is left as it is and listed as changed meanwhile. Two batches over the same records therefore never write over each other: the one that arrives second lists what the first had changed.
20. A record deleted in the meantime is listed as gone.
21. **What follows from the change.** The version of each Instance goes up and it is reindexed; for a Work, the version of the Work and those of all its Instances. The quality rules ([quality rules](quality-rules.md)) are read again for each. A title changed reindexes the parts that show it as their host.
22. **What is kept.** For each record changed, the image before and the image after, in the format of the bin ([record bin](record-bin.md), items 1 to 5), with only the property of the batch in it. For each record left out, the reason. A record deleted for good takes its rows with it.
23. **The History of each record** says "Changed in batch 12", with who and when.
24. **The audit log** has a line for the opening, with the change, and one for each slice, with the number of the batch and the records.
25. The button "Undo" of the last save ([undo](undo.md)) does not follow a batch: a batch is undone by its number. A save made before the batch can still be undone where the batch did not touch the same part.

### The screen (PR 2)

26. **Its own page**, `/equipe/acervo/registros/lote`, in the registry of staff screens, for whoever may catalog. The list of titles reaches it with the families selected ("Change a property"), from the bar of the selection, and with everything a search found or a saved list holds, from the strip above the list. The address says which: the heads selected, or the search or the list itself with `busca=1`. Opened with none, it says how to choose the records. A report that lists Works or Instances ([reports](../operations/reports.md#from-a-result-to-a-tool)) sends their numbers in a form that is posted to `/equipe/acervo/registros/lote/escolhidos`, because thousands of them do not fit in an address; it is the same page, and its steps carry them in the form.
27. **Which records.** The Works or the Instances of those families, as the property belongs to one or to the other. Of a search, only the Instances it found and their Works, and never a part of a family the search left out. Of a report of Instances, those Instances and their Works; of a report of Works, only the Works, and the page offers no property of the Instance, because nobody chose one. The page says how many there are. More than 5,000 are refused with the count, and nothing is cut in silence.
28. **What to change:** the property, with the names of the record form, in alphabetical order; then the action, of the five of items 10 to 14 that the property takes; then the value, in the field the record form has for it. "Shown to the public" is one of the choices, for Instances. Changing the property draws the fields again and keeps the records.
29. **The preview.** "See what changes" writes nothing. It says how many records change, how many are already right and how many are left out, by reason, and shows the first 50 that change, each with its title and what the property says before and after. `Enter` in a field asks for it, as `Ctrl+Enter` does, because it only counts; the focus goes to the preview, and typing again takes the preview away. The function is the one of the writer (item 18).
30. **The button** says the number of records, "Change 480 records". It sends the records with the versions the preview read. When what was asked no longer counts the same, because a record changed, came or went in the meantime, nothing is written, the answer is 409 and the preview is drawn again with the new count.
31. **The result** is a page of its own, `/equipe/acervo/registros/lote/{number}`: the number of the batch, who and when, what was asked, how many changed, how many were already right, and every record left out with its reason and a link to it. It reads the register, so it opens again later. A batch that stopped midway says so, and how many records it had not reached or were already right.
32. When no record would change, the preview says it and has no button.
33. A form left with something typed warns before it is lost. The button that asks for the preview is off until the page's script runs, so that an early `Enter` does not leave the page and lose what was typed.

### Undoing (PR 3)

34. **Undoing a batch**, `catalog.undo_batch`, gives each record it changed what the property said before. It goes in slices of 50, under the same number, and asks for the same permission. When no record is waiting, the batch says who undid it and when, and is not undone again. A batch that stopped midway can be undone, and from then on takes no more changes.
35. **Each record is a part** (ADR 0026, decision 9). It goes back when the property is still as the batch left it. A record where the property changed since stays as it is and is listed with that reason, and so does one that is no longer in the catalog. A change of another property, a loan or a return stands in nobody's way and is not touched. Of two batches over one property, the last is undone first.
36. **The whole property goes back**: the order of the values, the main entry, the visibility of a note, the word a title starts at. What no longer fits follows the undoing of a save ([undo](undo.md), item 12): an authority deleted since is created again with the heading it had; for one merged since, the one that stayed takes its place; a relation to a Work that is gone is left out. In the last two cases the record is listed, for someone to look at it.
37. **An undoing that stopped midway** is asked again and goes on: a record already looked at is not touched twice.
38. **The page of the undoing**, `/equipe/acervo/registros/lote/{number}/desfazer`, reached from the page of the batch, writes nothing. It says what the batch changed, how many records go back and which stay, with the reason, and its button says the number, "Undo in 480 records". The function is the one of the writer. When none can go back it says so and has no button. A record that someone changes between the page and the button stays and is listed at the end, so nothing is lost and nothing has to be confirmed again.
39. **What follows** is what follows from the change (item 21): the versions go up, the Instances are reindexed and the quality rules read again. The History of each record that went back says "Undid batch 12", and the audit log has a line for each slice.
40. **After it**, the page of the batch says that it was undone, by whom and when, how many records went back, and lists the ones that stayed.
41. **The list of batches**, `/equipe/acervo/registros/lotes`, has every batch of this kind, the newest first, 50 to a page with the total: its number, what it changed, who and when, how many of how many records, and whether it stopped midway or was undone. It is where the number is found again, from the hub of the Catalog and from the page of a new batch.

### Templates (PR 4)

42. **A change is kept as a template**, under a name of 1 to 100 characters, for the whole library, as the saved searches are. No two have the same name, case aside. What is kept is the change of item 9, whole: the property, the action and the value, and never the records. An authority is kept by its heading and a value of a list by its code, as the change itself has them.
43. **Saving.** Under a preview, "Save as a template" takes a name. A name in use is refused, saying what the other one does and who saved it, and the button to replace it comes with the refusal. Whoever may change many records may save, rename, replace and delete, and the audit log keeps each (`catalog.change_template`).
44. **Using one.** The page of a new batch lists the templates beside the choice of a property. Choosing one keeps the records, says in one sentence what it does and has the button of the preview, which works as for a change typed (items 29 and 30). Nothing is changed without that preview.
45. **A Work the change names that is no longer in the catalog** refuses the preview, with that reason, for a template and for a change typed.
46. **The list of templates**, `/equipe/acervo/registros/modelos`, has the name, what each does, who saved it and when, and renames and deletes. One that someone changed since the page was read is not written over: the page says so and shows what is there now. Deleting a template changes no batch made with it.

### How long a batch can be undone (PR 4)

47. **The period of the bin** ([record bin](record-bin.md), items 47 to 56) holds for what a batch keeps too (ADR 0026, decision 1), counted from the day the batch began. Within it, or with the bin keeping for ever, nothing changes. Being past it deletes nothing by itself unless the library asked for that.
48. **Emptying a batch**, `catalog.purge_batch`, takes away the images before and after of its records, up to 500 in a transaction. Which records changed, the reasons and the counts stay. From the first slice on, the batch cannot be undone, and its page says since when. One already undone is emptied the same way.
49. **Where.** The page that deletes for good what is past the period of the bin counts the batches past it, says that they can no longer be undone afterwards, and empties them with the deletions, for the same permission. The daily purge does it when the library turned it on. The bin links to that page also when only batches are past.
50. **The page of a batch** that can still be undone says for how long the bin keeps, when it is not for ever.

## 2. Origin in Koha

- `tools/batch_record_modification.pl`, with `C4/MarcModificationTemplates.pm`: a template is a list of actions on MARC fields (delete, add new, update existing or add new, move, copy, copy and replace), each with a substitution by regular expression and a condition on another field. The records come from a list of numbers or a list; the preview is of one record at a time; it runs as a background job (`BatchUpdateBiblio`), one record after another, and cannot be undone.

## 3. Parity

Not an area of required parity. Exit class N2.

## 4. Edge cases

1. Every record is already right: the batch ends with no change. The screen of PR 2 offers no button in that case.
2. The same record twice in the list counts once.
3. Two batches over the same record at the same time (item 19).
4. A record edited by someone during the batch, before its slice: listed as changed meanwhile. After its slice: the edit holds, and undoing the batch leaves the record as that edit left it.
5. A lending or a return during the batch does not change the version of the record, so it never leaves one out.
6. The property does not belong to the entity, or the value does not belong to the property: refused before the batch opens.
7. A slice for a batch that ended, that never existed, or of another domain: refused.
8. The Work named by a relation, or another entity named by a value, was deleted: the slice is refused and the batch stops midway (item 5).
9. A Work related to itself by the change: left out, with that reason.

## 5. Deviations

- Koha's templates work on MARC fields; here a batch works on the properties of the ontology (doc 04, MARC only at the boundary). Templates of Koha are counted by the migration and do not come ([ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md), `W3-01`).
- **Several actions in one batch**: one here (item 2), so that the preview and the reversal say one thing. A template with three actions is three batches.
- **The condition on another field** is the choice of the records: the search and its filters find the records with or without a value, and the batch takes what they find.
- **Regular expressions** and **copying or moving a value to another property** are left out (Paulo, 2026-12-23). A regular expression is written by a technician, and an error in it damages hundreds of records in a way the preview shows only in part; and between two properties of the ontology most values are not of the same kind. They may come later without changing what is here.
- Koha has no count beforehand, no number and no undoing.

## 6. Limits

At most 5,000 records in a batch. A slice has 50, chosen by the measurement ([T-MED-01](../../performance/t-med-01-writer-queue.md), "The change of many records"). The text to be replaced has at most 1,000 characters.
