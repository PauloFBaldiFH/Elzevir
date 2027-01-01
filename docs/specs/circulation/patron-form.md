# The library's patron form (v2)

> Status: v2, with a template for each category (items 25 to 30, finding LEIT-2 of the same study, approved by Paulo on 2027-01-01). v1: with the Standard template (items 15 to 24, [ADR 0050](../../adr/0050-record-templates.md), findings LEIT-3 and LEIT-6 of the cataloging study, approved by Paulo on 2027-01-01). v0: item `W2-24`, PR 4 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [patron account](../opac/patron-account.md), [the patron spreadsheet](patron-sheet.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

Each library decides what it asks a patron. A school may need the date of birth, a small town library may want no e-mail at all. The library says once which fields it requires and which ones it leaves out, and the desk form, the portal and the spreadsheet all follow. It may also shorten the desk form by folding the fields it seldom fills in.

## 1. Behavior

### The choices

1. **Two choices** (a third is in item 11) in the group "Enrolment" of the choices screen, each a set of fields: `circulation.enrolment.patron_required_fields` (Koha: `BorrowerMandatoryField`) and `circulation.enrolment.patron_hidden_fields` (Koha: `BorrowerUnwantedField`). Both offer first name, ID number, external identifier, date of birth, e-mail, second e-mail, phone, address and staff note. The second also offers the preferred name, which is never required ([patrons](patrons.md), item 68). A new library requires none and leaves none out, as a new Koha does.
2. **What is not a choice.** The card number, the surname, the branch and the category are always asked and always required ([patrons](patrons.md), item 4). The mobile number shows only when the library has a channel to the phone ([message preferences](message-preferences.md), item 22). The library's additional fields have their own "required" ([patron attributes](patron-attributes.md), item 5).

### What they decide

3. **A required field may not be empty.** The server refuses the record, whatever the browser checked, and says that the library's patron form requires the field and that it must be filled in. Blanks are empty. The form comes back (422) with everything that was typed.
4. **Left out wins over required.** A field the library leaves out is never required, since nobody could fill it in.
5. **The desk form** marks the required fields and does not draw the ones left out. Saving a patron on file keeps what the record holds in a field the form did not send. The next edit of a patron who lacks a field that became required asks for it; until then nothing changes.
6. **Registering on the portal** shows the fields item 36 of [patron account](../opac/patron-account.md) lists, less the ones left out, and requires the ones the library requires. A required field the portal does not ask (the ID number, the external identifier, the second e-mail, the staff note) stops nobody there: the desk asks for it when the staff open the record. The first name stays required while it shows, and so does the e-mail while the library verifies it, even one left out. A registration that waits for its e-mail was checked when it was typed, so its link works even if the library changed its form since.
7. **The patron's own details** on the portal follow the same choices. A patron may not empty a required field. One that was already empty does not stop a change to another field. The same check runs when the staff approve the request.
8. **The spreadsheet** ([patron spreadsheet](patron-sheet.md)): a line that would leave the record without a required field is refused with Koha's key `missing_criticals` and the column, for a new patron and for one the line overwrites, and the other lines go on. A field left out of the form still comes from the file.

### The switch from Koha

9. The preferences name columns of `borrowers`, joined by bars, and each becomes a field here:

   | Field | Koha's columns |
   |---|---|
   | First name | `firstname` |
   | Preferred name (left out only) | `preferred_name` |
   | Date of birth | `dateofbirth` |
   | E-mail | `email` |
   | Second e-mail | `emailpro` |
   | Phone | `phone`, `mobile`, `phonepro` |
   | Address | `streettype`, `address`, `streetnumber`, `address2`, `city`, `state`, `zipcode`, `country` |
   | Staff note | `borrowernotes` |

   One of its columns is enough for a field to be required. A field is left out only when every one of its columns is, so a field the library still uses never disappears. `surname` and `cardnumber` are always required and bring nothing. A column with no field here (`sex`, the alternate contact) brings nothing either.
   The four preferences of the portal (section 2) are not carried over: the choices above serve the portal too.
10. Records that come from another system, by the switch or by the first import, come as they are. The next edit asks for what is missing.

### The folded fields

11. **A third choice** in the same group, `circulation.enrolment.patron_folded_fields`, offers the ten fields of the hidden ones. A new library folds none. The desk form, for a new patron and for one on file, draws the folded fields together under "More fields", closed, between the enrolment and the reading history. The mobile number goes with the phone. The card number, the surname, the branch, the category and the additional fields are never folded.
12. **Folding hides nothing.** The heading of "More fields" says how many of its fields are filled in. A field the library requires stays in the form even when it is also folded, and a field left out does not show in either place. The folded fields go with the form whether it was opened or not, so saving keeps what they hold.
13. **When something is wrong.** A refused form comes back with "More fields" open. When the browser itself refuses a value inside it, such as an e-mail without `@`, the part opens and the browser points at the field. Without the script, the person opens the part.
14. **The switch from Koha.** Koha shortens the form in two ways, and both bring folded fields: `CollapseFieldsPatronAddForm` names sections of the full form that start collapsed, and `PatronQuickAddFields` names the columns of a second, quick form, which draws only them and the mandatory ones.

    | Koha's section | Fields folded |
    |---|---|
    | `identity` | First name, preferred name, date of birth |
    | `primary_contact` | E-mail, second e-mail, phone |
    | `primary_address` | Address |
    | `lib_setup` | Staff note |
    | `additional` | ID number, external identifier, which are additional attributes in Koha |

    A section with none of these fields brings nothing. When `PatronQuickAddFields` names a column, every field with none of its columns there is folded too. An empty one folds nothing.

### The Standard template

15. **The page "Patron form"** (`/equipe/leitores/modelo`, with the permission to edit patrons, reached from the additional fields and the categories) shows every field of the desk form in one list: the ones the program brings and the [additional ones](patron-attributes.md). It is the **Standard template**: it holds for every patron. Until somebody saves it, the form is the one of today, field by field, and the page shows that form.

16. **What it arranges.**

    | Setting | For which fields |
    |---|---|
    | Order, and the section the field is in | every field |
    | Demand: required, optional, under "More fields", or left out | the ten of the choices above; the others show theirs |
    | The library's name | the program's fields; an additional field has its own |
    | Help, a short text under the field | every field |
    | Starting value | phone, address, staff note, and each additional field that is not unique |

17. **The demand is the three choices above**, seen from this page and not a copy of them. Changing it here changes the choice, which needs the permission to change the rules of circulation, and the History of the choice has it. Without the permission the page shows the demand and does not change it. Whether an additional field is required is set in its own registry, and the page links to it.

18. **Sections** have a name, which draws a heading, or none, and then the fields follow the ones above. Folded fields go to "More fields" at the end of the form, in the order of the template. A section with no field on the form draws nothing. A section that is removed hands its fields to the one above, or to the one below when it is the first. The last one cannot be removed.

19. **Nothing falls out of the template.** The card number, the surname, the branch, the category and the end of the enrolment may move, and are always on the form. The mobile number goes with the phone. An additional field created later goes to the end of the last section, in name order. A deleted one leaves.

20. **Names and helps** hold on the desk form, on the portal registration and in the patron's own details. A help takes the place of the official hint of the field, when it has one. Refusals, the spreadsheet, the exports, the reports and the History use the official names.

21. **Starting values** fill the form of a new patron when it opens, and the person changes or empties them as anything typed. A date may start with today. The portal, the spreadsheet, the switch and a patron on file never get one. A list starts with one of its options; if the option is deleted, the field starts empty. What the guarantor gives a dependent ([guarantors](guarantors.md), item 17) wins over the starting value. A value the field could not hold is refused when the template is saved. A name, a document, a date of birth and an e-mail are of one person and have none.

22. **Every button works without a script and by keyboard.** "Up" and "down" move a section or a field; at the edge of a section, a field goes to the next one. Marked fields go together to another section. These buttons change the page only and keep the focus where it was; nothing is written before "Save", and leaving with changes asks first.

23. **"Back to the original form"** deletes the order, the sections, the names, the helps and the starting values, after asking. The three choices, the additional fields and the patrons stay as they are.

24. **Two people on the page:** the second is told and nothing is overwritten. Limits: 40 sections; names of 80 characters; helps of 500; a starting value within the limit of its field. The History of the page has each save.

### A template for a category

25. **A category may have a template of its own**, on the page "Patron form" of that category, which opens from the foot of the Standard one and from the page of the categories. It starts as a copy of the Standard, and once saved it holds for the patrons of that category. Every other category keeps the Standard. "Use the Standard form" deletes it, after asking; no patron changes.

26. **Its demand** is its own for each of the ten fields: required, optional, under "More fields", left out, or **as in the Standard**, which every field starts with and which follows the choices when they change. Changing it needs the same permission as the choices. A preferred name is never required. An additional field that is for other categories is not on the page, and its "required" stays in its registry.

27. **The category comes first.** Once any category has its own template, the form of a new patron starts with the category, and choosing another draws the form of that one, with the focus in the field after it. With the keyboard it redraws on leaving the category, because each arrow already chooses. Without the script, a button beside the category does it. An additional field for other categories is then not on the form of a new patron. While no category has a template the form is as item 15 says.

28. **Nothing typed is lost by choosing again.** What was typed in a field that the other category leaves out goes along, unseen, and comes back with the category; saving does not write it. A starting value that nobody changed leaves with its category. Saving over the form of another category shows the form of the one chosen first, and keeps nothing until it is saved from there.

29. **When the category of a patron on file changes**, the question of [patrons](patrons.md), item 59, also names the fields that hold something, that the form of the old category has and that of the new one does not, program's and additional. Between two categories that use the Standard no field leaves, because that form has every additional one. "Keep it on the record" is marked, and the values stay as they are, the program's out of sight; "Erase it" empties them when the form is saved. It asks this even when the library fixed the answers about the expiry and the notices. A field that the new form has and the old one did not shows what is on the record. An additional field that was kept stays on the form of who holds it, marked as of another category, where it may still be erased ([additional fields](patron-attributes.md), item 11a).

30. **The same check everywhere.** The server reads the template of the patron's category for the desk, the portal registration, the change of details and the spreadsheet, in the same transaction as the record. A category that is deleted takes its template along.

## 2. Origin in Koha

- `members/memberentry.pl`: `BorrowerMandatoryField` and `BorrowerUnwantedField`, split at `|`; `memberentrygen.tt` marks the required inputs and does not draw the unwanted ones. Only the browser checks a required field there.
- `members/memberentry.pl` removes the unwanted columns from what it saves, so the stored values stay, as item 5 does.
- `memberentrygen.tt` collapses the sections of `CollapseFieldsPatronAddForm`, with a box to show them, and builds the quick form in the browser from the labels of the full one, with the columns of `PatronQuickAddFields` and the mandatory ones. `patron-toolbar.inc` offers it in a second button.
- `Koha::Patrons::Import` requires only the surname, the branch and the category of a line.
- `opac/opac-memberentry.pl` reads its own preferences: `PatronSelfRegistrationBorrowerMandatoryField`, `PatronSelfRegistrationBorrowerUnwantedField`, `PatronSelfModificationMandatoryField` and `PatronSelfModificationBorrowerUnwantedField`.

## 3. Differences from Koha

- The server refuses an empty required field; in Koha a request made without the browser's check goes through.
- One definition serves the desk, the portal and the spreadsheet. Koha has six preferences, and its import checks none of them.
- The fields are those of the Elzevir record, not database columns.
- There is one form. Koha has a second one for a quick registration, chosen at the button; here the same form is short, and the rest is one step away.
- A mandatory field is never folded. Koha collapses a section with its mandatory fields inside.

- The order, the sections, the names, the helps and the starting values are the library's. Koha groups only the additional attributes, by `class`; the rest of its form is fixed.
- A category may have its own form. Koha has one form for all, and only hides an additional attribute by category.

## 4. Edge cases

1. A field in both choices is not shown and not required.
2. The library requires a field while a form is open: the save is refused with the reason, and what was typed stays.
3. The library leaves a field out while a form is open: the form sent the field, so it is saved.
4. The policy cannot be read: the form shows every field as optional, and the server still refuses.

5. The template changes while a form is open: the save goes by the names of the fields, so nothing typed is lost.
6. The template cannot be read: the form is the one of today.
7. The choices are saved and the template is refused, or the other way around: the page says which one was not saved, and keeps what was typed.
8. The form of a category is deleted while a form is open: the save goes by the Standard.
9. A category that went back to the Standard keeps the count of its versions, so a page opened before never overwrites a later one.

## 5. Out of scope

- A change of category in a batch, which does not check the form and keeps every value.
- The order and the sections on the portal, whose form is short and keeps its own.
