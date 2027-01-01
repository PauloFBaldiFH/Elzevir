# Record templates

> Status: v4. The page of the templates exists (items 1 to 3 as data, 13 to 15), and the form of a Work and of an Instance is drawn by them (1a to 1e, 4 to 7, 12). Demands, names, helps and starting values act on it (8 to 9b, 18 to 18c), and so do the source of a value and "one only" (21 to 26). The item grid and the form of one copy follow them too (27 to 32). Basis: [ADR 0050](../../adr/0050-record-templates.md), findings FRAME-1 to FRAME-5 of the cataloging study (Paulo, 2026-12-31). It changes [complete BIBFRAME](complete-bibframe.md), items 24 and 25, and [what the library expects](quality-rules.md), item 2, from the pull request that turns each part on.

A record template ("modelo de cadastro") lets the library choose what the cataloging form shows for a thesis, a book or a record, without changing what the record can keep.

## 1. Behavior

### What a template has

1. A name, a description, and **when it is used**: for Works of a class, a content type or a mode of issuance, or only when somebody picks it. When nothing matches, or two match equally, the form is "Complete".

1a. **Which one opens.** Of the templates that are on, the one that matches the record by most of its three kinds (class of Work, content type, mode of issuance). A template that names several of one kind matches it once. With two equal, the form is "Complete" and says which two they are.

1b. **The choice is on the form**, above its fields: "By the kind of record", which says what it opened, "Complete", and each template that is on. A library with none on does not see it, and its form is the one of today.

1c. **A choice made for a stored record is remembered** for its Instance and holds for its Work's form opened from it, for whoever opens it next. It is not a change of the record: no version, no History, and no export has it. "By the kind of record" forgets it. A template turned off or deleted leaves the record to its kind again, and one turned on again is back. A record that comes back from the bin starts without a choice, and a merge keeps the choice of the record that stays.

1d. **In the form of a new record** the choice changes what is on the screen and is remembered when the record is created. The kind is the one the form starts with; changing the class or the content type in the form does not move its fields.

1e. **Nothing typed is lost** when the choice changes: every field keeps what is in it, shown or not.
2. **Sections**, in the library's order and with its names, open or folded.
3. **Fields** in each section. A field is a property of the ontology for the Work, the Instance or the Item, or a part of one that the form already shows apart (the cast note, the publisher, the ISBN). Each has:

| Setting | Values |
|---|---|
| Demand | required, recommended, optional, or folded (under "More fields" of its section) |
| Repeats | as BIBFRAME allows, or one only |
| Starting value | a value, the current year, or today |
| Source of the value | the official list, a list of the library, authorities of given kinds, or free text |
| Name | the official one, or the library's |
| Help | a short text under the field |

A field that is not in the template is hidden.

3a. **The fields a template may have** are the properties of the ontology for each entity, without the ones that are the structure of the catalog (`expressionOf`, `hasExpression`, `hasInstance`, `instanceOf`, `hasItem`, `itemOf`), and the place, the agent and the date of the publication, which the form shows apart from the other provision activities. The other parts of item 3, such as one kind of note or of identifier, are not in the list yet; they need no migration.

3b. **The titles** of the Work and of the Instance are in every template, required: no record is created without them.

3c. **What is not a property** is always on the form and in no template: the classes of the Work and of the Instance, which open the first section of their block, and hiding the record from the OPAC, which closes the last one.

3d. **Some fields go together.** The title brings the word it is put in order by and its variants. The five relations between Works are one field, shown when the template has any of them. "Contained in" goes with `partOf` of the Instance.

3e. **The Work and the Instance are separate blocks.** A section with fields of both is in each, with the fields of each.

### What protects the record

4. **"Show all fields"** is on the form for whoever may catalog, in every template, with the number of fields. It shows the others after those of the template, in the sections of "Complete", and a second press puts them away. Searching a field by its name finds those too and shows them.
5. **"Complete"** is the form of today. It cannot be changed, turned off or deleted.
6. **A hidden field with a value** is named in a notice above the buttons of the form, with a button that opens it. A field refused by the server is shown too, wherever it is. Saving something else sends nothing about it, so it keeps its value.
7. **Changing the template** of a record changes the screen only: no new version of the record and no line in its History.
8. **Required** refuses, on the server, to create without a value and to remove the last one. The refusal names the field, the template and the next step. A record that already lacked the value is saved and marked as incomplete, in the list that exists.

