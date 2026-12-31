# Changing many patrons at once

> Status: draft, item `W2-23` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [LGPD](lgpd.md), decision 10 of [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md) (one batch component), the measurement [T-MED-01](../../performance/t-med-01-writer-queue.md).

A school extends the enrolment of 400 pupils for another year; a library that closes a branch moves its patrons to another one. Today each is an edit of one record, or a spreadsheet prepared outside. This item lets the staff change many patrons in one operation, see beforehand what will change, and undo the operation as a whole.

- **PR 1:** the numbered batch, with preview and reversal, and the first field: the end of the enrolment (items 1 to 20).
- **PR 2:** the other fields: category, branch and one additional field (items 21 to 26).

## 1. Behavior

### The batch, one component

1. **One register of operations** (ADR 0026, decision 10). `operation_batches` keeps one row for each operation over many entities, whatever its domain: its number, the domain (patrons today; the table already takes the records and the Items of the catalog and the imports, which `W3-04`, `W3-05` and `W3-06` bring), what it was asked to change, who asked and when, how many entities it was asked for, how many changed, when it ended, and, if undone, by whom and when. It holds no patron data and no catalog image. The number is given once and never used again.
2. **What was before stays apart.** The rows of a patron batch are in `patron_batch_rows`, one for each patron changed, with the value before and the value after. They are data about a patron: declared as such ([LGPD](lgpd.md), item 22), in the patron's copy of their data, deleted when the patron is anonymized or their record deleted. When two records are merged, the rows of the one that goes are deleted, so undoing a batch never writes on another person. The discharges of a class ([discharge](discharge.md), items 24 to 24d) are a batch of this register with pages of their own, and only who was left out has a row here.
3. **Slices.** A first command opens the batch and gives its number; the writer then takes the change in commands of at most 500 patrons that name the batch, each a transaction, sent one after the end of the other, so that a checkout at the desk waits for one slice and not for the batch (T-MED-01: 95th percentile under 50 ms with 8 desks).
4. **A batch that stopped midway** (the program closed, the disk filled) keeps the slices that ended. The list of batches says how many of how many were done. It can be undone, or asked again: who already has the new value is counted as already right.

### Choosing the patrons

