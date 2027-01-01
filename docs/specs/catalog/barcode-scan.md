# One field for everything: barcode and ISBN scans (v0)

> Status: v0, task 2.8. Basis: [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §6.3 and §20 item 1, [listing](listing.md), [matching](record-matching.md) (ISBN key), [items](items.md), and [creation](record-creation.md). Task criterion: **scanning the ISBN of an existing book opens its grid**.

The most frequent desk task is adding an item to a book the library already has. With the book in hand, the operator scans the back-cover ISBN or an item's barcode in the search field and goes to the correct item grid.

## 1. Behavior

### The rule in one function

1. Listing search (`GET /equipe/acervo?q=`) first goes through the pure app-layer function `listing::scan`, which classifies the text. This function owns the rule and the screen follows it.
2. Only the first page of a search goes through the rule. A request with `from` continues a text search.
3. Treat text as **a code** when it has 1 to 64 characters after trimming and no spaces in the middle. Otherwise, use text search.
4. Decision order for a code:
   1. **An item barcode** (identical character for character): open that item's family and its Instance grid, with the cursor on the item's row.
   2. **Valid ISBN already registered**: open the Instance family and grid. An ISBN is valid when it contains only digits, hyphens, and `X` and the check digit matches (ISBN-10 or ISBN-13 with prefix 978 or 979). The comparison uses the matching key ([matching](record-matching.md)). ISBN-10 and ISBN-13 for the same book match with or without hyphens. If several Instances share an ISBN, use the oldest, as in matching.
   3. **Valid ISBN absent from the database**: run text search normally. For catalogers, open "+ New family" with the ISBN normalized to 13 digits in the identifiers field.
   4. **A serial's cover code** (the EAN-13 that starts with `977`, with or without its add-on; [receiving](../serials/receiving.md), items 31 and 32): the text search runs for its ISSN, as if the ISSN had been typed, so every record of the title is listed, and so are its later pages, filters and facets. The search box keeps the code that was read. An ISSN typed in the box is the text search it always was.
   5. Any other code: use text search as before (accession number, call number, ISBN with an incorrect check digit).
5. Barcode takes precedence because an item barcode can also be a valid ISBN. The item is the more specific result.
5a. **The number of a publication** (`listing::PublicationNumber`, item `W4-12`) is the part of the rule the OPAC shares: an ISBN, as here, or an ISSN whose check digit matches. The OPAC knows no barcode of an item, and opens a record only when it is the only one ([search and record](../opac/search-and-record.md), item 1a).

### Screen

6. A match returns the listing itself with a single family already open and the Instance marked as found. The count says "1 record."
7. Catalogers get the item grid open ([items](items.md), item 17). For a barcode, move the cursor to that item's row. Other users see the expanded family without a grid.
8. The server reports the result in `#families` attributes (`data-scan`, `data-scan-instance`, `data-scan-item`, `data-scan-isbn`). The page script opens the grid or form. JavaScript only acts on the server's decision.
9. If another grid or form has unsaved changes, ask the usual question before switching ([editing](editing.md), item 32).
10. `GET /equipe/acervo/nova?isbn=` returns a new-family form with the ISBN filled in. Apply the same validation and ignore an invalid ISBN. Inheritance from the previous record still applies ([creation](record-creation.md), item 17).

### Read

11. The app layer asks the listing port (`CatalogListing::scanned`) for the code's owner: family head (Hub or Work), Instance, and, for a barcode, item. Read directly from the database using the unique `items.barcode` index and the `match_keys` key. This bypasses the search index, so an item saved a second ago is already findable.

### Operating by code: where the focus rests (W1-19)

These rules hold for the screens that take readings one after another: the patron record's checkout field and the check-in desk, and the staff header that leads to them. They are the first part of the "operate by barcode" field pattern; the result strip, the "already done" answer and the header running the operation in place come with later items of the evolution roadmap.

12. **After any answer, the focus is in the field and the field is empty.** A code that was lent, returned or refused leaves the field; what happened to it is said in the notice lines.
13. **A refusal that asks for confirmation keeps its code in its own line**, next to the "Confirm and lend" button, which carries the code (`op=confirm:<barcode>`). The field is empty and focused. `Enter` in the field lends what is in the field: the next reading never confirms the pending exception, and reading on dismisses it.
14. **The focus never rests on a button while the screen expects a code.** At the check-in desk the button that sets a returned Item aside for its hold is reached with `Tab` or the pointer, gestures a barcode reader does not make.
15. **The header's first reading executes** (interface spec §22 item 2, decision F-07, item `W2-01`). In the Check-in and Renewal scopes the header's form sends the barcode with `POST`, and the server returns or renews the Item at once, at the session's active branch; without scripts the answer is the scope's desk, saying what happened, with its field empty and focused, so the next reading is one operation of its own. A link to `GET /equipe/busca` in those scopes, and the header of an installation without branches, still open the desk with the code in the field and the focus after it, and `Enter` sends it.
16. **The staff home takes a reading without a click**: its initial focus is the header's field, in the first scope the operator may use (interface spec §22 item 7).
17. **A page changed in place** (`prefetch.js`) moves the focus as a full load does: to the field the new page marks with `autofocus`.
18. **A reading that arrives before the answer to the previous one is kept.** With scripts, when the field's form has been sent and the answer has not come, the field is emptied for the next reading; an `Enter` then does not send the form again, which would abandon the answer on its way. The reading is held, in this browser tab only, and sent as soon as the answer shows, one reading at a time, in order. Held readings are dropped after 30 seconds or when the answer is another screen. Half a reading typed when the answer replaces the page continues in the new field. Without scripts the browser sends each `Enter` as it comes, as before.
19. **No shortcut is announced without effect.** A scope or tool that does not exist yet shows no shortcut in its tooltip (interface spec §22 item 6).
20. **The header's result strip** (interface spec §22 item 2, item `W2-01`). With scripts, a reading in the Check-in or Renewal scope is sent as a part of a page (`HX-Request`) and does not leave the screen the operator is on: the server runs the operation and answers with one line, which goes on top of the strip under the header. The line gives the code and what the desk would have said (returned, sent to another branch, fine, hold found, renewed until a date, not on loan, refused with the rule's source), a check-in's with the Item's title and the next step ([check-in](../circulation/check-in.md), items 28 to 32), with the line's own action where there is one (set aside for the hold, look the Item up), reached with `Tab` or the pointer. The field is emptied as the reading leaves and keeps the focus; readings that come before the answer wait in order and go one at a time, so none is lost, joined or sent twice. Under the lines the strip counts the sequence ("2 done, 1 refused"). It is cleared when the operator picks another scope (by click or by `Alt`) or presses `Esc` with the field empty, and only then: a strip that emptied itself after a while could take away a refusal not yet read. **The strip never names the patron**, since the header is on every staff screen, the catalog's included: no name, card number or ID number goes into a line, and what needs the patron (a hold to hand over, a debt) is reached through the patron's record, as before. A scope the account may not use answers with a refused line that says the fact, the permission asked for, where the account's permissions come from and the next step (403). Without scripts, item 15 holds: the answer is the desk.