8a. **Whose demands.** Those of the template that draws the form: the one chosen for the record, or the one its kind opens. "Complete" is a way to see every field and not a way around: with it, the demands are those of the template of the record's kind. With two equal, or none, nothing is asked.

8b. **What counts as a value** is what the [list of incomplete records](quality-rules.md) counts, item 5: in a field of its own or as a statement of the ontology, and never a text of blanks.

8c. **The demands on a copy** (an Item) hold in the item grid and in its form (items 30 and 31).
9. **Recommended** marks and never refuses.

9a. **The marks.** What a template requires or recommends joins what the library expects of every record: the same list, the same filter and the same mark on the block, each record by its own template. They are read again when a template is saved, turned on, turned off or deleted, and when a record's choice changes, as a new rule is (quality rules, item 8). The cover and the whole of the other provision activities are refused when required, and have no mark there (quality rules, item 4).

9b. **On the form**, a required or recommended field says so beside its name, for screen readers too.
10. **Imports, batches, merges, undo, the API and the protocols** are never refused by a template. The record comes in and is marked.
11. **A list** does not refuse a value the record already had. It shows it as "not on the list" (item 24).
12. **The boundary.** The modules that map MARC and write RDF do not depend on templates, and a test checks it: with any template, a save that changes nothing leaves every export as it was, byte for byte.

### Who manages them

13. The page "Record templates" is under Administration, in the screen registry, with the permission to manage the catalog's settings. It creates, copies, orders, turns on and off, and deletes. A template starts off. A new one starts with every field of the form or with the titles only, and a copy has all of its source but the name.

13a. **A template's page** has its name, its description, the records it is for, its sections and fields, and the fields it does not show, by the sections of the form of today.

13b. **Every button works without a script and by keyboard.** "Up" and "down" move a section or a field; a field at the edge of a section goes to the next one. Marked fields go to another section, or out of the template, together. These buttons change the form only and keep the focus where it was. Nothing is written before "Save", and leaving with changes asks first.

13c. **Two templates on for the same kind of record** are allowed and told on the list, because there the form opens as "Complete" (item 1).

13d. **Limits:** 100 templates; 40 sections and 40 kinds of record in each; names of 80 characters; descriptions and helps of 500. Two templates, or two sections of one, never share a name, whatever the capitals.

14. **The preview**, before saving, says how many records of today are of the kinds the template is for, how many of them have a value it does not show, and how many miss a field it requires. An Item's field counts for the record when any of its copies has it hidden or misses it. The books of interlibrary loan are not counted. A template for no kind of record has nothing to count, and the preview says it.

15. Two people editing the same template: the second is told, what they typed stays on the page, and nothing is overwritten. Every change is in the History of the page, with the name of the template. Deleting one cannot be undone; turning it off can.

16. **Suggestions**, all off: book, thesis, serial, audiovisual, article or chapter, and quick cataloging. The library copies one, changes it and turns it on. Their fields wait for a librarian's review.
17. **Turning templates off** returns every form to "Complete" and changes no record.

### What it takes in

18. **Starting values.** A field of a template may start with a value, the current year or today's date, in the form of a new record. The sets of today ([record creation](record-creation.md), items 37 to 46) go on, and where both have a value the template's is the one that shows. It stays marked until somebody confirms it, as today.

18a. **Only where a new record has nothing of its own:** in an empty field, in one that a set of today filled, and in one that holds what every blank form has (the printed book). A value carried over from the record before stays. A copy, a draft and a record that exists do not get it, and one emptied before creating stays empty. An import gets none. Choosing another template in the form changes the starting values that nobody confirmed, and nothing else.

18b. **Which fields may have one:** those of one text or one choice from a list, also as the first row of a field that repeats. The year and the day are for texts only. A field whose rows have several parts, such as the authors, starts with the sets of today. A value that is not in the field's list is refused when the template is saved.

18c. **Names and helps.** The library's name of a field takes the place of the official one on the form, and the search box finds it by both. The help is under the field, and a screen reader reads it with the field. Where one field of the form stands for several of the template (item 3d), the first one shown names it.
19. **What the library expects.** The rules of today are for every record, and go on as they are beside the demands of the templates (item 9a). Where both ask for one property, it is one mark.
20. **The minimal record of the desk** uses the template marked as quick, when there is one, and is otherwise as today.

