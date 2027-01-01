# What the library expects of a record (v1)

> Status: v1. Evolution roadmap item W3-15: the rules, their preview, the marks the database keeps, where the staff see them, what waits for the cataloger, and what the library's Koha required. Basis: [complete BIBFRAME](complete-bibframe.md), [editing](editing.md), [bibliographic model](bibliographic-model.md) and [policy choices](../operations/policy-choices.md). Task criterion: **turning a rule on shows how many records miss it before saving; filling the field takes the record off the list with no manual reindexing; no rule hides a field or stops a save.**

## 1. The rules

1. **A rule names a property.** The library says which properties it expects of every record. A rule is an entity (Work, Instance or Item) and one property of the ontology that applies to it, and it asks for **at least one value**. It says nothing about which value is right.
2. **A rule marks, and nothing else.** It never hides a field, never stops a save, never changes what the public sees and never changes a record. The form keeps every property ([complete BIBFRAME](complete-bibframe.md), items 24 to 26). Hiding a field or refusing a save belongs to a [record template](record-templates.md), when the library makes one ([ADR 0050](../../adr/0050-record-templates.md)); a rule of this specification goes on marking only. What a template requires or recommends is marked here too, in the records it is for (record templates, item 9a): the list, the filter and the marks are one, and the page of the rules shows only the library's own.
3. **The program brings no rule.** A new library expects nothing beyond what the model already requires. The rules are the library's own.
4. **What a rule may name.** Every property of the ontology for the entity, except:
   - what a record always has, since a rule about it could mark nothing: the title of a Work or an Instance; the links between a Work, its Instances and their Items; and an Item's branch, status and policy;
   - the cover (`coverArt`): it is looked for, not cataloged, and the records without one already have [their own list](covers.md);
   - `provisionActivity` as a whole. Publication is asked for by its parts, as the form shows it: `provisionActivity.date`, `provisionActivity.place` and `provisionActivity.agent`.

   `hasItem` is a property like any other: a library may expect every Instance to have a copy. Hubs take no rule: they gather Works and are not cataloged on their own.
5. **When a record has it.** The value counts wherever the model keeps it: in the field of its own or as a statement of the ontology. A text of blanks is no value. The host an Instance names in "Contained in" counts as its `partOf`. The three parts of the publication count only when transcribed in their own fields: a coded country or year brought from MARC is not what the form shows as place, publisher and date.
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

## 4. Where the marks show

16. **On the block.** Who catalogs sees "missing 2" on a block whose record misses two expected properties: the Work's block counts the rules about the Work, the Instance's the rules about the Instance, and the stack of Items the rules about Items together with `hasItem`. The mark names the properties, also for who cannot see the pointer's hint. A block that misses nothing shows nothing. On a closed family each edition says, as text, how many properties its record misses, those of its Work included.
17. **The mark leads to the field.** On a Work or an Instance it opens the block's form with the focus on the first field that misses a value, in the order of the form, and every such field says the library expects it. On the Items it opens their grid. The mark is a button, reached by `Tab`.
18. **Saving the block reads the marks again**, from the database: filling the last field takes the mark off with no reload.
19. **The filter of the staff search.** "To fill in" is a menu of the strip ([facets](facets.md), item 18), offered while there is a rule: any expected property, or one of them. In the address it is `incomplete=any` or a rule as the page of item 12 writes it (`incomplete=obra:subject`). It narrows like one more filter: it combines with the text, the rows of the advanced search, the other filters, the ranges and the order, and the facets count what is left. On the page of the rules, the count beside each rule in force leads to its records.
20. **The database decides, not the index.** The records are read from `quality_misses` at the time of the search, and the index only finds them among the rest. A record filled a moment ago is off the answer though the index still has to read it. Measured on 100,000 records on 2026-12-22 (index alone, release build): the page and the facets take 1.4 ms when 1,000 records are incomplete and 55 ms when all of them are, the day a rule marks the whole catalog.
21. A rule that is not in force, or a name that is no rule, is ignored, as an unknown filter is. While a rule is still being read (item 8), the strip says that the answer is of what was read so far.
22. The public search, the API and the protocols never read the filter: what the library still has to do is not the public's business.

## 5. What waits for the cataloger

23. **Lines of the Catalog hub.** Under "Pending" ([interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md), section 22, item 19) who catalogs sees two lines about this spec, each only while its list has records:
    - **incomplete records**, which opens the staff search with "To fill in: any expected property" (item 19);
    - **titles received that wait for cataloging**, which opens the list of item 25.

    Both counts are read from the database when the page opens, and each is the size of the list its line opens.