### Several codes at once (item `W2-18`)

A class, or a box of books read with a portable collector, arrives as a list of barcodes. The list is only a faster way to make the readings: each code is one operation of its own, with the same checks, the same refusal lines and its own History entry as if it had been read alone.

21. **The list is one code per line.** Blank lines are ignored and the spaces around a code are cut. Nothing else separates codes: a space, a comma or a tab inside a line is part of the code.
22. **A list has at most 100 codes.** A longer one is refused whole, before any operation, saying how many it has, the limit and what to do; its text stays where it was, so nothing has to be collected again. An empty list is refused too.
23. **On the patron record**, "Lend a list" opens a field for the list, with its own button. A text of several lines pasted into the barcode field goes to that field, and the focus goes to its button: `Enter` lends the list, and a paste alone lends nothing. The list is lent at the desk branch, with the on-site box of the page and, when it is filled, with the date of "Return by another date" ([checkout](../circulation/checkout.md), item 35).
24. **One result line per code, in the order of the list**, after a line that counts how many were lent. A line gives the code, the title of an Item the patron now has, and what the desk says of that code read alone. A refusal does not stop the codes after it. A refusal that waits for the staff has its own button in the line, which lends that code alone (item 13), or opens its desk exception ([desk exceptions](../circulation/desk-exceptions.md), item 10) for an account that may open one. An Item on loan has no button, because no confirmation lends it ([checkout](../circulation/checkout.md), item 15).
25. **What was not lent stays in the list**, and leaves it when it is lent later on the same record; the rest of the page's operations keep the list. A code the patron already has does not stay. Sending the same list again therefore lends nothing twice: an Item already with the patron answers that they have it, and is neither lent nor renewed.
26. **If the database stops answering in the middle**, what was lent stays lent and the lines say so; the codes not read are named as such and stay in the list.
27. **In the header**, a text of several lines pasted into the field in the Check-in or Renewal scope shows its codes separated by ` · `, and `Enter` sends them one at a time, as readings of item 20: one line of the strip each, here in the order of the list and above what came before. Item 22 holds. While codes of a list wait, the browser asks before leaving for another page. A renewal has no confirmation to stop at, so a renewal list sent twice renews twice, within the rule's limit.
28. **Without scripts** the record's list works the same. The header takes one code at a time, because the browser joins the lines of a text pasted into it.
29. Not covered: a file chosen from the disk (its text is pasted), and a list in the field of the check-in and renewal desks, which take one code at a time; the header takes a list for both.