### Where a value comes from

21. **The source** of a field is anything BIBFRAME allows, as before, unless the template says one of these. Each field is offered only the one that fits it:

| Source | Fields | What the form does |
|---|---|---|
| The official list only | those with an official list and, beside it, a text or an address | hides the text and the address |
| A list of the library | those of one text, or of texts in rows, without an official list: the publisher, the place, the edition | the text becomes a choice |
| Authorities of some kinds | the contributions and the subjects of a Work | offers those kinds only, and for the subjects no term of no list |

A new name of a kind the field takes is still a new authority, as in every form (editing, item 44). The languages come from their official list alone, with or without a template.

22. **A list of the library** has a name and its values, in the library's order, one on each line of one text. A value is the very text the record keeps: it has no code, and the record no link to the list. The page "Lists of values" is under the record templates, with the same permission and the same History. Limits: 100 lists; 500 values in each, of 200 characters.

23. **Changing a list changes no record.** A list that a template uses is not deleted, and the refusal names the templates. Two people changing one list: the second is told and keeps what they typed.

24. **What the record had stays.** A value from outside the source shows, is marked "not on the list" in a list, and is saved as it was. The same holds for the values of a draft from another catalog, a photograph or a file, when the record is created from it. A copy is a new record: a value from outside is refused until another one is chosen.

25. **Checked on the server**, by the template whose demands hold (item 8a), when a person creates or saves. The refusal names the field, the template, the value and the next step. Imports, batches, merges, undo, the API and the protocols are not refused (item 10). Choosing another template on the form changes how the field is filled and keeps what it has.

26. **One only** takes one value: with one in the field the button that adds another is not there, and the server refuses a second. A record that already had more keeps them and may not gain another. All the values of the property count, where the form has two fields for it. It is offered where the form has rows, except the relations between Works and "Contained in", whose fields hold more than one property.

### The copies

27. **The item grid** follows the template that draws the form of its record. A column is of one property of the Item:

| Property of the template | Columns |
|---|---|
| Identifiers | barcode, inventory number, copy number |
| Shelf mark | call number |
| Sublocation | location, collection |
| Held by | home branch, holding branch: always there |
| Usage and access policy | circulation type: always there |

The two prices are of no property and always show. The columns keep the order of the grid, so a spreadsheet is pasted as before. **A template with no field of the Item says nothing of copies:** the grid and the form of the copy stay as they are. The library that made a template before this item, with the titles only, loses no column.

28. **What is out of sight is not lost.** The button "Show all columns" brings every one, and puts them away again. A notice names the columns out of sight that have a value in some copy. Saving sends the value they have. A new row gets nothing in a column nobody sees: neither the value of the row above, nor the suggested call number, nor the value for the whole batch. A refused cell brings its column back.

29. **Keyboard, spreadsheet and barcode reader.** The arrows and `Tab` go through the columns on the screen only. A pasted block fills them from the focused cell on, and a block wider than what is left of them is refused, as before (items.md, items 36 to 42). Reading barcodes one after another goes on, and where the barcode is out of sight it comes back. The tools that fill a column leave with it.

30. **Required, in the grid.** For the identifiers, the shelf mark and the sublocation the server refuses a new copy without any of the columns of the property, and a stored one that loses the last. The cell says so, with the template and the next step. What a copy already lacked is not refused. A barcode that the save gives by itself counts. Another property has no column: a new copy is saved without it, and the record is marked as incomplete (item 9a).

31. **The form of one copy** ("Full description of the item") is drawn in the sections of the template, with its names, helps, demands, sources and "one only", and with "Show all fields" and the notice of item 6. It follows the record and has no choice of its own. Saving is checked as for a record (items 8, 24 and 25).

32. **Names and helps in the grid.** The library's name takes the place of the header where the property has one column, the call number. Where it has several, each keeps its own. The help is under the grid, and a screen reader reads it with the header. A copy has no starting value: the grid starts it with the row above and the values for the batch. Copies received with a serial, an order or a loan between libraries, and those of an import or of a batch change, are not refused (item 10).

## 2. Storage

