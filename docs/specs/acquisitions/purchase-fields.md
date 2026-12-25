# The library's own fields on a purchase

> Status: v0. Item `W4-14` of the evolution roadmap, part 4 (functional reference: the `additional_fields` of `aqbasket` and `aqinvoices` in Koha).

A public purchase carries numbers that belong to the institution: the number of the process, of the commitment of the money, of the price register. The library creates the fields it needs, fills them on each basket or invoice, and finds the purchase by them. None comes with Elzevir, and no rule of a city, a state or a country is in it: a number is a text the library types.

## 1. Behavior

### The fields

1. A field belongs to the **baskets** or to the **invoices**, and that never changes. It has a **name** of 1 to 256 characters, unique among the fields of its place (Koha: `fields_uniq`); a **kind**: a text of up to 255 characters, a date, or a choice from a list; whether it is **repeatable**, holding up to 20 values; and whether it is **searchable**. Each place has at most 50 fields.
2. A list has 1 to 200 options, each with a label of 1 to 256 characters, unique in the field, in the library's order. A value is the option itself, so a new label shows on every purchase that has it.
3. The page `/equipe/aquisicao/campos`, linked from the Administration hub and from the page of baskets, lists the fields with how many purchases fill each, and creates, saves and deletes them. Who works with baskets changes the fields of baskets; who holds `invoices` changes those of invoices. The writer applies the change only to the version the person read.
4. A change is refused, with the reason on the page, when the name is empty, too long or taken; when the list has no option, too many, or an empty, long or repeated label; when the kind changes while a purchase has a value; when **repeatable** is turned off while a purchase has two values; and when an option in use is removed. Koha has none of these guards but the name's.
5. A field that purchases fill is not deleted, and the refusal says how many. Koha deletes the field with all its values.

### The values

6. Who may change a basket (orders, item 4), or holds `invoices` for an invoice, fills its fields on a page of its own, linked from the page of the basket or invoice. The link and the page exist only when the library has fields for that place. A closed basket and a closed invoice are filled too, because the commitment's number often comes later, as in Koha.
7. The page of the basket or invoice shows the values among its facts, to everyone who may open it. A field with no value is not shown there.
8. A text is trimmed, and an empty box is no value. The same value twice in a field counts once. A repeatable field shows its values and one empty box more. A refused form comes back with what was typed and the field marked.
9. Saving replaces all the values of that basket or invoice and gives it a new version, so two people who fill it at the same time do not undo each other: the second is told to look again.
10. Deleting a basket or an invoice deletes its values.
11. **Merging invoices** joins their values. When a field that takes one value has different values in the invoices, or a repeatable one would pass 20, the merge is refused, saying so, so that no commitment number is lost in silence. Koha drops the values of the invoices merged.
12. **History.** Filling shows in the History of the basket or invoice, with who and when.

### Search

13. The values of the searchable fields enter the acquisitions index. The search of order lines has a box for them, which finds the lines of the baskets that have every word typed; the box appears once the library has a searchable field for baskets. The words box of the invoice list finds invoices by them, together with the number, the vendor and the records.
14. A number is found with or without its punctuation: `23000.012345/2026-11` is found by `012345/2026` and by `23000012345202611`.
15. Making a field searchable or not, or giving an option a new label, brings the index up to date with it.

### From Koha

16. `switch-from-koha` brings the additional fields of `aqbasket` and `aqinvoices` and their values, after the baskets and invoices. A field with `authorised_value_category` becomes a list with the category's values in their order, by their description; with more options than a list takes, or none, it becomes a text. A value that is no longer in the category becomes an option with its own text. A field marked not repeatable that has two values in one purchase comes as repeatable. So no value is lost to a rule of Koha's.
17. A field the library already has with the same name in the same place is used, and a purchase that has a value in it keeps its own: running the switch again brings nothing twice. The report counts the fields, the values that came, and those left out by reason: the purchase did not come, or the value does not fit the field that was already there.
18. The additional fields of order lines, and of what is not a purchase, stay in the list of [what does not come](../migration/koha-left-behind.md).

## 2. Edge cases

1. The field was deleted while a form was open: refused, and the form comes back without it.
2. The basket or invoice was deleted while the form was open: the page answers that it does not exist.
3. A list's option was deleted while the form was open: the field is refused as not of its list.
4. A date that is not one is refused on its field.
5. A form with more boxes than the fields take is refused whole.

## 3. Origin in Koha

Koha 26.05.06: `admin/additional-fields.pl`, `Koha::AdditionalField`, `Koha::Object::Mixin::AdditionalFields` (`set_additional_fields`), `acqui/basketheader.pl`, `acqui/invoice.pl`, `acqui/histsearch.pl` and `acqui/invoices.pl` (the searchable ones).

## 4. Parity

Not a parity area.

## 5. Out of this version

- Fields on order lines (`aqorders`), which in Koha also copy a MARC field (`marcfield`). The item covers baskets and invoices.
- A basket with no line is not in the acquisitions index, so its fields do not find it. It is on its vendor's page.
- The fields as columns of the basket's spreadsheet and in the reports.

## 6. Undoing the migration

Undoing the migration drops the fields and their values. The baskets and invoices stay as they are.
