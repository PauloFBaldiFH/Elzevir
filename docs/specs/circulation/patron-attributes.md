# Additional patron fields (v3)

> Status: v3 (sensitive data, items 27 to 32, finding LEIT-5 of the cataloging study, approved by Paulo on 2027-01-01). v2 (the format of a value, items 21 to 26, finding LEIT-4 of the cataloging study, approved by Paulo on 2027-01-01). v1 (a field for several categories, finding LEIT-6, 2027-01-01). v0: task 7.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Base: [patrons](patrons.md), [LGPD](lgpd.md), [patron migration](../migration/koha-patrons.md), gap G1 of the [switch gaps](../migration/gaps.md). Part a: the fields and their registry. Part b: the values on the patron. Part c: the Koha migration, the check and the SIP2 currency (G9). Criterion: **the fields and the values of the library's Koha arrive in the switch, and the desk uses them as in Koha**.

Koha lets a library define its own patron fields (`borrower_attribute_types`), and each patron holds values for them (`borrower_attributes`). The library's copy has 4 such fields: all choose from a list, 2 are unique, 2 apply to one category only, 3 are shown at checkout and 1 on the OPAC. The Elzevir calls them **additional patron fields**. Like categories, they are a generic registry the library creates; none comes with the Elzevir.

## 1. Behaviour

### The fields (part a)

