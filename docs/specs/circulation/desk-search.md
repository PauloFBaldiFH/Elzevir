# From the barcode box to the catalog (v0)

> Status: v0, item `W2-10`, PR 3 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [checkout](checkout.md), [policy choices](../operations/policy-choices.md), [barcode scan](../catalog/barcode-scan.md) and [search](../catalog/search.md). Based on Koha 26.05.06.

A label can be torn, missing or unreadable. When the library chooses so, a text typed in the barcode box of the patron's record that is no Item's barcode is looked for in the catalog, and the Items found are offered to lend, with no need to leave the patron.

## 1. Behavior

1. **The choice.** `circulation.desk_search.item_barcode_fallback_search` (Koha: `itemBarcodeFallbackSearch`, off by default), yes or no, in the group "Search at the desk" of the [choice registry](../operations/policy-choices.md). Off, the box answers that no Item has the barcode, and nothing else.
2. **When it searches.** Only at the checkout of the patron's record, and only when the checkout was refused because no Item has the barcode. A code that belongs to an Item is never searched, whatever its refusal. A code that is a patron's card is not searched either: it leads to that patron ([interface](../../UI_BIBFRAME_INTERACTION_SPEC.md), §24.4). A [list of codes](../catalog/barcode-scan.md) does not search: each code with no Item has its own refusal. Check-in, the renewal desk, holds, on-line patron services, SIP2 and the API do not search (Koha: `circ/circulation.pl`; the other screens do not read the preference).
3. **What it searches.** The words typed, in the staff's search of the whole catalog, hidden records included, best first (Koha: `kw=<text>`). An ISBN finds its records. The first ten records are read, as in Koha.
4. **What it offers.** Each Item with a barcode of these records, in the order of the records and, within one, of the barcodes: title, author, barcode, call number, inventory number, branch and what keeps it from being on the shelf, if anything. At most a hundred Items are listed. When the catalog has more than the list shows, the answer says how many Items and records there are and links to the catalog with the same words.
5. **Lending from the list.** Each Item has a "Lend" button, which checks out that barcode with the rules, confirmations and refusals of any checkout, at the same branch and with the on-site box as it was. Items on loan, lost or otherwise not on the shelf are listed too, with their state, as Koha does; the checkout decides.
6. **Nothing found.** The answer says that no Item has the barcode and that the catalog has nothing with the text either. When records match but none has an Item with a barcode, it says so and links to the catalog.
7. **The box.** While the choice is on, the hint of the box says that it takes words too (Koha: "Enter item barcode or keyword"). After the answer the box is empty and has the focus, so the next scan is not lost.
8. **A failure of the search** does not change the checkout's answer: the refusal shows as with the choice off, followed by a line that says that the catalog could not be searched now.
9. **The switch from Koha** saves the value the library had. **History:** a change of the choice shows in the History of the settings; a search writes nothing.

## 2. Edge cases

1. Choice off, unknown code: only the refusal, and no search.
2. Choice on, code of an Item on loan to another patron: the usual confirmation, no search.
3. Choice on, empty box or only spaces: only the refusal.
4. Choice on, a title with three Items, one without a barcode: two are offered.
5. A record with more than a hundred Items (a periodical): the first hundred, the total said, and the link to the catalog.
6. The Item chosen is refused (a debt over the limit): the refusal of the checkout, with its confirmation or exception, and no search.
7. The Item was deleted between the list and the button: its barcode is unknown, so the answer is a new search for it.
8. A text with characters that mean something in HTML or in an address: shown and linked as typed.

## 3. Origin in Koha

- `circ/circulation.pl` ("Fix for bug 7494: optional checkout-time fallback search for a book"); `circulation.tt` (the window "Barcode not found. The following items were found by searching" and the hint of the box).

## 4. Differences

- **The list is on the page**, below the refusal, and not in a window behind the button "Show matching titles": one step fewer, and the box stays free for the next scan.
- **At most a hundred Items**, with the total said; Koha lists every Item of the ten records.
- **The words are the staff's search** of Elzevir, not Koha's query language: `kw=` and the other index names are not read in the box.
