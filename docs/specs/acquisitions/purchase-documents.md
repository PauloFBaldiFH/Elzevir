# Documents of a purchase

> Status: v0. Item `W4-14` of the evolution roadmap, part 3 (functional reference: `EP-20` and `AcqEnableFiles` of Koha).

The invoice, the commitment of the money, the quotes, the opinion and the contract of a purchase stay attached to its basket or to the vendor's invoice, where the staff of the acquisitions find them, and out of reach of anyone else.

## 1. Behavior

1. **Where.** Each [basket](orders.md) and each [invoice](receiving.md) has a page of documents, linked from its own page with how many there are. Koha attaches files to invoices alone; the papers of a public purchase start before the invoice exists.
2. **Who.** Who may open the page of the basket or invoice sees its documents and saves them. Who may manage the basket (orders, item 4), or holds `invoices` for an invoice, attaches and deletes them. The writer checks it again. A closed basket and a closed invoice take documents too, because the paper often comes later, as in Koha. Koha asks any permission of the acquisitions for everything.
3. **What.** PDF; PNG, JPEG and TIFF images; Word, Excel and OpenDocument texts and spreadsheets, in the current and in the older formats; CSV, plain text and XML; and digital signatures (`.p7s`). The end of the name says the type and the first bytes must agree with it: a page of HTML named `nota.pdf` is refused. Pages, drawings with scripts (SVG), programs and Office files with macros are not taken. Koha takes any file: here the limit is a safety choice, and it covers what the purchasing process produces.
4. **Limits.** 20 MB a file and 100 documents a basket or invoice. A name keeps its last 255 characters, without folders, control characters or marks that change the direction of the text. The description, optional, takes 255 characters in one line. The very same file is attached once to each basket or invoice, so a form sent twice makes one document.
5. **How it is delivered.** Only from its own address under the basket or invoice, which asks for the sign-in and the permission each time. The answer is a file to be saved: no type that the browser could run (`application/octet-stream`), `nosniff`, a policy that runs nothing, and no copy kept (`no-store`). Another basket's or invoice's address does not open it. The bytes are checked against their SHA-256 before a byte is sent; a missing or damaged file is said, never handed over.
6. **Deleting.** Asks to confirm and cannot be undone. The number of a deleted document is never given again.
7. **A basket or an invoice with documents is not deleted.** The refusal says to delete the documents first, so that nobody loses the papers of a purchase by deleting something else. Koha deletes the invoice and leaves the files with no owner.
8. **Merging invoices** moves the documents of the others to the one that stays.
9. **History.** Attaching and deleting show in the History of the basket or invoice, with who and when. The audit log keeps the content's SHA-256, never the file's name or description, so that deleting a document takes its words too.
9a. **Agreements.** An agreement about electronic resources has documents by the same rules ([electronic resources](electronic-resources.md), item 12).
10. **Where the bytes stay.** In the storage of the [digital repository](../repository/deposit.md), `repository/objects/sha256` under the library's data folder, each file under its SHA-256. The area is the register: `purchase_files` is a table of its own, which the public repository, its search, OAI-PMH and the API do not read, and no public address takes a SHA-256. Every backup carries the documents. A deleted document's bytes leave the folder as the repository's unused files do: when who takes care of the server runs `elzevir repository maintain --apply`, seven days after an earlier run found them without use and with no backup that names them.
11. **Personal data.** A document may name a vendor's people, their identity numbers and signatures. Elzevir does not read what is inside. The [privacy policy](../../../PRIVACY.md) says so.
12. **From Koha.** `switch-from-koha` brings the files of the invoices it brings (`misc_files` with the tag `aqinvoices`), with their name, description and day, attached by nobody. Running it again brings no second copy. The report counts those that came and those left out, by reason: the invoice did not come, the file is empty or over 20 MB, the invoice has 100 documents, or all the files together pass the 512 MB that the switch reads.
13. **A Koha file of another type** comes too, because the paper is the library's. It is delivered as every document is: saved, never shown.

## 2. Edge cases

1. The server's disk without room (the storage keeps 2 GB free): refused, saying so, and nothing is registered.
2. The sending breaks in the middle, or the file is over the limit: refused, and the description typed stays on the form.
3. The basket or invoice was deleted while the form was open: the page answers that it does not exist.
4. Two people delete the same document: the second is told that it is no longer there.
5. The same file on a basket and on its invoice: two documents, one copy of the bytes, kept until both are deleted.

## 3. Origin in Koha

Koha 26.05.06: `acqui/invoice-files.pl`, `Koha::Misc::Files`, the table `misc_files` and the preference `AcqEnableFiles`, off by default.

## 4. Parity

Not a parity area.

## 5. Out of this version

- A choice to turn the documents off, as `AcqEnableFiles` is in Koha. There the files grow the database; here they do not, and a page nobody uses costs nothing.
- Reading a document's text to search for it. The process and commitment numbers are found by the library's own fields (part 4 of the item).

## 6. Undoing the migration

Undoing the migration drops the register alone. The files stay in `repository/objects/sha256`, and maintenance deletes them after the seven days of item 10.
