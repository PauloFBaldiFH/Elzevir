# The library's patron form (v0)

> Status: v0, item `W2-24`, PR 4 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [patron account](../opac/patron-account.md), [the patron spreadsheet](patron-sheet.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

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

## 4. Edge cases

1. A field in both choices is not shown and not required.
2. The library requires a field while a form is open: the save is refused with the reason, and what was typed stays.
3. The library leaves a field out while a form is open: the form sent the field, so it is saved.
4. The policy cannot be read: the form shows every field as optional, and the server still refuses.

## 5. Out of scope

- Which additional fields show and in what order: they keep their own registry ([patron attributes](patron-attributes.md)).
