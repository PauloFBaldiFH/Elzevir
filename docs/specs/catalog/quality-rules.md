# What the library expects of a record (v1)

> Status: v1. Evolution roadmap item W3-15, part 1: the rules, their preview and the marks the database keeps. Basis: [complete BIBFRAME](complete-bibframe.md), [editing](editing.md), [bibliographic model](bibliographic-model.md) and [policy choices](../operations/policy-choices.md). Task criterion: **turning a rule on shows how many records miss it before saving; filling the field takes the record off the list with no manual reindexing; no rule hides a field or stops a save.**

## 1. The rules

1. **A rule names a property.** The library says which properties it expects of every record. A rule is an entity (Work, Instance or Item) and one property of the ontology that applies to it, and it asks for **at least one value**. It says nothing about which value is right.
2. **A rule marks, and nothing else.** It never hides a field, never stops a save, never changes what the public sees and never changes a record. The form keeps every property ([complete BIBFRAME](complete-bibframe.md), items 24 to 26).
3. **The program brings no rule.** A new library expects nothing beyond what the model already requires. The rules are the library's own.
4. **What a rule may name.** Every property of the ontology for the entity, except:
   - what a record always has, since a rule about it could mark nothing: the title of a Work or an Instance; the links between a Work, its Instances and their Items; and an Item's branch, status and policy;
   - the cover (`coverArt`): it is looked for, not cataloged, and the records without one already have [their own list](covers.md);
   - `provisionActivity` as a whole. Publication is asked for by its parts, as the form shows it: `provisionActivity.date`, `provisionActivity.place` and `provisionActivity.agent`.

   `hasItem` is a property like any other: a library may expect every Instance to have a copy. Hubs take no rule: they gather Works and are not cataloged on their own.
5. **When a record has it.** The value counts wherever the model keeps it: in the field of its own or as a statement of the ontology. A text of blanks is no value. The three parts of the publication count only when transcribed in their own fields: a coded country or year brought from MARC is not what the form shows as place, publisher and date.
6. **A record is an Instance.** It is incomplete when a rule about it, about its Work, or about any of its Items finds no value:
   - a rule about a **Work** marks every Instance of that Work, and filling the Work's field clears them all;
   - a rule about an **Item** marks the Instance while at least one of its Items misses the property. An Instance with no Items misses nothing there.

   Each rule counts once per record, however many Items miss it.

## 2. The marks

7. **Kept in the database.** The table `quality_misses` holds one row for each record and each rule it misses. It is written by the transaction that writes the record, so it is right the moment the change commits, and no index takes part in it. Whatever command changed the record (the form, the item grid, a batch, a merge, a move, an import, a restore from the bin), the rules are read again for the records that command announces as changed.
8. **A new rule reads the catalog in slices**, so that a large collection does not hold the desk. Saving reads the first 10,000 records in the same transaction, which is the whole of most libraries. The server reads the rest in the background, 10,000 at a time, and the circulation desk writes between one slice and the next. A rule still being read says so on the page, and its count is of what was read so far. A server stopped half way goes on from where it was. A record changed meanwhile is read at once, wherever the slice is.
9. **A rule removed** takes its marks with it, in the same transaction. A rule kept through a save keeps its marks: only the new ones read the catalog.
10. **A record in the bin** is not in the catalog and has no marks. Restoring it reads the rules in force then. So it is with a [merge](record-merge.md): the record that goes leaves its marks, the one that stays is read again with what it received, and undoing the merge reads both.

## 3. Changing the rules

11. **Saving replaces the whole set at once**, with the version the person read (a set changed meanwhile is refused), needs the catalog policy permission, and is logged in the history of the rules. A property that takes no rule (item 4) is refused, and nothing is written.
12. **The page** `/equipe/admin/qualidade` ("What the library expects of a record", hub Administration, catalog policy permission) offers every property of item 4, by its name in the interface language, under the entity and in the sections of the record form, so that who catalogs finds it where they fill it. A section with a marked property starts open. Above, how many records are incomplete now. Beside each rule in force, how many records miss it.
13. **The preview** says how many records would be incomplete under the marks, out of how many, and how many miss each marked property, before anything is saved. It reads the catalog with the same conditions that saving uses, so it cannot say other than what saving does. A rule that would mark the whole collection is seen here first.
14. **Refusals** write nothing, keep the marks on the page and say what to do. Leaving the page with marks not saved asks first.
15. **History.** Each save is a line of `/equipe/admin/qualidade/historico`: who, when, and how many properties are expected of a record from then on. The background slices of item 8 are not lines: nobody decided them.

## 4. What comes in later parts of the item

- The mark on the record's block, which takes the person to the first field that misses a value, and the filter of the staff search (part 2).
- The cataloger's queue under Pending in the Catalog hub (part 3).
- Default values of a new record, and the fields Koha's framework required, read as **suggested** rules that nobody turns on but the library (part 4).

## 5. Out of scope

- A rule by content or carrier type ("sound recordings need a duration"). It needs a condition beside the property; the first version asks the same of every record.
- A rule about the value: a format, a list, a minimum number of subjects.
- Required fields that stop a save, as in Koha (item 2).

## 6. Source in Koha

- `marc_subfield_structure.mandatory` and `marc_tag_structure.mandatory`: a field a framework requires. `cataloguing/addbiblio.pl` marks it in the form, and the check runs in the browser before the form is sent, so that a record that comes by import or through the API is never held to it.
- `marc_subfield_structure.defaultvalue`: part 4.
- Koha keeps no list of the records that miss a required field.

## 7. Parity

`livre`: configuration and interface. Intentional differences: the rule cites the ontology and not a MARC tag; there is one set and not one per framework; the rule marks and never blocks; and it holds for every record, whichever way it came in.

Tests: `crates/elzevir-domain/src/quality.rs` (what a rule may name), `crates/elzevir-store/tests/quality_rules.rs` (each kind of place a value lives in, the marks after every way of changing a record, slices, removal, refusals, and the preview against what saving marks) and `crates/elzevir/tests/quality_rules_page.rs` (the page, its preview, refusals, permission and History).