Migration 500 adds four empty tables: `form_templates`, `form_template_uses`, `form_template_sections` and `form_template_fields`. It changes no table that exists. A field is kept by its entity and the name of its property, never by a MARC tag. Everything is written by the writer thread (`form_template.add`, `.save`, `.move_up`, `.move_down`, `.turn_on`, `.turn_off`, `.delete`).

Migration 506 adds `instance_form_templates`, empty: the choice of item 1c, a template or "Complete", for an Instance. It goes with the Instance and with the template (`form_template.choose`, with the permission to catalog).

Migration 510 adds two columns: `form_template_fields.starting`, the starting value of a field, and `quality_rules.for_all`, which tells a rule for every record from one that only templates ask for. What exists keeps its meaning.

Migration 518 adds two empty tables, `value_lists` and `value_list_values`, and two columns of `form_template_fields`: `source` (`official`, or the kinds of authority) and `list_id`. Everything is written by the writer thread (`form_template.add_list`, `.save_list`, `.delete_list`).

## 3. Out of scope

- Editable MARC frameworks (doc 03).
- Changing what a property means, or creating one.
- A list of the library in place of an official list, and a shorter official list: the value would say less than BIBFRAME does.
- Authorities for the place and the publisher, which become links in a pull request of their own.
- Lists brought from Koha: its authorized values are codes of each installation, and here a value is the text of the record.
- The form of patrons, which has a specification of its own when its turn comes.

## 4. Order of the work

| # | What | Waits for |
|---|---|---|
| 15 | The tables and the page, that the form does not read yet (migration 500): done | this document |
| 16 | The form drawn by the template, "Show all fields", the notice of item 6 and the template each Instance remembers (migration 506): done | 15 |
| 17, 18 | Required and recommended, checked on the server; name and help on the form; the starting value (migration 510): done | 16 |
| 19 | Source of the value, the lists of the library, and one only (migration 518): done | 16 |
| 20 | The suggestions, and the desk | 17, 18 and a librarian |
| 21 | The form and the grid of Items (no migration): done | 16 |
| 22 | A template in a file, to take to another library (optional) | 19 |

The numbers are those of the plan of the study.

## 5. Koha

`koha-tmpl/.../cataloguing/addbiblio.tt`, `C4::Biblio::TransformHtmlToMarc` and `Koha::UI::Form::Builder::Biblio`. We keep one good habit of Koha: a hidden subfield that has a value shows anyway. We do not keep the other: a subfield the framework does not describe leaves the record on saving. Recorded on the oracle on 2026-12-31 (`crates/elzevir/tests/data/koha-frameworks-oracle.tsv`), with what it does of required fields and default values, for pull requests 17 and 18. The differences are [DEV-0103 and DEV-0106](../../known-deviations.md).

## 6. Tests

Of the page: the pure rules (`crates/elzevir-domain/src/form_template_tests.rs`), the buttons of the form (`crates/elzevir-web/src/form_templates/draft.rs`), the tables, the order, the concurrent edit and the counts of the preview (`crates/elzevir-store/tests/form_templates.rs`), and the page through the running server (`crates/elzevir/tests/form_templates_page.rs`).

Of the form: which template opens and the boundary of item 12 (`crates/elzevir-app/src/form_templates_tests.rs`), the sections and what is out of sight (`crates/elzevir-web/src/form_templates/lens_tests.rs`), the choice kept (`crates/elzevir-store/tests/form_templates.rs`), and, through the running server, that with fields hidden and filled saving another changes none of them, nor does the template change an export (`crates/elzevir/tests/form_templates_page.rs`). By keyboard in a browser: `e2e/record-defaults.mjs`.

Of the sources: a list as it is kept (`crates/elzevir-domain/src/value_list.rs`), what is refused and what stays (`crates/elzevir-app/src/form_sources_tests.rs`), how each field is drawn (`crates/elzevir-web/src/form_templates/sources_tests.rs`), and the pages and the refusals through the running server (`crates/elzevir/tests/form_templates_page.rs`).

Of the copies: what is refused and what stays (`crates/elzevir-app/src/form_items_tests.rs`), the grid and the form of a copy through the running server (`crates/elzevir/tests/form_templates_page.rs`), and paste, barcode reading and keyboard in a browser (`e2e/record-defaults.mjs`).

### To come

Creating without a required field, emptying one, and saving an old record without it; an import and a batch pass; everything by keyboard.
