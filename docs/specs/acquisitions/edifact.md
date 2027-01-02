# EDIFACT with vendors (v0)

> Status: v0, evolution roadmap items `W7-07`, parts 1 to 4, and `W7-08`, parts 5 and 6 ([doc 03](../../architecture/03-reconstruction-strategy.md)). Decision: [ADR 0045](../../adr/0045-edifact-at-the-boundary.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 8. Based on Koha 26.05.06.

Some vendors exchange quotes, orders, answers and invoices with a library as EDIFACT files. Part 1 is the codec: the crate `elzevir-edifact`, which turns the bytes of a file into messages with their lines, and segments back into text. It knows nothing of baskets, funds or records, and touches no disk and no network. Part 2 is the module with its first screens: the connections with vendors, the codes of the library, and the messages that are received, kept and looked at. Part 3 is the order of a basket as an EDIFACT file. Part 4 is what the response of a vendor does to the lines of the orders. Part 5 makes a basket of a quote, and part 6 receives by an invoice.

## 1. Behavior

### The file

1. **A file** has one interchange or more, one after the other. Each goes from its header (`UNB`) to its trailer (`UNZ`), with messages in between, each from `UNH` to `UNT`. One that does not end refuses the whole file, for part of it did not arrive. Koha takes the part that arrived, which for an invoice is money and stock.
2. **The marks** that cut the text are those of the first line (`UNA`), or the usual ones without it. Marks that are letters or digits, or the same twice, are refused. Koha refuses a file with no first line, or with other marks.
3. **Characters.** Bytes that are valid UTF-8 are read so, whatever the header says, and the rest is Latin-1, which is how Koha reads everything. A header that names another set (Cyrillic, Greek) is read all the same, with a warning.
4. **Ends of line** are no part of the text, wherever they are. A mark after the release character is plain text, also after an escaped release character, which Koha mistakes (`??+`).
5. **Limits:** 8 MiB a file, 300,000 segments, and 200 elements a segment and components an element. Over any of them the file is refused, and the refusal names the limit.
6. **A segment out of its place**, such as a line of no message, refuses the file and says which one it is.
7. **Warnings.** What a file says of itself and is not so is told, and the file is read: the number of messages, of segments and of lines, a reference that closes other than it opened, and an amount or a quantity that is no number. A message with a warning is never applied without somebody looking (ADR 0045, decision 2). Koha counts nothing.

### The message

8. **What it is:** a quote (`QUOTES`), an order (`ORDERS`), the response to one (`ORDRSP`), an invoice (`INVOIC`) or another one, with the kind and the number of the document, and whether it is the original, the same again, a cancellation, a change, a refusal or an acceptance.
9. **Dates** are kept as written and read as days: that of the message, of the tax, and the last one of a quote. What is no day of the calendar is no date.
10. **Who buys and who sells**, by their codes, the number of the library's order, and the currency.
11. **The delivery** is the sum of what is charged for it, and no more. Koha adds up every amount before the lines, and so takes the tax and the packing for it.

### The line

12. **The product:** every number that comes, each with its kind. Koha reads the first of each segment.
13. **The title** is described by the codes of the trade (`050` the title, `010` and `011` the author, `120` the publisher). A text in several pieces is joined as Koha does: with nothing between the two pieces of a segment, and a space between segments.
14. **Quantities** by what each is: offered, ordered, invoiced, sent, still to come. A part of a copy is no quantity.
15. **Money** is in whole millionths of the currency, as on the order lines, and never goes through a floating number. Both decimal marks are read, and no mark between thousands.
16. **Prices and amounts** keep what each is, so that the one with tax is never taken for the one without.
17. **Each copy** has what the vendor was told of it: branch, fund, location or collection, kind, shelfmark, barcode. Segments of the same copy are put together. A code that is not known is left aside.
18. **Notes** keep what they are about, and the code with its list, which says why a line is not there or what was done with it.

### Writing

19. **Segments are written** with the usual marks, which are escaped within a text, and with nothing for the empty parts at the end. An end of line in a text becomes a space; Koha takes it out, which joins two words.
20. **The envelope** has both sides with who gives their codes, the day and the hour, a reference, and whether it is a test. The writer counts segments and messages.
21. **The same input gives the same text**, always: no number is drawn, and the clock is not read. Who sends gives the reference, so that a second try is the same order (ADR 0045, decision 4). Koha draws a new one each time.
22. The header says the character set, and who sends the text encodes it.

### The module (part 2)

23. **It is born off**, as every new module. While it is off its addresses answer as if they did not exist, and its permissions are not on the profiles page. It is not switched off while a message waits for somebody, and the refusal says how many do. What was kept stays.
24. **Two permissions.** `edi_messages` receives messages, reads them, and says what was done with each. `edi_connections` keeps the connections and the codes of the library. Koha has one for both, `acquisition.edi_manage`, and the switch gives both to who has it.

### The connections (part 2)

25. **A connection** is with one vendor of the registry and says: a description, the vendor's code and who gives it (`14` EAN, `31B` SAN, `91` the vendor, `92` the library), which messages come from it (quotes, responses, invoices), and whether it is on. Koha: `vendor_edi_accounts`, `admin/edi_accounts.pl`.
26. **The code belongs to one connection**, because it is by the code that a message finds its vendor. Koha lets two accounts have the same and takes one of them. Capital and small letters are the same.
27. **Removing.** A connection that has messages is not removed, and the refusal says how many: it is switched off, and its messages stay. Koha deletes them with it. A vendor with a connection is not removed either.
28. **The codes of the library** are those a vendor knows it by: one for the whole library, one for each branch, or both, each with who gives it. They are saved as one list. A branch has one code, and no code is there twice. Koha: `edifact_ean`, which lets a branch have several and asks which one at every order.

### The messages (part 2)

29. **Receiving** is by sending the file on the page. The file is read whole first (items 1 to 7): one that cannot be read keeps nothing, and the refusal says what is wrong with it and what to ask of the vendor. It also comes by a folder (items 78 to 82).
30. **What is kept** is each message of a kind that comes from the connection of its sender, with the file as it came. The others are left out, each with its reason: a sender that no connection has, a connection that is off, a kind that does not come from it, a kind that is none of these, or a message that came before. A file with nothing to keep is refused with those reasons.
31. **A message that came before** is known by its sender, its interchange, its number and its kind (ADR 0045, decision 3), whatever the name of the file. The day it came is told. Koha knows it by the name of the file alone.
32. **The list** has the messages from the newest, by how each one stands: waiting, dealt with, or set aside. It says the vendor, the kind, the number of the document, the lines, and whether something does not add up.
33. **The page of a message** says what it is, from whom, for which order, and each line with what the vendor says of it, in words: the codes of the trade for what was done with a line and why are spelled out. Above it all is what does not add up, and whether it is a test, or is for a code that is none of the library's. The file is there as it came.
34. **How a message stands.** It waits until somebody says that it was dealt with, which for a quote or an invoice is done by hand today, or that it is not to be used, with a reason that is asked for and kept. Either can be taken back. Koha hides a message that is deleted and keeps no reason.
35. **History.** What was done to a connection and to a message is in its History. The bytes of a file are in no line of it.
36. **Nothing is applied yet.** A message changes no order, no fund and no stock in this part, and its page says so.

### The order of a basket (part 3)

37. **A connection says whether orders go by it**: not at all, which is how each one starts, as a test, or for real. One connection of a vendor takes its orders, and a second one is refused and names the first. Koha takes whichever account it finds first. A connection may take orders and receive nothing.
38. **It also says how the order is written** (ADR 0045, decision 5): whether its number is the number of the basket or its name (Koha: `po_is_basketname`), and what goes for each copy as sequence (`LSQ`) and as sublocation (`LSL`): nothing, the shelving place or the collection. Koha has the last two for the whole library (`EdifactLSQ`, `EdifactLSL`); two vendors may ask for different things.
39. **Making the order** is on the page of the basket, for who may manage it, with the module on and a connection of its vendor that takes orders. The basket is closed first, and making the order is a step of its own: closing never does it (decision 4). Koha closes the basket and sends in one click.
40. **It is refused**, with the reason and what to do, when: the basket is open; no line of it is ordered; the library has no code for it; its lines have more than one currency; or the number is the name of the basket and the name has more than 35 characters, which is the room there is, or is that of another basket of the vendor. Of these Koha refuses the last one only.
41. **Who buys** is the code of the branch that pays for the basket, or that of the whole library when the branch has none. Koha asks which code at every order.
42. **The lines** are those ordered and not yet received, as in the order by e-mail. Each has: the number of the title (ISBN-13 or EAN, then the ISBN-10 or the ISSN), the author, the title, the publisher and the year, how many copies, each copy by itself, the note for the vendor, the list price, and the number of the order line, which the vendor sends back. A title with no number goes with its description, and the page says how many went so. The number of thirteen digits goes in the line itself (`LIN`), where the standard has its place, and the other one beside it (`PIA`); Koha puts the ISBN beside, and leaves the line without one. A price of zero is written, as in Koha.
43. **Each copy** says the fund, the branch, the kind of Item, the sequence, the sublocation and the shelfmark, as far as they are known: from the Items the line made on ordering, then from the branches it was shared out among, then from the branch of delivery of the basket. A branch, a kind, a shelving place or a collection goes by the code it had in Koha, which is what the vendor has in its tables, or by its name in a library that did not come from Koha. For a line whose Items are made on receiving, Koha also tells the item type of the record and its class as the shelfmark. They are not told here: a record has no kind of Item, and a class without the rest of the shelfmark would go on the labels that a vendor prints.
44. **What Koha leaves out and here goes:** the note of the basket for the vendor, at the top of the order, and the currency, when the library has currencies. Notes are cut between words in pieces of 70 characters, which is the room there is; Koha writes one piece of any length. A price has as many decimals as it was typed with, and two at least.
45. **Characters.** The text goes in Latin-1, which is what the header says. Typographic quotes, dashes and the like become the plain ones. An order with a letter that Latin-1 does not have goes in UTF-8, and its header says so. Koha says Latin-1 always and writes UTF-8.
46. **The order is kept**, and asking for it again gives the same file, to the last byte (item 21). The number of the interchange is that of the order kept, so the vendor sees a second try for what it is. When the basket was opened and changed after that, or the connection, the page says so, and another order is made only when it is confirmed: the vendor takes it for a new one.
47. **It is downloaded** from the page of the basket, and sent to the vendor as was agreed with it. A connection with a folder puts it there by itself (item 83). Otherwise nothing leaves the library, and the page says so.
48. **What stays.** A connection with orders is not removed, as one with messages (item 27). A basket may still be deleted as before, and its orders stay without it. Each order is in the History of the basket.

### The response to an order (part 4)

49. **Which line.** A line of a response is about the order line whose number it gives back (`RFF+LI`, which item 41 wrote). It counts only when the order line is in a basket of the vendor that sent the message. Koha takes the number as it comes, from whoever sent it, so a wrong number cancels the order of another vendor.
50. **Looked over first.** While a response waits, its page says under each line what applying it does: cancels the order line, keeps what the vendor says, or nothing, and why: it names no order line, or one of another vendor, cancelled before, or received whole. Koha applies a response by itself when it arrives.
51. **Applied whole, by a person.** One button does what the page says, in one transaction: all of it, or nothing. It takes the permission of the messages, and managing each basket it changes, as by hand; a basket of somebody else refuses it all and is named. A message marked as a test, one that waits no more, and one where no line changes anything are refused. Koha applies a test like any other.
52. **Once.** A message that was applied is dealt with, says so, and neither waits again nor is applied again. What is to be undone is undone in the basket.
53. **What is kept of a line** is what the vendor last said of it: what was done (accepted, a change, not found), why, in words, and the day it will be there. The page of the basket shows it beside where the line stands, as Koha does (`suppliers_report`), and the reports have it. Koha keeps the reason and the day only; what the vendor wrote in words is kept here too. A later response takes the place of the one before, as in Koha.
54. **A line that the vendor cancelled** (action 2) is cancelled as by hand ([orders](orders.md), item 19): its Items are deleted unless something keeps them, which is told with their number, the suggestion it came from waits again, and the record stays. The reason is what the vendor said, cut at the length a reason has. As in Koha, except that Koha tells of an Item that stays only in the log of the server.
55. **Nothing else of a line is changed**: neither its quantity, nor its price, nor its expected day. Somebody who agrees with a change that the vendor asks for makes it in the order.
56. **History.** Applying is in the History of the message and of each basket it changed.
57. **The switch from Koha** brings what vendors had said of each order line, in the words Koha kept.

### The quote (part 5)

58. **A basket of the quote.** The page of a quote that waits offers "Make the basket". It makes an open basket of the vendor with a line for each title and fund, and leaves it for somebody to look over, as any basket. Koha makes it by itself when the quote arrives.
59. **The name** of the basket is that of the library's order, when the connection numbers its orders by name (item 38) and the quote names one; else the number of the quote, or the name of the file when it has none. Koha: the order, or the name of the file. Another basket of the vendor with that name is told.
60. **The title** is looked for in the catalog by the numbers of the line, an ISBN by both its lengths. When more than one record has it, the oldest is used, as in Koha, and the page says so. When none has, a record is made with what the line says of the title, as when a line is typed ([orders](orders.md), item 12). A line with neither a record nor a title cannot be applied. Koha makes a record without a title.
61. **The copies** are those described one by one, or as many as the line says, all as the one described, or with nothing said of them. When the line says a number and describes another, it cannot be applied. Koha orders those described and writes an error. A copy that does not say its branch, its kind, its place, its collection or its shelfmark has those of the copy before it in the line, as in Koha.
62. **The fund** of each copy goes by its code, among those of the open budgets that the person may order from. The copies of a line with different funds make a line for each, as in Koha. For a copy with no fund, or with one that is not found, the page asks for a fund, once for them all; Koha leaves the copy out. The limits of a fund do not stop it, as in Koha: the basket is open and is looked over, and its page shows what each fund has.
63. **The Items**, when the basket makes them on ordering, take what is said of each copy: the branch, the kind, the place or the collection by what the connection says of each (item 38), and the shelfmark. Each goes by its code in Koha or by its name, as item 43 writes them. A branch and a kind are asked for on the page, once, for the copies that have none or one that is not known. A copy may also name a rotation (`LRP`), and its Item goes on it at the first stage ([rotation](../circulation/rotation.md)), as in Koha. A place, a collection or a rotation that is not known is left empty, and the page says which. Koha drops the copy for the first, and says the others. The Item has the price of the line once it is received, as every Item on order; Koha gives it the price of the quote at once.
64. **The price** is the one for information (`AAE`), or else the one before tax and discount (`AAB`), as in Koha. The discount and the tax are the vendor's of the registry; a price with all of it in (`AAF`) is the unit price. Koha writes it as the expected cost, and its totals and funds count the same. Without a price the line is uncertain. The currency is that of the message, and one that the registry does not offer refuses the quote.
65. **The notes** for the library go to the note of the line, and the others to the note for the vendor, as in Koha.
66. **What the vendor calls each line** in the quote (`QLI`, or `SLI`) and the number it gives the title are kept with the order line, and go back to it in the order (item 42), as in Koha. A connection may say that an order that answers a quote is marked so (`22V`), which vendors of the British standard ask for (Koha: the standard `BIC`). A line that is received in parts keeps them in each part.
67. **Whole, or nothing**, in one transaction. Each line has a box, and what is not picked is not ordered. A line that cannot be applied is not picked, and says why. Koha makes what it can, and the rest is in a list of errors.
68. **Once**, as a response (item 52). A test is not applied (item 51). The page of the message has the way to the basket.

### The invoice (part 6)

69. **Receiving by the invoice.** The page of an invoice that waits says under each line which order line it is about, how many copies wait there, and what applying does. "Receive" makes the invoice in Acquisitions and receives its lines, whole or nothing, in one transaction, as by hand ([receiving](receiving.md)). Koha receives by itself when the message arrives, with no transaction: an error in the middle leaves half of it.
70. **The invoice** has the number of the document, its day as the day it was sent, the day of the tax or else its own as the day of the bill, and the delivery (item 11). The fund of the delivery is one that the connection says, as in Koha (`shipment_budget`). One with the same number of the same vendor is told before.
71. **Each line** receives the copies invoiced, or else those of the line, of the order line whose number it has, when it is of the vendor. It cannot be applied when it names none, when the order line is cancelled, received whole, of an open basket, or of a basket of another vendor, or when it has more copies than wait. Koha receives more than was ordered, and lines of any vendor.
72. **The price of a copy** is the amount of the line by its copies: with tax (`128`, or else the amount without it, `203`, and the tax, `124`), or without it, whichever the vendor's invoices have in the registry. Without amounts, it is the price of the line (`AAA`). The tax rate is the one the line says, or that of the order line. In another currency, the amount goes as the invoice has it, and the registry converts it.
73. **The day received** is that of the document, as in Koha, and the page lets the person say another one.
74. **The Items** that wait for the line and are of the branch said of each copy are received; when none of that branch is left, or no branch is said, the first ones left. A barcode that the vendor put in a copy is given to its Item, when it has none and no other has it; if another does, it is told and the copy goes without. When the basket makes its Items on receiving, they are made with what is said of each copy, as in item 63. Koha makes none then.
75. **The suggestion** that a line came from is available, as in Koha, and who made it is told, as by hand.
76. **A document that is not an invoice**, such as a credit note, or one that cancels an invoice, is not applied. Koha takes any for an invoice.
77. **Once**, as the quote. To undo it, each receipt is undone in the invoice, as by hand.

### Files that come and go by themselves (part 7)

78. **A connection says how files go**: by hand, which is how each one starts, or by a folder. By a folder it has a name of its own, of letters without accents, digits, `-` and `_`, that no other connection has. The server's file says where the folders are (`edi_folder` of `[acquisitions]` in `elzevir.toml`); without it the page says that the server has no folder, and nothing comes or goes. A page never takes an address of the server's disk. Koha: `file_transports`, whose local kind takes any address.
79. **Inside the folder of a connection** there are three, which Elzevir makes: `in`, where what the vendor sends is put, `done`, where a file goes once it was taken, and `out`, where orders are put. Whatever takes them from there to the vendor, such as a program of the vendor's or a synchronized folder, is the library's.
80. **When.** Every hour, while the module is on and a connection that is on uses a folder, and when somebody asks for it on the page of the tasks ([tasks](../operations/tasks.md)). Koha: `misc/cronjobs/edi_cron.pl`, when the library puts it in its `cron`.
81. **What is taken from `in`** is every file there but those that are hidden or that end in `.tmp`, `.part` or `.filepart`, and those changed in the last minute, which may still be being written. Koha takes those that end in `.CEQ`, `.CEI` and `.CEA` only; a vendor that calls them anything else had to change. At most 200 go in a round, the oldest first; the rest go in the next. A link to somewhere else is not followed.
82. **Taking a file** is receiving it (items 29 to 31), as if it was sent on the page. When each message of it was kept, or had come before, it goes to `done`; if one of that name is there, it takes a number. Otherwise it stays in `in`, is told on the page of the connection with the reason, and is tried again at each round: a file that was cut is taken once the whole of it comes, and one of an unknown sender once the connection is there. Koha marks it as taken before it reads it, and what was wrong is in the log of the server.
83. **An order that is made** for a connection with a folder waits to go, and the page of the basket says so. At the next round it is put in `out` with the name it is downloaded by, under a name that says it is being written and then its own, and the page says the day it went. Closing a basket sends nothing (item 39). Orders made while the connection was by hand do not go by themselves.
84. **The same file again.** A round that stops between putting a file and noting it puts the same file again at the next, to the last byte and under the same name, and the vendor knows it by the number of the interchange (item 46). When another order was made of the basket before the first went, only the last one goes. A connection that is turned off, or back to "by hand", holds what waits.
85. **What could not be done** is on the page of the connection: the folder cannot be opened, a file cannot be read, is too large or has a message that is not kept, a file cannot be moved, an order cannot be written. It goes away by itself once it is solved. The line of the run in the history of the tasks has how many files went and came, and how many were left.

### Applying by itself (part 7)

86. **It is a choice for each connection and kind of message** (ADR 0045, decision 2), and starts as no. Koha makes the baskets of quotes and applies responses by itself always, and receives invoices by itself unless the library says otherwise (`EdifactInvoiceImport`).
87. **What is applied by itself** is a message that waits, that is not a test, where nothing warns, and of which every line does something: for a quote, every line can be ordered, with each fund, branch and kind said, and every code known; for an invoice, every line can be received and no barcode is of another Item; neither has the name or the number of another; for a response, every line names an order line that waits. Any other stays as it is, for a person to look over, and its page says why, as ever. A quote makes an open basket (item 58).
88. **In the name of somebody.** What is applied needs a person for the baskets, the funds and the History. It is who last saved the connection with that choice on, whose name is on its page, and it is done with the permissions that person has at the time. When they are not enough, or the person has left, nothing is applied and the page of the connection says so; another person saves it to take their place. The History says that it was Elzevir, in the name of that person. Koha records nobody.
89. **The order of the basket of a quote** can be made by itself as well, when the connection takes orders and the library says so: the basket is closed and its order made, as by hand (items 39 to 46), and it goes at the round. When either is refused, the basket stays as it was, for a person. Koha: `auto_orders`, which does it even with nothing looked over and, like here, not when the name of the order is that of another.
90. **When.** At the round of item 80, after what came was taken, and for what was sent on the page too. A connection by hand may apply by itself.

## 2. What was read in Koha

- `Koha/Edifact.pm` (`new`, `segmentize`, `service_string_advice`, `message_array`), `Koha/Edifact/Segment.pm`, `Koha/Edifact/Message.pm`, `Koha/Edifact/Line.pm` (`_parse_lines`, `_format_item_description`, `extract_gir`, `moa_amt`, `pri_price`), and the service segments and `encode_text` of `Koha/Edifact/Order.pm`.
- Part 2: `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`, `acqui/edifactmsgs.pl`, `acqui/edimsg.pl`, and the tables `vendor_edi_accounts`, `edifact_ean`, `edifact_messages` and `edifact_errors`.
- Part 3: `Koha/Edifact/Order.pm`, `create_edi_order` of `Koha/EDI.pm`, and `edi_close_and_order` of `acqui/basket.pl`.
- Part 4: `process_ordrsp` of `Koha/EDI.pm`, `coded_orderline_text`, `availability_date` and `action_notification` of `Koha/Edifact/Line.pm`, `cancel` of `Koha/Acquisition/Order.pm`, and the column `suppliers_report` on `acqui/basket.tt`.
- Part 5: `process_quote`, `quote_item` and `_create_bib_from_quote` of `Koha/EDI.pm`, and `GetBudgetByCode` of `C4/Budgets.pm`.
- Part 6: `process_invoice`, `receipt_items`, `transfer_items` and `_get_invoiced_price` of `Koha/EDI.pm`.
- Part 7: `misc/cronjobs/edi_cron.pl`, `Koha/Edifact/Transport.pm`, `Koha/File/Transport/Local.pm`, and the end of `process_quote` of `Koha/EDI.pm`.
- Tests: `t/Edifact.t`, `t/Ediordrsp.t`, `t/EdiInvoice.t`, `t/Ediorder.t`, and the files of `t/edi_testfiles/`.

## 3. Proof

- `crates/elzevir-edifact/tests/koha.rs`: a quote, a response and two invoices, all invented, give what `Koha::Edifact` itself took from the same files, value by value. `tools/koha-parity/edifact_read.pl` recorded it with the modules of Koha 26.05.06; it opens the files it is given, with no database and no network, so it needs no instance. Class **N3** for reading.
- The same test compares any folder named in `ELZEVIR_EDIFACT_SAMPLES`. Koha's 13 sample files name real books and sellers and are not copied here. Run on 2027-01-01: 11 give the same. `INVOICE.CEI` has a second interchange with no trailer and is refused (item 1). In `ordrsp3.CEA` a typographic apostrophe ends no segment, and Koha takes `3’GIR` for a quantity, where here it is a warning (item 7).
- `crates/elzevir-edifact/tests/reading.rs`: a file cut at every character is refused; counts, references and amounts that are wrong are told; other marks, no first line and Latin-1 give the same; whatever is written is read back (`proptest`).
- `fuzz/fuzz_targets/edifact.rs`: any bytes.
- Part 2, class **N2**: `crates/elzevir-store/tests/edi.rs` (the same file twice, the same message in another file, a file with nothing to keep, a code taken, a connection with messages) and `crates/elzevir/tests/edi_pages/` (the pages from end to end). What has no rule of Koha's to compare with has no oracle.
- Part 3, class **N2**: `crates/elzevir-edifact/tests/writing.rs` (what is written is read back), `crates/elzevir-app/src/edi/order.rs`, `crates/elzevir-store/tests/order_lines/edi_orders.rs` (the same order twice, a basket that changed, one connection for the orders of a vendor, each refusal with nothing kept) and the pages.
- Parts 3 and 4 against Koha, class **N3**: `crates/elzevir-app/tests/koha_edifact_order_oracle.rs`. `tools/koha-parity/edifact_order.pl` had the test Koha write the order of two invented baskets (Items made on ordering, and on receiving) and take an invented response; all of it was undone, and nothing was sent. The orders say the same, apart from what items 41 to 46 say is different, and the response does the same to each of the five lines.
- Part 4, class **N2**: `crates/elzevir-store/tests/order_lines/edi_responses.rs` (a line cancelled and one told of, a line of another vendor, the whole refused for one basket, a second time) and the pages.
- Parts 5 and 6, class **N2**: `crates/elzevir-app/src/edi/quote.rs` and `invoice.rs` (what each line says, the price of a copy by each amount), `crates/elzevir-store/tests/order_lines/edi_quotes.rs` (a title found and one made, two funds, the Items with their places, what is missing, the order that answers, a refusal with nothing kept), `crates/elzevir-store/tests/order_lines/edi_invoices.rs` (Items that wait and Items made now, barcodes, each reason a line is not received, a fault in the last line, a credit note) and `crates/elzevir/tests/edi_pages/purchases.rs`.
- Parts 5 and 6 against Koha, class **N3**: `crates/elzevir-store/tests/order_lines/edi_purchases_oracle.rs`. `tools/koha-parity/edifact_purchases.pl` had the test Koha make the basket of an invented quote (three copies of two funds, a price with all of it in, a title made from the line, a fund that nobody has) and receive its invoice (the tax apart, a part of a line, a barcode twice, a line of no order); all of it was undone. The fifteen values of each order line, the six of each Item and the invoice are the same, apart from what items 62 to 64 say is different.
- Part 7, class **N2**: `crates/elzevir-app/src/edi/exchange.rs` (the name of a folder, what is applied), `crates/elzevir/src/edi_folder.rs` (a root that is not there, files being written, a link, a name that was there, a size), `crates/elzevir-store/tests/order_lines/edi_files.rs` (only the last order goes, a folder of one connection, the module off, in whose name, a permission lost) and `crates/elzevir/tests/edi_pages/files.rs` (a quote put in the folder comes out as an order, a file that was cut and then came whole). What applying does is what the parts before prove.

## 4. Out of scope

- All the orders of a basket group at once, as Koha does from its page: it comes with the last part of `W7-08`.
- The transport by SFTP: the last part of `W7-08`.
- Groups of messages (`UNG`), which the book trade does not use: they are read as if they were not there.
- Two messages with the same numbers and not the same content: the second is not kept, as item 31 says. A vendor that starts its numbers again has to be told.
