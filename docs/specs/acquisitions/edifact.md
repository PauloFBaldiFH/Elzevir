# EDIFACT with vendors (v0)

> Status: v0, evolution roadmap item `W7-07`, parts 1 and 2 ([doc 03](../../architecture/03-reconstruction-strategy.md)). Decision: [ADR 0045](../../adr/0045-edifact-at-the-boundary.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 8. Based on Koha 26.05.06.

Some vendors exchange quotes, orders, answers and invoices with a library as EDIFACT files. Part 1 is the codec: the crate `elzevir-edifact`, which turns the bytes of a file into messages with their lines, and segments back into text. It knows nothing of baskets, funds or records, and touches no disk and no network. Part 2 is the module with its first screens: the connections with vendors, the codes of the library, and the messages that are received, kept and looked at. The order that goes out and what a response does are the next parts.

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

29. **Receiving** is by sending the file on the page. The file is read whole first (items 1 to 7): one that cannot be read keeps nothing, and the refusal says what is wrong with it and what to ask of the vendor. Folders and SFTP come with `W7-08`.
30. **What is kept** is each message of a kind that comes from the connection of its sender, with the file as it came. The others are left out, each with its reason: a sender that no connection has, a connection that is off, a kind that does not come from it, a kind that is none of these, or a message that came before. A file with nothing to keep is refused with those reasons.
31. **A message that came before** is known by its sender, its interchange, its number and its kind (ADR 0045, decision 3), whatever the name of the file. The day it came is told. Koha knows it by the name of the file alone.
32. **The list** has the messages from the newest, by how each one stands: waiting, dealt with, or set aside. It says the vendor, the kind, the number of the document, the lines, and whether something does not add up.
33. **The page of a message** says what it is, from whom, for which order, and each line with what the vendor says of it, in words: the codes of the trade for what was done with a line and why are spelled out. Above it all is what does not add up, and whether it is a test, or is for a code that is none of the library's. The file is there as it came.
34. **How a message stands.** It waits until somebody says that it was dealt with, which today is done by hand in the basket or in the invoice, or that it is not to be used, with a reason that is asked for and kept. Either can be taken back. Koha hides a message that is deleted and keeps no reason.
35. **History.** What was done to a connection and to a message is in its History. The bytes of a file are in no line of it.
36. **Nothing is applied yet.** A message changes no order, no fund and no stock in this part, and its page says so.

## 2. What was read in Koha

- `Koha/Edifact.pm` (`new`, `segmentize`, `service_string_advice`, `message_array`), `Koha/Edifact/Segment.pm`, `Koha/Edifact/Message.pm`, `Koha/Edifact/Line.pm` (`_parse_lines`, `_format_item_description`, `extract_gir`, `moa_amt`, `pri_price`), and the service segments and `encode_text` of `Koha/Edifact/Order.pm`.
- Part 2: `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`, `acqui/edifactmsgs.pl`, `acqui/edimsg.pl`, and the tables `vendor_edi_accounts`, `edifact_ean`, `edifact_messages` and `edifact_errors`.
- Tests: `t/Edifact.t`, `t/Ediordrsp.t`, `t/EdiInvoice.t`, `t/Ediorder.t`, and the files of `t/edi_testfiles/`.

## 3. Proof

- `crates/elzevir-edifact/tests/koha.rs`: a quote, a response and two invoices, all invented, give what `Koha::Edifact` itself took from the same files, value by value. `tools/koha-parity/edifact_read.pl` recorded it with the modules of Koha 26.05.06; it opens the files it is given, with no database and no network, so it needs no instance. Class **N3** for reading.
- The same test compares any folder named in `ELZEVIR_EDIFACT_SAMPLES`. Koha's 13 sample files name real books and sellers and are not copied here. Run on 2027-01-01: 11 give the same. `INVOICE.CEI` has a second interchange with no trailer and is refused (item 1). In `ordrsp3.CEA` a typographic apostrophe ends no segment, and Koha takes `3’GIR` for a quantity, where here it is a warning (item 7).
- `crates/elzevir-edifact/tests/reading.rs`: a file cut at every character is refused; counts, references and amounts that are wrong are told; other marks, no first line and Latin-1 give the same; whatever is written is read back (`proptest`).
- `fuzz/fuzz_targets/edifact.rs`: any bytes.
- Part 2, class **N2**: `crates/elzevir-store/tests/edi.rs` (the same file twice, the same message in another file, a file with nothing to keep, a code taken, a connection with messages) and `crates/elzevir/tests/edi_pages/` (the pages from end to end). What has no rule of Koha's to compare with has no oracle.

## 4. Out of scope

- The text of a whole order, compared with Koha's: part 3. Applying a response: part 4. Quotes and invoices in Acquisitions, and the transport: `W7-08`.
- Groups of messages (`UNG`), which the book trade does not use: they are read as if they were not there.
- Two messages with the same numbers and not the same content: the second is not kept, as item 31 says. A vendor that starts its numbers again has to be told.