24. **What enters the list of titles received.** A title enters when the library receives its first copy, on an order ([receiving](../acquisitions/receiving.md), item 23a) or by accepting it from a gift or an exchange ([gifts](../acquisitions/gifts.md), item 22a; asked for by Paulo on 2026-12-24): no other order line of the same record was received before, no other title given was accepted as it, and the record has no Item that came another way. A copy still on order has not arrived, so it does not count. An order or a gift usually starts from a short description, and this is the moment the book is on the cataloger's desk. One more copy of a title already in the collection does not enter, since its record was cataloged when the first one came. Neither does a line that pays for a subscription, whose record the serials work already uses. What `migrate-koha` brings does not enter either: those receipts are the library's past.
25. **The list.** `/equipe/acervo/a-catalogar` ("Titles received to catalog", hub Catalog, cataloging permission) shows them fifty to a page, the one that waits longest first: the title, which opens its record in the catalog, the day it was received (for a gift or an exchange, the day it was accepted, which is the day of acquisition of its Items), and what it misses of what the library expects.
26. **How a title leaves.**
    - **By itself**, when the library expects something of a record and the record misses nothing of it: filling the last field is enough, and nobody has to say it. A title that arrives complete never shows.
    - **By hand**, with "Cataloging done" beside it. This is the only way in a library that has no rule, since nothing else says when a record is good enough there. It is a line of the record's History.
    - With the record, when it goes to the bin; restoring the record does not bring it back to the list.
    - When the receipt is undone, or a title given is put back to wait, and nothing else received or accepted of the record is left.

    A rule turned on later brings back a title that left by itself and misses the new property, as it brings any other record to the first line. A title dismissed by hand does not come back.
27. **Neither the order nor the gift writes the list.** Receiving and accepting write a fact in the effect queue, "first copy received", and the catalog reacts to it in the same transaction ([decisions](../../architecture/05-implementation-decisions.md), section 6, rule 4). Undoing writes the opposite fact. The list names no vendor, price, donor or patron.
28. **Pressing the button twice**, or on a title that left meanwhile, writes nothing and says that the title is no longer on the list.
29. **What the queue does not gather yet.** Records created at the desk have a list and a line of their own, because they leave it by a person's decision and not by being complete ([minimal record](../circulation/desk-record.md), items 14 and 15). The imports to review have their own line in the hub already. Possible duplicates, the proposals of the capture station and the errors the public reports have no line: the first is computed over the whole catalog each time its list opens, the second is handled at the station, and the third does not exist yet.

## 6. What Koha required

30. **Read as a suggestion.** The frameworks of the Koha a library leaves say which MARC fields a record must have. The report before the switch lists them ([what stays in Koha](../migration/koha-left-behind.md)), and the page of the rules reads the latest one: each required MARC21 field becomes the rule that asks for the same, `082$a` the classification, `260$c` the date, `952$o` the call number. **None is turned on.** The library had one set for each framework and has one here, so the suggestion adds them all up.
31. **On the page**, above the form, "From your Koha" names the properties not in force yet, by entity, and offers to mark them. That opens the page with them marked over the rules in force, and the preview of item 13 already read; nothing is saved until the person saves. The section is gone once every suggested rule is in force, and a library that never came from Koha does not see it.
32. **What suggests nothing.**
    - What every record has, whatever the library expects (item 4): the Leader, the control fields, `040`, the title, and an Item's branches and type. That is all the framework of a new Koha requires, so a library that never changed it sees no suggestion.
    - A field no rule answers for, which the section names so that nobody thinks it was covered: a kind of note (`504$a`), since a rule about notes is met by any note; an indicator or a subfield that is a detail of the value; and a local field.
    - A Koha in UNIMARC, told by the title it keeps in `200`: the same numbers mean other things there, and `switch-from-koha` reads MARC21.
33. **Broader than the field, never narrower.** A property gathers what MARC spreads over several fields, so `100$a` suggests a contribution, which an entry in `700` also meets, and `020$a` suggests an identifier, which an ISSN also meets.

## 7. What the library asks of who catalogs

The marks of sections 1 to 6 never stop a save. These two choices of the library do. The library changes them under Administration > Policy choices > Cataloging ([policy choices](../operations/policy-choices.md), item 145).

