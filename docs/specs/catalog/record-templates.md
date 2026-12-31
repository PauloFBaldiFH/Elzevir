# Record templates

> Status: v0, plan. No code reads it yet. Basis: [ADR 0050](../../adr/0050-record-templates.md), findings FRAME-1 to FRAME-5 of the cataloging study (Paulo, 2026-12-31). It changes [complete BIBFRAME](complete-bibframe.md), items 24 and 25, and [what the library expects](quality-rules.md), item 2, from the pull request that turns each part on.

A record template ("modelo de cadastro") lets the library choose what the cataloging form shows for a thesis, a book or a record, without changing what the record can keep.

## 1. Behavior

### What a template has

1. A name, a description, and **when it is used**: for Works of a class, a content type or a mode of issuance, or only when somebody picks it. When nothing matches, or two match equally, the form is "Complete".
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

### What protects the record

4. **"Show all fields"** is on the form for whoever may catalog, in every template, with the number of fields.
5. **"Complete"** is the form of today. It cannot be changed, turned off or deleted.
6. **A hidden field with a value** is named in a notice at the end of the block, with a button that opens it. Saving something else sends nothing about it, so it keeps its value.
7. **Changing the template** of a record changes the screen only: no new version of the record and no line in its History.
8. **Required** refuses, on the server, to create without a value and to remove the last one. The refusal names the field, the template and the next step. A record that already lacked the value is saved and marked as incomplete, in the list that exists.
9. **Recommended** marks and never refuses.
10. **Imports, batches, merges, undo, the API and the protocols** are never refused by a template. The record comes in and is marked.
11. **A list** does not refuse a value the record already had. It shows it as "not on the list".
12. **The boundary.** The modules that map MARC and write RDF do not depend on templates, and a test checks it: with any template, a save that changes nothing leaves every export as it was, byte for byte.

### Who manages them

13. The page "Record templates" is under Administration, in the screen registry, with the permission to manage the catalog's settings. It creates, copies, orders, turns on and off, and deletes. Moving a section or a field has "up" and "down" buttons that work by keyboard.
14. Before saving, a preview says how many records use the template, how many have values it does not show, and how many miss a required field.
15. Two people editing the same template: the second is told, and nothing is overwritten. Every change is in the History.
16. **Suggestions**, all off: book, thesis, serial, audiovisual, article or chapter, and quick cataloging. The library copies one, changes it and turns it on. Their fields wait for a librarian's review.
17. **Turning templates off** returns every form to "Complete" and changes no record.

### What it takes in

18. **Default values.** A template has its own starting values. The sets of today go on where there is no template. A starting value stays marked until somebody confirms it, as today.
19. **What the library expects.** Each rule gains "of which template", and those of today are for every record.
20. **The minimal record of the desk** uses the template marked as quick, when there is one, and is otherwise as today.

## 2. Storage

Tables for the templates, when each is used, their sections and their fields, and an optional template on each Instance that only remembers which form to open and is in no export. The migration defines them, with the numbers free at the time. Everything is written by the writer thread.

## 3. Out of scope

- Editable MARC frameworks (doc 03).
- Changing what a property means, or creating one.
- The form of patrons, which has a specification of its own when its turn comes.

## 4. Order of the work

| # | What | Waits for |
|---|---|---|
| 15 | The tables and the page, that nothing reads yet (migration) | this document |
| 16 | The form drawn by the template, "Show all fields" and the notice of item 6 | 15 |
| 17 | Required and recommended, checked on the server (migration) | 16 |
| 18 | Name, help and starting value | 16 |
| 19 | Source of the value, and one only (migration) | 16 |
| 20 | The suggestions, and the desk | 17, 18 and a librarian |
| 21 | The form and the grid of Items | 16 |
| 22 | A template in a file, to take to another library (optional) | 19 |

The numbers are those of the plan of the study.

## 5. Koha

`koha-tmpl/.../cataloguing/addbiblio.tt`, `C4::Biblio::TransformHtmlToMarc` and `Koha::UI::Form::Builder::Biblio`. We keep one good habit of Koha: a hidden subfield that has a value shows anyway. We do not keep the other: a subfield the framework does not describe leaves the record on saving. This is what its source says; the scenarios of pull requests 16 to 18 record it on the oracle before the deviation is registered.

## 6. Tests to come

The main one is of pull request 16: with three fields hidden and filled, saving another changes none of them. Then: changing the template does not change an export; without templates the form is the one of today; creating without a required field, emptying one, and saving an old record without it; an import and a batch pass; everything by keyboard.
