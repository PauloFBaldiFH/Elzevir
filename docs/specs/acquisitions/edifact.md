# EDIFACT with vendors (v0)

> Status: v0, evolution roadmap item `W7-07`, part 1 ([doc 03](../../architecture/03-reconstruction-strategy.md)). Decision: [ADR 0045](../../adr/0045-edifact-at-the-boundary.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 8. Based on Koha 26.05.06.

Some vendors exchange quotes, orders, answers and invoices with a library as EDIFACT files. This part is the codec: the crate `elzevir-edifact`, which turns the bytes of a file into messages with their lines, and segments back into text. It knows nothing of baskets, funds or records, touches no disk and no network, and nothing in the system calls it yet. The connections with vendors, the review of a message and the order that goes out are the next parts, and the module that turns them on comes with the first screen.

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

## 2. What was read in Koha

- `Koha/Edifact.pm` (`new`, `segmentize`, `service_string_advice`, `message_array`), `Koha/Edifact/Segment.pm`, `Koha/Edifact/Message.pm`, `Koha/Edifact/Line.pm` (`_parse_lines`, `_format_item_description`, `extract_gir`, `moa_amt`, `pri_price`), and the service segments and `encode_text` of `Koha/Edifact/Order.pm`.
- Tests: `t/Edifact.t`, `t/Ediordrsp.t`, `t/EdiInvoice.t`, `t/Ediorder.t`, and the files of `t/edi_testfiles/`.

## 3. Proof

- `crates/elzevir-edifact/tests/koha.rs`: a quote, a response and two invoices, all invented, give what `Koha::Edifact` itself took from the same files, value by value. `tools/koha-parity/edifact_read.pl` recorded it with the modules of Koha 26.05.06; it opens the files it is given, with no database and no network, so it needs no instance. Class **N3** for reading.
- The same test compares any folder named in `ELZEVIR_EDIFACT_SAMPLES`. Koha's 13 sample files name real books and sellers and are not copied here. Run on 2027-01-01: 11 give the same. `INVOICE.CEI` has a second interchange with no trailer and is refused (item 1). In `ordrsp3.CEA` a typographic apostrophe ends no segment, and Koha takes `3’GIR` for a quantity, where here it is a warning (item 7).
- `crates/elzevir-edifact/tests/reading.rs`: a file cut at every character is refused; counts, references and amounts that are wrong are told; other marks, no first line and Latin-1 give the same; whatever is written is read back (`proptest`).
- `fuzz/fuzz_targets/edifact.rs`: any bytes.

## 4. Out of scope

- The connections with vendors, the codes of the branches, the messages kept and their review: part 2. The text of a whole order, compared with Koha's: part 3. Applying a response: part 4. Quotes and invoices in Acquisitions, and the transport: `W7-08`.
- Groups of messages (`UNG`), which the book trade does not use: they are read as if they were not there.
