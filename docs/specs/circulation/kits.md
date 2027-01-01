# Kits with counted pieces

> Status: v0, evolution roadmap item `W7-13` ([doc 03](../../architecture/03-reconstruction-strategy.md)), the list of pieces to count, and pieces with a barcode of their own (Koha's `item_bundles`), recorded on the oracle on 2026-12-31. Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 10.

A game, a robotics set or a box of puppets is lent as one Item and comes back in many pieces. Koha asks for a barcode on every piece, and most kits have none. Here the library writes what the kit has ("24 cards, 1 board"), the desk counts it when it comes back, and what is missing stays recorded until it turns up.

## 1. Behavior

### The pieces of an Item

1. **An Item may have a list of pieces.** Each piece has a **name**, of 1 to 200 characters, and **how many** of it there are, from 1 to 9,999. An Item has at most 100, and no two with the same name, whatever the case of the letters.
2. **In BIBFRAME the kit is an Item with parts.** Each piece is a `bf:hasPart` of the Item: a `bf:Item` described in place, with its name as the label and `bf:count` with the number. There is no table of pieces and no mark that says "kit": an Item with one of them is one. A `bf:hasPart` with any other shape (another record, a part described with more than its count) is not a piece to count, and stays as it was when the list is written.
3. **Writing the list** is cataloging, with that permission. It is written on the page of the pieces, one piece to a line, with the number first: `24 cards`. A line without a number is one of that piece, so `2nd manual` is one "2nd manual". The list is written over the one that was read: a change made meanwhile by somebody else is refused, with what was typed kept.
4. **The note of the parts** ([Items](../catalog/item-batches.md), item 19) goes on as it was, free text that comes from Koha's `952$3`. The desk reads the pieces first and the note after them. On export, `952$3` has the note, or the list of the pieces when there is no note; an import that brings that same text back to the Item does not turn it into a note.

### Counting them

5. **The page of the pieces**, `/equipe/circulacao/pecas`, opens with the barcode of an Item. It shows each piece with how many the kit has, how many were missing at the last count and since when, and a field with how many are here now, filled with what is expected. Whoever operates the desk counts.
6. **The count** (`circ.count_pieces`) records, for each piece, how many are missing. Counting more than the kit has is refused, with the piece and both numbers. The count is of the list that was read: when the list changed meanwhile it is refused, and the page shows the new one. A piece missing before and now goes on with the day it was first missed; one that is all here is missing no more.
7. **Nothing else happens by itself.** The Item goes on being lent, no loan changes, and nobody is charged. Whoever decides to charge does it on the patron's account ([account](account.md), items 38 to 42). For whoever has the back office of circulation, the page leads to the Item's page, which names who returned it last where the library keeps that ([LGPD](lgpd.md), item 57). The count does not keep the name of a patron.
8. **At the check-in**, the line tells the pieces, as it tells the parts ([check-in](check-in.md), item 34), then what was already missing before this return, so that the patron is not blamed for it, with the way to count them. With `circulation.loans.confirm_parts` on, the return waits for the desk to say that the parts were looked at, and the way to count is there too.
9. **At the checkout**, the answer tells the pieces and what is missing, so that the next patron leaves knowing it.
10. **A terminal** treats the pieces as the parts of any Item ([SIP2](sip2.md), item 53).
11. **What is missing, together.** Without a barcode, the page lists the Items with a piece missing, by title, 50 to a page with the total, of one branch or of all, by where the Item is: the piece, how many, and since when.
12. **History.** A count shows in the Item's History, with how many pieces were missing. The list of pieces shows there as any change to the record.
13. **An Item that is deleted** keeps what was missing, by its number, which is never given again. When it comes back from the bin, it is as it was. Deleting it for good forgets it.

### Pieces with a barcode

14. **An Item may be kept in a kit.** A box of puppets whose puppets have barcodes is one Item, the kit, with other Items kept in it, of the same title or of any other. An Item is in one kit at most, and an Item with others in it is in none: a kit inside a kit is refused, as in Koha. A kit may have both: Items with barcodes, and the list of pieces to count (item 1).
15. **Putting an Item in** is cataloging, with that permission, on the page of the pieces, by its barcode. Refused, saying which it is: the kit itself, an Item that has others in it, one already in another kit (naming it), one on loan, one a hold is attached to, and anything while the kit is on loan. Koha offers to return the Item that is on loan and to leave its holds aside; here the desk returns it, or cancels the hold, first.
16. **Taking an Item out** has the same permission, and is refused while the kit is on loan. It is lent again by itself at once, with the status it had.
17. **While it is in the kit, an Item goes with it.** It is not lent by itself, fills no hold and is not on the list of holds to pull; the refusal names the kit. Koha gives it a not-for-loan number for this (`BundleNotLoanValue`); here it is a state of its own, and the status of the Item is left alone. The catalog, the OPAC and the terminals show it as not for loan, and as on loan, with the due day of the kit, while the kit is lent. Read at the check-in by itself, it is told to be of its kit, and nothing else happens to it.
17a. **A hold for an Item in a kit** is refused by default, by itself or as the only one of its title, because it would wait for as long as the kit is together. The library may accept it, with `circulation.holds.hold_item_in_kit` under Administration, in the group "Holds": the Item then counts as one that is out, and the hold is served after the Item is taken out of the kit. Koha always accepts it. The choice changes the holds placed from then on; one already in the queue stays.
18. **Counting them.** On the page of the pieces the Items of the kit are read one by one, or marked by hand. Those not read are recorded as missing, with the day, beside the pieces that are counted (items 6 to 9 and 11 are the same for them). One read that is of no kit, or of another, is told and changes nothing: Koha takes it out of the kit it is in without asking.
19. **An Item missing from its kit** stays in it. The kit is lent without it, telling so. When it is read again, at the count or at the check-in, it is missing no more. Nobody is charged and it is not marked as lost by itself, as with the pieces (item 7); Koha marks it with `BundleLostValue`, opens a claim of return and, where the library charges for losses, charges its price.
20. **Deleting.** Neither an Item in a kit nor a kit with an Item in it is deleted; the refusal says so. Take the Item out first.
21. **From Koha.** The switch brings `item_bundles`: each Item in its kit. The not-for-loan number Koha gave it (`BundleNotLoanValue`) does not come, nor does the lost number of one missing (`BundleLostValue`), which comes as missing from its kit since the day it was marked ([migration](../migration/koha-circulation.md), items 35 to 37).
22. **In RDF** the kit has each Item as `bf:hasPart`, by its address, in what the library exports. The public RDF of a record leaves it out, as it leaves out what else is of the desk: an Item of the kit may be one the public does not see.

There is no switch for the kits: they are data of the Item, like its notes. A library without any sees one empty list and no other change.

## 2. Origin in Koha

- `Koha::Item::add_to_bundle`, `remove_from_bundle`, `is_bundle`, `bundle_items_lost`; `circ/returns.pl` (`confirm_items_bundle_return`, `verify-items-bundle-contents-barcodes`), read for part 2. Koha has no count of pieces without barcodes: it has the free text of `items.materials`.

## 3. Parity

`livre` for the pieces without a barcode: Koha has nothing to compare with. The loan, the return, the fine and the holds of a kit are those of any Item. For the Items kept in a kit, `crates/elzevir-domain/tests/data/koha-kits-oracle.tsv` has what Koha (26.05.06, 2026-12-31) refuses and allows, recorded by `tools/koha-parity/item_bundles.pl`.

## 4. Edge cases

1. A piece renamed after it was missed: the piece of the old name is gone from the list, and what was missing of it with it.
2. The number of a piece lowered below what is missing: at most all of them are missing.
3. Two desks count the same kit: the last count stands.
4. A count with everything here, on a kit with nothing missing: nothing changes, and the History says it was counted.
5. An Item without a list: the page says so, and offers to write one to who catalogs.
6. A list emptied: the Item is no kit any more, and nothing of it is missing.

## 5. Deviations

The pieces without a barcode are not in Koha. Of the Items kept in a kit: a missing one is recorded and nobody is charged by themselves (item 19), an unexpected one is left where it is (item 18), and a hold for an Item in a kit is not taken unless the library chooses so (item 17a, DEV-0108).

## 6. Out of scope

- Charging by itself for a missing piece.
- Showing the pieces in the OPAC.