### Readings and pages sent again (item `W2-07`)

30. **The same reading twice (`W2-07`).** A reader that beeps twice, a book read again from the pile, or a form sent again does nothing the second time and says so, in a neutral line with status 200, never as an error and with nothing to confirm.
    - **Checkout.** The Item is on loan to the same patron and the loan was made in the last 5 minutes: "0001 had already been lent to this patron at 10:02, due 2026-12-20. Nothing was recorded again." A confirmation sent twice gets the same answer. An older loan asks to confirm, as before, and says how to renew it; renewing has a button of its own.
    - **Check-in.** The Item is not on loan and its last loan ended at the same branch in the last 5 minutes: "0001 had already been returned at 10:02. Nothing was recorded again." It is not counted as an in-house use ([check-in](../circulation/check-in.md), item 10). When the readings carry a return date, the second repeats the first when both give the same moment. The rest of the line stays: the hold the Item answers with its button, the transfer, and the next step, so a desk that lost sight of the first answer gets it again.
    - **Renewal.** The staff renewed the loan in the last 5 minutes, and the code is read again at the renewal desk or in the header's Renewal scope: "0001 had already been renewed at 10:02, until 2026-12-20. Nothing was recorded again." No period is added, no renewal counted and no fee charged ([renewal](../circulation/renewal.md), item 13). The button of the loan on the patron's record is not a reading and renews each time.
    - The command says that the reading was made at the staff's desk (`at_desk`). SIP2 terminals, the runs and the replay of a day of Koha do not, and keep Koha's answers.
    - The five minutes are fixed (`elzevir_domain::repeated_reading`): they tell a repetition from another operation and are not a choice of the library.
31. **Reloading never repeats an operation (`W2-07`).** An operation that was done, on the patron's record (checkout, a list of codes, undoing a checkout, renewal, check-in, payment, hold, message, restriction, enrolment, card, merge) or at the check-in and renewal desks, answers `303` to its own page. What it said waits in the staff session, on the server, for the next opening of that page, and shows once; the address says nothing of it. Reloading opens the page again, without the lines. The section of the record the operation belongs to is in the address, so a reload stays in it.
    - A refusal, or a checkout that waits for a confirmation or an exception, did nothing: it answers at once, with status 422, and sending it again asks the same.
    - A list of codes that lent something goes through the redirect with its lines and with what was not lent, still in the list. A reload lends nothing again and opens the record without them, so what is left of the list is sent, or copied, before reloading. A list that lent nothing did nothing, and answers at once.
    - The return date mode of the check-in desk stays through the redirect and goes back to "Now" on a reload, as when the operator leaves the screen ([check-in](../circulation/check-in.md), item 26).
    - One page keeps one answer, the last one, and a session keeps eight. A session that ended meanwhile gets the answer directly.
    - The header's result strip is a part of a page and is not sent again by a reload (item 20).

