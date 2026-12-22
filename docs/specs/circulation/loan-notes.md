# A patron's note about a loan (v0)

> Status: v0, item `W2-26` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patron account](../opac/patron-account.md), [notices](notices.md), [policy choices](../operations/policy-choices.md) and [LGPD](lgpd.md). Based on Koha 26.05.06.

A patron takes a book home and finds a torn page. A note about the loan, written on the patron's account, tells the library before the book comes back, so that nobody takes the patron for the one who tore it.

## 1. Behavior

1. **The choice.** `circulation.loans.patron_loan_notes` (Koha: `AllowCheckoutNotes`), in the group "Holds and loan period" of the [choice registry](../operations/policy-choices.md): whether patrons write notes about their loans. "No" in a new library, as in a new Koha.
2. **Writing it.** While the choice is on, each of the patron's own loans on `/conta` shows its note and "Write a note" or "Change the note". The link opens `GET /conta/emprestimos/{item}/nota`, with the title, the barcode and one text field. `POST` saves it (`circ.write_loan_note`), with the token of the session. A note has at most 500 characters, without blanks around it; a longer one is refused and the page keeps what was typed. An empty text removes the note.
3. **Only on one's own loan.** For the loan of someone else, or an Item not on loan, the address goes back to the account and says nothing more. A loan for use in the library has no note: it never leaves the building.
4. **The library reads it** at `/equipe/circulacao/notas`, "Patrons' notes on loans", in the Circulation hub, for who works on the circulation back office. Each line has the title and barcode, the note and its day, the branch of the loan, and the patron, with a link to the record while the Item is with them. The list opens with the notes nobody has seen, the oldest first, and can show all; it may be cut to one branch, and has 50 a page.
5. **Seen or not.** "Mark as seen" and "Mark as not seen" act on the lines ticked (`circ.mark_loan_notes`, at most 100 at once). A note the patron changes is unseen again; saving the same text changes nothing.
6. **The count.** The Circulation hub says under "Pending" how many notes nobody has seen, at the branch of the session.
7. **At the check-in** the desk reads the note in the result, seen or not: it is the moment to look at the page the patron wrote about.
8. **What stays after the return.** A note already seen goes with the loan. One that nobody has seen stays on the list, without the patron, until it is marked as seen, and then it goes. A return in the box or at a self-check terminal, where nobody reads the result, thus loses nothing. Deleting the Item takes its notes with it, and restoring it from the [record bin](../catalog/record-bin.md) does not bring them back: they are words of a patron, which the bin never keeps.
9. **The e-mail.** Saving a note queues a message (`CHECKOUT_NOTE`) to the branch of the loan, at the branch's address, with the patron's address for the answer when there is one. It has `{name}`, `{library}`, `{title}`, `{barcode}` and `{note}`; the library can change its text ([notices](notices.md), items 34 to 37). A note changed before the message goes is in the same message, and one removed takes the message back. A branch without an address gets none: the list has the note. Once sent, the message forgets the note, and cannot go again.
10. **The API.** `GET /api/v1/patron/loans` gives the note and its moment, and `PUT /api/v1/patron/loans/{item}/note` writes it, with the same rules ([API](../opac/api.md)).
11. **Turning the choice off** stops the writing. The notes already written stay on the list for the staff, and leave the patron's page.

## 2. Privacy and history

12. The note is the patron's own words, and can say anything. `audit_log` keeps who, which loan and whether it was written or removed, never the text. The History of the Item and of the patron says that the patron wrote or removed a note, and that the staff marked it.
13. A guarantor who sees the patron's loans ([guarantors](guarantors.md), item 14) does not see their notes.
14. The patron's data export has the notes of the loans they have now. An anonymized patron has no loan. Anonymizing also deletes the notes nobody has seen of the ended loans that still name the patron, and what a waiting message says ([LGPD](lgpd.md), item 4).

## 3. Edge cases

1. The Item is renewed: the note stays, since the loan is the same.
2. The Item is lent again with an unseen note of the loan before: the list shows both, the earlier as returned.
3. The Item is deleted: its notes go with it.
4. Two patrons' records are merged: the loan goes to the one kept, and the note with it.
5. The note is marked as seen while the patron changes it: the change makes it unseen, whichever came first, except that a mark sent before the change is read never hides the new text, since the mark names the moment of the note it saw.
6. The patron writes and the Item comes back at the same moment: the writer takes one after the other. A note that comes second finds no loan and is not kept.

## 4. Origin in Koha

- `opac/opac-issue-note.pl` and `opac/svc/checkout_notes` (`AllowCheckoutNotes`, letter `CHECKOUT_NOTE` to `Koha::Library::inbound_email_address`, answer to the patron); `circ/checkout-notes.pl` (permission `circulate.manage_checkout_notes`); `circ/returns.tt` (the note in the result of the check-in); the counts of `mainpage.pl` and `circ-nav.inc`.

## 5. Deviations and choices

- **An unseen note outlives the return.** In Koha the list has open checkouts only, so a note goes from it with the return, read or not.
- **A mark names the note it saw.** In Koha, marking the line as seen also hides a text the patron wrote after the page was opened.
- **At most 500 characters, as plain text.** Koha has no limit and cleans the HTML; here nothing is read as HTML.
- **The permission is the circulation back office's**, with the other work lists of the desk. Koha has one only for these notes, given with the rest of the circulation permissions.
- **A branch without an address gets no message.** Koha falls back to the address of the whole system.

## 6. Parity

`livre`. The rules were read in Koha's source; there is no recorded scenario. Exit class N2.
