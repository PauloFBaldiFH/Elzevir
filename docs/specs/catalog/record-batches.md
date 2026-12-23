# Changing many records at once

> Status: draft, item `W3-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: decisions 9 to 11 of [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md) (undoing by parts, one batch component, slices), [changing many patrons](../circulation/patron-batches.md) (the batch component), [complete BIBFRAME](complete-bibframe.md), the measurement [T-MED-01](../../performance/t-med-01-writer-queue.md).

A library writes "Ed. Atica" in 500 records and wants "Ática"; a donation of 300 theses arrived without their genre; a subject was given to the wrong 40 books. Today each is an edit of one record, or a file prepared outside and imported again. This item lets the staff change one property in many records in one operation, see beforehand what will change, and undo the operation by its number.

- **PR 1:** the change as a command, in slices, with the measurement of 500 and 5,000 records (items 1 to 25).
- **PR 2:** the screen, with the choice of the records and the preview.
- **PR 3:** saved templates, and undoing by the number of the batch.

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
- **Regular expressions** and **copying or moving a value to another property** are left out, waiting for a decision of the project owner. The reason to leave them out: a regular expression is written by a technician, and an error in it damages hundreds of records in a way the preview shows only in part; and between two properties of the ontology most values are not of the same kind.
- Koha has no count beforehand, no number and no undoing.

## 6. Limits

At most 5,000 records in a batch. The size of a slice is fixed, chosen by the measurement ([T-MED-01](../../performance/t-med-01-writer-queue.md), "The change of many records"). The text to be replaced has at most 1,000 characters.