1. An additional field has:
   - a **name**, 1 to 256 characters, unique among the fields;
   - a **kind**: free text (up to 255 characters, Koha's `varchar(255)`), a date, or a choice from a **list** of options;
   - **repeatable**: whether a patron can hold more than one value (Koha: `repeatable`);
   - **unique**: whether two patrons can share a value (Koha: `unique_id`);
   - **required**: whether the staff form refuses a patron without a value (Koha: `mandatory`);
   - its **categories**: the field applies to the patrons of the categories marked, or to all when none is (Koha: `category_code`, which takes one). "Department" for teachers and staff is one field, not two;
   - **shown on the OPAC**: whether the patron sees it, read only, on their account (Koha: `opac_display`);
   - **searchable**: whether the staff patron search finds patrons by it (Koha: `staff_searchable`).
   - **printed on cards**: whether card designs may print it (task 9.14, part d: [patron cards](patron-cards.md), item 15). Koha has no such setting, so it is off for every field the switch brings.
2. A list field has 1 to 200 options. Each option has a label of 1 to 256 characters, unique within the field, and keeps the order the library gives. A patron's value is the option itself, so renaming an option renames it for every patron who holds it.
3. The registry is at `/equipe/leitores/campos`, with the patrons permission, like the categories (patrons, item 13): it lists each field with its settings and how many patrons hold a value, and creates, saves and deletes. The options are typed one per line. Refusals show on the page itself. The categories page links to it.
4. A change is refused, with the page showing why, when:
   - the name is empty, too long or taken (409 for taken);
   - a list field has no option, more than 200, an empty or long label, or the same label twice;
   - the kind changes while any patron holds a value (Koha has no such guard, and a value of another kind would stop making sense);
   - **repeatable** is turned off while a patron holds two values, or **unique** is turned on while two patrons share one (Koha: `Koha::Patron::Attribute::Type::check_repeatables` and `check_unique_ids`, 409);
   - an option some patron holds is removed (409);
   - a category does not exist.
5. Turning **required** on does not touch patrons who have no value; their next edit asks for one. Limiting a field to some categories keeps the values of patrons of the others (item 11).
6. Deleting a field is refused while a patron holds a value for it (Koha: `admin/patron-attr-types.pl`, `ERROR_delete_in_use`, 409).
7. Every change goes to the `audit_log` with who made it.

### The values (part b)

8. The patron form shows, after the fixed fields, the additional fields of the patron's category and those of all categories, in name order, or where the library's [Standard template](patron-form.md) puts them (items 15 to 24 there). A text field is a text box, a date field a date box, a list field a selection. A repeatable field shows its values and one empty box more; at most 20 values per field.
9. The values are saved with the patron, in the same command, transaction and `row_version` as the other fields (patrons, item 7). Texts are trimmed and an empty box is no value. Saving replaces the patron's values of the fields that apply to their category; item 11 says what happens to the others.
10. The form comes back with what was typed and the reason (422) when a required field has no value, a date is not a date, a text is too long, an option does not belong to the field, or a field that is not repeatable has two values (or any field more than 20); with 409 when a unique value is another patron's (Koha: `Koha::Patron::Attribute::store`, `unique_ok`, `repeatable_ok`, `value_ok`).
11. **A value of a field of another category is kept.** The patron's category may change, a field may be limited after patrons have a value, and the switch brings such values from Koha (edge case 5). Saving keeps the value: with the form, a change of many patrons, a spreadsheet, the patron's own changes on the OPAC, and when two records are merged. Koha does the same: its form hides the field and posts it, value and all.
    - An empty box does not take the value away, and a value that is typed over it is saved under the rules of item 10. The field is never required of that patron.
    - A patron who holds no value of the field does not get one while it is for another category: what the form sends for it is left out.
    - The value counts again, with nothing to do, when the patron goes back to the category.
    - The same value twice in one field counts once.
11a. **Only "Erase" takes it away.** The form and the record say how many fields of another category the patron has, and name the category beside each one. On the form, each has a box, "Erase what is in “Course”", which deletes the value when the form is saved. Anonymizing deletes it, and the LGPD export brings it, as with any other value (item 15).
11b. **The History names the field.** A change of the record has a line for each additional field that changed or was erased, with the field's name as it is now and without the values, since what a library keeps in a field of its own may be sensitive. A field deleted since is "Additional fields". A value that was kept is not a change.
12. The patron record (patrons, item 12) shows the values of every field, a list field by its label. Since the Elzevir's record is also the checkout screen, there is no separate "show at checkout" setting.
13. The patron's OPAC account shows, read only, the fields marked **shown on the OPAC**.
14. The staff patron search (patrons, item 10) also finds a patron by the value of a **searchable** field: by the words of the value, as with a name ([patrons](patrons.md), item 52), and with one character only by a whole word; a list field by its label. The patron search stays in SQLite behind the wall, like the names and the CPF, and does not go into the Tantivy index of the catalog.
15. The LGPD export of a patron (lgpd.md, item 9) includes the values, by field name. Anonymizing (lgpd.md, items 1 to 7) deletes them.

### Koha migration, check and SIP2 currency (part c)

16. `migrate-koha` reads `borrower_attribute_types`, `borrower_attributes` and the `authorised_values` of the categories those types use. Each type becomes a field: `description` as the name (the code, when empty or taken), a list field when it has `authorised_value_category`, a date field when `is_date`, text otherwise; `repeatable`, `unique_id`, `mandatory`, `category_code`, `opac_display` and `staff_searchable` as in item 1. Each authorised value of its category becomes an option, with `lib` as the label (the value itself, when empty); two values with the same label become one option, which both name, and options past the 200th are left out and counted. The type's code and each authorised value go to the edge table `koha_keys` (migration 71), so a second run adds nothing twice. A type whose description and code are both taken by other fields is left out and named in the report.
17. Each `borrower_attributes` of a migrated patron becomes a value, a list value by its option, a date value by its first ten characters. A value that breaks a rule of item 10 (an option not in the list, a date that is not one, a text over 255 characters, a value past what the field takes, a unique value another patron already holds) is left out and counted by field and reason, without the value; so are the values of patrons not migrated or anonymized, and of types that did not become fields. The same value twice for a patron comes once. Required fields are not checked here: a patron without a required value is asked for it on the next edit (item 5).
17a. **The field that is the external identifier (W2-37).** `--external-id-attribute CODE`, in `switch-from-koha` and `migrate-koha`, names the attribute type that holds the [external identifier](patrons.md) (patrons, item 47). That type becomes no additional field: each of its values becomes the patron's external identifier. A code the dump does not have stops the command before anything is written, naming the types the dump has. A value over 64 characters or with control characters, a second value for a patron, one another patron already holds, and one of a patron not migrated are left out and counted by reason, as in item 17; for a type that is a list the value is the authorised value, not its label. The code is kept at the edge (table `koha_external_id_type`), so `verify-koha` knows which type to compare with the external identifiers. A type a former run already made a field stays a field with its values, and the report says so. A later run without the option keeps the type named before. Without the option every type becomes a field.
18. The report counts fields created and options, values migrated and left out, and, for the settings the Elzevir does not keep (`opac_editable`, `opac_mandatory`, `display_checkout`, `searched_by_default`, `class`, `keep_for_pseudonymization` and the branch limits of `borrower_attribute_types_branches`), how many types used each.
19. `verify-koha` checks that each type of the dump became a field, by its code, and compares the number of values each field holds with the number the dump gives after the rules of item 17, applied in the dump's order; the values those rules leave out count as a known difference, by reason. A field with another number of values, a type that did not arrive, and a field from Koha that is not in the dump are differences without a cause.
20. The switch reads the active currency (`currency` with `active = 1`), cut to three characters as Koha's SIP2 server sends it in `BH` (gap G9), and writes it to the configuration it writes as a commented `[sip2]` block with `currency`: the `[sip2]` section needs a `listen` address, and the SIP2 server only starts when the library chooses one. The report names the currency. Without an active currency, nothing is written and the report says so.

### The format of a value

21. **A field may say what it accepts**, from a closed list, with no expression to write. A text is any text, only digits, only letters and digits, an e-mail address, a CPF with its check digits, a CEP (8 digits) or a telephone number (8 to 15 digits with the marks people write). The first three also take a fewest and a most number of characters, from 1 to 255. A date has a first and a last day, either one or none. A list has its options. A limit that no value fits is refused (422), and nothing is saved.
22. **A new value has to fit**, at the desk, in the spreadsheet and in a change of many patrons. The refusal says that nothing was saved and marks the field, and the sheet refuses only that line. A CPF and a CEP are kept written one way, `529.982.247-25` and `45000-000`, so a unique field finds the same number typed in two ways; every other text is kept as typed, without the blanks around it.
23. **A value from before is never lost and never in the way.** Giving a field a format changes no record. The value that does not fit stays as it is, and saving the patron with it untouched is accepted; changing it asks for one that fits. The registry says how many patrons have a value outside the format. Merging two records, undoing a batch and the Koha migration keep values as they came, and do not ask.
24. **The form says what it takes** under the field, before anybody is refused, and a screen reader reads it with the field.
25. A CPF in an additional field shows on the record masked, as the patron's own does. The form, which is where it is changed, and the patron's export show it whole.
26. A starting value of the [form's template](patron-form.md) that no longer fits is not put in the form.

### Sensitive data

27. **A field may be marked sensitive**, and the registry then asks "What does the library need this for?" (1 to 500 characters). Without an answer nothing is saved. The answer is written under the field on the form, and on the portal's privacy page, beside the name of the field, for who has a value in it.
28. **On the record and on the form the value is covered.** The record says that there is a value. On the form each such field has a button, "Show", which needs a permission of its own, "see sensitive patron data", that nobody has until somebody gives it. The History of the patron says who showed which field and when, without the value, and the patron sees on the portal how many times a month it happened. Without the permission the field says so, and nothing more.
29. **What is covered is never lost.** A form whose values are covered does not post them, and saving it keeps them. An empty field of a patron who has none may be filled in without the permission, and is covered from then on. A covered value is changed or erased by who shows it first: whatever else saves the record (a spreadsheet, a change of category, the patron's own changes) leaves it as it is, and a change of many patrons does not offer the field. Enter in a box of the form saves, and never shows.
30. **It does not go out.** A sensitive field is not searched, not printed on cards, and not shown on the portal: the three marks leave with it, and a field that a card design prints is refused until the design changes. A spreadsheet does not find a patron by it. Reports and their files leave it out of the additional fields; who has the permission reads it in a list of its own, "Sensitive data of a patron". The log of errors never has a value of any field. What was typed is in the `audit_log`, as with the rest of the record, which no page shows.
31. **The patron's own copy always has it** (item 15), and so does the answer of the library to who asks for their data. Anonymizing always erases it.
32. Marking a field that has values covers them at once. Taking the mark away shows them to everybody who sees the record: it asks for the permission and a confirmation, and the History of the registry has it.

## 2. Edge cases

1. A list field limited to some categories, with a unique option: two patrons cannot both hold it, a value kept by a patron of another category included; a patron of another category who does not hold it cannot get it.
2. Two staff save the same patron with different values: the second is refused as stale (patrons, item 7).
3. A field turned unique while two patrons share a value is refused, and the page counts the values shared.
4. A Koha type whose `authorised_value_category` has no values becomes a list field with no option, which item 2 forbids: it becomes a text field instead, and the report counts it.
5. A Koha value of a type limited to another category than the patron's is migrated anyway (Koha keeps it), and the patron's edits keep it (item 11).
6. A unique CPF or CEP that was typed another way before the field had the format: the two writings are two values until the older one is typed the new way.
7. A date field whose first and last day are the same takes that day only.

## 3. Origin in Koha

- `installer/data/mysql/kohastructure.sql`: `borrower_attribute_types`, `borrower_attribute_types_branches`, `borrower_attributes`.
- `Koha::Patron::Attribute` (`store`, `repeatable_ok`, `unique_ok`, `value_ok`), `Koha::Patron::Attribute::Type` (`check_repeatables`, `check_unique_ids`), `Koha::Patron::extended_attributes` (the required fields per category), `admin/patron-attr-types.pl` (deleting a field in use).
- `Koha::Acquisition::Currencies->get_active` for the SIP2 currency (`C4::SIP::ILS::Patron`).

## 4. Parity

`free` for the screens. The migration is checked on the oracle's copy with `verify-koha` (item 19). The rules of items 4 and 10 have unit tests, refusal tests and a test of concurrent edits; the search has a store test with fictitious patrons. Item 11 follows what Koha did on the oracle on 2026-12-31 (`tools/koha-parity/other_category_fields.pl`, recorded in `koha-other-category-fields-oracle.tsv`): an edit, a change of category and the way back keep the value, and a field required in the other category is not asked.

## 5. Deviations

- Koha lets the kind of a field change while patrons hold values; the Elzevir refuses (item 4).
- A value of a field of another category goes only with "Erase" (item 11a). In Koha it also goes when an import or a tool saves the patron without it: a spreadsheet that names another field and does not preserve the rest deletes it, as recorded. Koha also takes the field for a patron of another category who never had it, when a tool sends it; its form hides it, and the Elzevir leaves it out (item 11).
- Koha's branch limits, `class`, OPAC editing and `keep_for_pseudonymization` are not kept. OPAC editing is part of A14 (Phase 8); the others are counted by the migration (item 18).
- Koha has no mark of sensitive data: every attribute shows to who opens the record. The switch from Koha brings the fields without the mark, for the library to give.
- Koha has no format for a patron attribute: any text of 255 characters is accepted.

## 6. Out of this version

- A pattern or an expression written by the library, which is code with another name.
- The patron editing their own fields on the OPAC (`opac_editable`, `opac_mandatory`): Phase 8, with self-registration.
- Additional fields in the patron spreadsheet import (A12, Phase 8).