34. **One inventory number, one Item** (`technical.cataloging.unique_inventory_number`; Koha: `UniqueItemFields`). While it is on, no Item gets the inventory number another Item has. **A new library starts with it on** (Paulo, 2026-12-31): the installation saves the choice, as if the library had answered it, and it is turned off on the same page. A library that exists keeps what it has, which is off unless it chose otherwise. The switch from Koha brings Koha's own answer. The barcode is unique in every library, in the database, and is no choice.
35. **Where it is checked.** In the grid of Items, on each row that changes its number or is new: the cell is refused when another Item has the number, unless that Item lets go of it in the same save, and when two rows have it. In a change of a list of Items: the first Item takes the number, and each of the others is left out with the reason. An Item that keeps the number it had is never refused, so one that shared a number before the rule can still be edited. Where an order, a receipt, a title accepted without a purchase or an arrived issue makes Items, the whole is refused, before any Item is made, when another Item has the number typed or when more than one copy would get it; an issue that has its Items already makes no other, so its number is not looked at. A line copied to another basket leaves the number with the Item that has it.
36. **What it does not refuse.** The preview counts the Items that share their number with another one today; they stay as they are. An import, the switch from Koha, restoring from the bin and undoing write the number each Item had: refusing there would lose an Item for a number. The preview shows them the next time it is opened.
37. **Only authorities the catalog has** (`technical.cataloging.existing_headings_only`; Koha: `RequireChoosingExistingAuthority`). While it is on, who catalogs chooses the contributions and the subjects of a Work among the authorities the catalog has. A heading that would create an authority is refused, and nothing of what was sent is written: in the forms of a new record, a part, another edition or a related Work, in an edit, when an authority is linked to a Work, when an authority gets another name in one Work, and in the brief record of an order or of a gift. In a batch, the records that would need the new authority are left out and counted. An uncontrolled subject comes from no list, so it stays free. A heading the Work already has stays, whatever else changes.
38. **Who and what still brings authorities in.** Accounts that change the catalog's policy choices create them as before. A heading approved from an authority source brings its identifier and enters. Imported records, copy cataloging, the switch from Koha and the minimal record of the desk bring the headings they have: the desk lends the book now, and the cataloger reviews the record later ([minimal record](../circulation/desk-record.md), item 15).
39. **On the screen.** The suggestions no longer offer to create the typed name to who cannot; the search of the authority sources stays. A refused heading is told beside its row, by name, with what to do: choose one of the suggestions, or ask who may create it.
40. **How it differs from Koha.** Koha makes the field read-only in the browser and checks nothing when the record is saved; here the write checks. Koha applies it to every account, and an authority is created on the authorities' pages by who has that permission; here an authority is born with the first record that names it, so the permission over the catalog's policies takes that place.

## 8. Out of scope

- A rule by content or carrier type ("sound recordings need a duration"). It needs a condition beside the property; the first version asks the same of every record.
- A rule about the value: a format, a list, a minimum number of subjects.
- Required fields that stop a save, as in Koha (item 2).

## 9. Source in Koha

- `marc_subfield_structure.mandatory` and `marc_tag_structure.mandatory`: a field a framework requires. `cataloguing/addbiblio.pl` marks it in the form, and the check runs in the browser before the form is sent, so that a record that comes by import or through the API is never held to it. The suggestion of section 6 reads both.
- `marc_subfield_structure.defaultvalue`: the default values of a new record are in [creating from the screen](record-creation.md), items 37 to 46.
- `UniqueItemFields`: columns of `items` that `acqui/check_uniqueness.pl` looks for when an order or a receipt makes Items; the page asks before it sends, and no other way in is checked. `RequireChoosingExistingAuthority`: `Koha::UI::Form::Builder::Biblio` makes a field linked to an authority read-only in the forms of a record and of an order.
- Koha keeps no list of the records that miss a required field, nor of the titles received that wait for cataloging.

## 10. Parity

`livre`: configuration and interface. Intentional differences: the rule cites the ontology and not a MARC tag; there is one set and not one per framework; the rule marks and never blocks, except the two choices of section 7; and it holds for every record, whichever way it came in.

Tests: `crates/elzevir-domain/src/quality.rs` (what a rule may name), `crates/elzevir-store/tests/quality_rules.rs` (each kind of place a value lives in, the marks after every way of changing a record, slices, removal, refusals, and the preview against what saving marks) `crates/elzevir/tests/quality_rules_page.rs` (the page, its preview, refusals, permission and History; the marks of the blocks, the filter and the form through the server), `crates/elzevir-web/src/incomplete.rs` (every property a block may miss has its field in the form) and, in the browser, `e2e/quality-marks.mjs`.