5. **Two ways to choose** (among the patrons the account sees: [staff profiles](../operations/staff-profiles.md), item 42c), on the page "Change many patrons" (`/equipe/leitores/lotes/novo`), linked from Patrons, with the permission to register and edit patrons (Koha: `tools.edit_patrons`):
   - **A list of card numbers**, typed, pasted or read with a scanner, split on spaces and line breaks, at most 1,000. A number is found as the patron search finds one, a replaced card included ([patrons](patrons.md), items 10 and 30). A number twice counts once.
   - **A filter**: category, branch, the end of the enrolment from one day to another, and who is over or under the ages of their category ([ages of a category](category-ages.md), item 12). Each is optional and they add up; with none filled the page asks for one, since "every patron" is never what an empty form means. The list of enrolments about to end ([expiry notices](expiry-notices.md), item 22) and the page of the patrons outside the ages of their category open the page with the filter filled in; it is still a form nobody sent, and the preview comes only from its button.
   - **The patrons another page sends.** A report that lists patrons ([reports](../operations/reports.md#from-a-result-to-a-tool)) sends the numbers of their records in a form that is posted, never in an address. The page opens with them chosen and says how many they are; what to change is still to be chosen, and the preview still comes only from its button. Whoever was anonymized or deleted meanwhile is left out and counted.
6. An anonymized patron is never chosen. A patron waiting for acceptance ([patron account](../opac/patron-account.md), item 40) is chosen by a list and not by a filter that does not name their category.
7. A batch takes at most 20,000 patrons. A larger choice is refused with its count, before anything is read further.

### The preview

8. **Nothing is written before the preview.** It says how many patrons **change**, how many are **already right**, and which card numbers were **not found**, and shows the first 50 patrons that change, in the order of the patron search, with the value before and after.
9. The preview and the change decide by the same function, patron by patron, so what one counts the other does.
8a. **Who the change would erase.** Where the library anonymizes patrons some days after their enrolment ends (`anonymize_expired_days`, [LGPD](lgpd.md), item 14), a new end older than that says in the preview how many of these patrons the next daily run would anonymize, and that undoing the batch would not bring their data back. The count is of the query the run itself uses, so who has a loan, a hold or something open on the account, or was active since, does not count. It covers the change of the end and the change of category that brings an end. The change is not refused: the staff may be ending the enrolment of who left long ago.
10. The button repeats the number: "Change 400 patrons". With none to change there is no button, and the page says why.
11. **Between the preview and the button** patrons may change. The button carries the choice and the number seen. The choice is read again, and if another number of patrons would change, nothing is written: the page shows the new preview and says that it moved (409).

### The end of the enrolment

12. A date, the same for everyone. Any date the calendar holds: extending, or ending the enrolment of who left, today or before today. The field starts empty and the form says which day is 12 months from today.
13. A patron whose enrolment already ends on that day is already right.

### After it

14. **The result** is the batch's own page (`/equipe/leitores/lotes/{n}`): number, change, who, when, counts, and the patrons changed with the value before and after, 50 to a page, each with a link to the record. It has a button to undo.
15. **The History of each patron** shows a line for the batch: "Changed in batch 12: end of the enrolment", with the value before and after and who did it.
16. **The audit log** has one line for the opening, with the change, and one for each slice, with the number of the batch and the patrons. The values before stay out of it: they are in the rows of the batch, which leave with the patron.
17. **The list** (`/equipe/leitores/lotes`) shows the batches, newest first, 50 to a page with the total.

### Undoing

18. **Undoing a batch** gives each patron back the value they had before, in slices, with a confirmation that says how many. The button repeats the number: "Undo for 400 patrons". The batch then says it was undone, by whom and when, and cannot be undone again.
19. **What changed since stays.** A patron whose value is no longer the one the batch gave is left as they are and listed as "changed since", with the value they have. The page says before undoing how many they are.
20. **An undoing that stopped midway** may be asked again: the rows already undone are not touched twice.

### The other fields (PR 2)

21. **What to change** is one of: the end of the enrolment, the category, the branch, or one additional field. Each is an option of the form with its own box, and only the option marked counts. A batch changes one thing. Two changes are two batches, each with its preview and its reversal.
22. **Category.** A patron already in the category is already right, whatever the end of their enrolment.
    - What a patron takes from the new category follows the two choices of the library ([patrons](patrons.md), items 57 to 60): when the library asks, the form comes back once for the whole batch, with a box for each question, ticked as the library proposes, and seeing the preview again follows the boxes. The new end counts from the day of the change and is the same for everyone; the preview shows it. The notices become a copy of the category's.
    - The category registrations wait in is not offered: it would turn patrons into registrations.
    - A registration that waits for acceptance ([patron account](../opac/patron-account.md), item 40) is not accepted by a batch: it is left as it is, counted with the reason.
    - A patron with a guarantor does not go to a category that never has guarantors, because the guarantor would be lost and undoing could not bring them back. They are left as they are, counted with the reason, and the change is made on their record.
    - The values of additional fields of the former category stay until the next edit of the record ([additional fields](patron-attributes.md), item 11), so that undoing finds them.
23. **Branch.** The patron's own library. Loans, holds and debts stay where they are.
24. **One additional field**: give it a value, or leave it empty. The value takes the place of every value the patron has in that field, also when the field takes more than one. A field whose value cannot be repeated between patrons is not offered (Koha: `next if $attr_type->unique_id`), and a required field cannot be left empty. A patron of a category the field is not for is left as they are, counted with the reason.
25. **The preview, the page of the batch and the History** show the names of the categories, the branches and the options, not their numbers; one that was deleted since shows its number.
26. **Undoing** gives back everything the batch wrote: with the category, the end of the enrolment and the notices when they were taken. The patron stays as they are when any of these changed since, and also when the value before no longer exists or no longer fits: a category, a branch, a field or an option deleted since, a field whose values can no longer be repeated, a guarantor the former category does not have. The enrolment fee the change of category posted is cancelled with it, and who paid any of it stays as they are ([the enrolment fee](enrolment-fee.md), item 9).

## 2. Origin in Koha

- `tools/modborrowers.pl`, permission `tools.edit_patrons`: a list of card numbers or borrower numbers, typed or in a file, or a patron list; every patron is shown in a table with a box; the fields to change; the result shows the patrons again. It changes one patron after another, keeps no batch and cannot be undone.

## 3. Parity

Not an area of required parity. Exit class N2.

## 4. Edge cases

1. Every patron chosen is already right: no button, "All 400 already have this value".
2. An empty list, or only unknown numbers: refused with the numbers not found.
3. A patron anonymized or deleted between the preview and the button: the number changes, so the preview comes back (item 11).
4. A patron edited by someone else during the batch: whichever comes last holds; the batch records the value it found.
5. A batch undone after one of its patrons was anonymized: that patron has no row any more and is not touched.
6. Two batches one after the other over the same patrons, and the first is undone: the patrons hold the second's value, so they are "changed since" and stay.
7. Two people ask to undo the same batch at once: the second is told it was already undone.
8. The category, the branch, the field or the option of the change is deleted between the preview and the button: nothing is written, and the page says so.
9. A category that gives no end of enrolment: there is no question about it and the patrons keep theirs.

## 5. Deviations

- Koha changes in one form more than twenty fields, surname and address included. Here a batch changes one field, of the four that make sense for many people at once; the others are of one person.
- Koha has no count beforehand, no number and no undoing.
- Koha's restrictions, notes and messages in a batch are left out: a restriction of many patrons comes with `W2-11`, and a message with the messages' own item.

## 6. Limits

The size of a batch and of its slices are fixed. Undoing has no time limit, but a batch whose patrons changed since undoes only what is left.