### The answer in the place of the desk (`T-CONF-01`)

32. **Between two pages nothing typed is lost.** While one page gives way to the next, the browser drops what a reader types: a reading made in that moment lost its first characters, or its `Enter`. With scripts, a desk whose form carries `data-earlier-readings` sends the reading without leaving the page and puts the answer in the place of the desk, as prefetched links do; the field of the new page has the focus and the half reading at once. This holds for check-in, renewal, transfers, holds waiting for pickup, the course reserves, and the patron's record. The other buttons of those forms still go by the browser. So does a reading made while something typed elsewhere on the page is not saved, for the browser to ask before losing it. **What was not read stays in sight**: when the server does not answer, when the session ended, and when the refusal has a page of its own (a permission taken away, a page open since before signing in), the desk stays and a line says so with the code, and the way to sign in where that is what is missing. The readings held after it go on.
33. **The earlier readings of the sequence stay under the last one**, the newest first, with how many they are: each with its code, what was said, and its own action (setting an Item aside for its hold), except what waited for a confirmation, which the next reading dismissed (item 13). They live in the page only: opening another screen or loading it again starts another sequence. Without scripts each reading has a page of its own.
34. **The held reading goes by the form's own button.** The patron's record has, before the field, buttons that belong to other forms (ending a message, lifting a restriction). A reading held on a record with one of them was put in the field and never sent; it goes by the first button of the form itself, as `Enter` does.
35. **A screen that looks one code up** (the status of an Item, the loan simulator) keeps the code in the field, chosen whole, so that the next reading takes its place. Its field carries `data-scan-look`.

## 2. Origin in Koha

- Catalog search by barcode and ISBN: `catalogue/search.pl` (`bc` and `nb` indexes), which shows results. A single result opens the detail (`catalogue/detail.pl`).
- ISBN normalization: `C4::Koha::NormalizeISBN` and `GetVariationsOfISBN`.
- "Add item": `cataloguing/additem.pl?biblionumber=`.
- List of codes: `circ/circulation.pl` with `batch` (`BatchCheckouts`, off by default). `BatchCheckoutsValidCategories` names the patron categories whose record shows that tab.

## 3. Parity

`livre` (interface and search). Intentional difference: Koha opens the record detail. Elzevir opens the item grid directly, where the work happens.

The list of codes is always available: it lends nothing that reading the codes one by one would not, so there is no preference to turn it on. `BatchCheckoutsValidCategories` is not kept for the same reason: in Koha it hides the tab, and each Item of any category can still be lent alone; what limits a category here is its loan rules, which every code of the list goes through.

Items 12 to 19 have their proof in `e2e/operate-by-code.mjs`, with a simulated barcode reader, and in `crates/elzevir-web/tests/`.

Items 21 to 28 have theirs in `crates/elzevir-app/src/code_list.rs`, `crates/elzevir/tests/loan_refusal_lines.rs` (`code_list`) and `e2e/operate-by-code.mjs`, with 30 codes.

Items 30 and 31 have theirs in `crates/elzevir/tests/operate_by_code/repeated.rs` and `crates/elzevir-store/tests/in_library.rs`, and the reload in a browser in `e2e/operate-by-code.mjs`.

Items 32 to 34 have theirs in `e2e/operate-by-code.mjs` (`bursts`), and 32 to 35 in every desk through `e2e/screen-conformance.mjs`.

Tests: `crates/elzevir-app/src/listing.rs` (decision rule, case by case), `crates/elzevir-store/tests/listing.rs` (barcode and ISBN-10/13 lookup on oracle records), and `crates/elzevir-web/tests/staff_catalog.rs` (page attributes and form with ISBN).

## 4. Out of scope for this version

- External drafts (Z39.50, SRU, AI) for an ISBN absent from the local database: Phase 4, behind `DraftSource` (interaction spec §17).
- Duplicate warning when entering an existing ISBN inside the new-family form (§6.3 item 5). Today a scan in search resolves it before the form opens.
- Opening the grid of a serial's record, or receiving an issue, from the search field: issues are received on the serials' own screen ([receiving](../serials/receiving.md), section 12).
