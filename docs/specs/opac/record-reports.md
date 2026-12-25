# A mistake the public reports in a record (v0)

> Status: v0, item `W4-11` (PR 4) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [search and record](search-and-record.md), [quality rules](../catalog/quality-rules.md) (what waits for the cataloger), [policy choices](../operations/policy-choices.md) and [LGPD](../circulation/lgpd.md). Based on Koha 26.05.06.

Who reads a record may know that it is wrong: the author is another, the subject does not fit, the cover is of a different edition. A short form on the record tells the library, and the cataloger finds it on a list with the other work that waits.

## 1. The form on the OPAC

1. **The choice.** `catalog.portal.record_reports` (Koha: `OpacCatalogConcerns`), under Administration > What the public does not see: nobody, patrons signed in, or anyone. "Nobody" in a new library, as in a new Koha: the form is only worth offering where someone reads the list.
2. **The link.** While the choice lets someone in, each record of the OPAC shows "Report a mistake" beside "Cite" and the other tools. It is the same link for everyone: with "patrons", the form asks who is signed in.
3. **The page** is `GET /record/{id}/report`, with the title of the record, one text field and "Send". A record the visitor does not see answers as its own page does: 404, 410 when it was withdrawn, or 301 to the record it was merged into. While nobody may report, the address answers 404. Search engines are asked to leave the page out.
4. **Who sends it.** Nobody has to say who they are. A patron signed in may tick "Tell the library who I am"; the box starts empty, and without it the report has no name even though they are signed in.
5. **The text** has from 5 to 1,000 characters, without the blanks around it. A text out of these limits is refused (422) and the page keeps what was typed. It is shown as text everywhere, never as HTML. The page asks for no personal data to be written.
6. **Programs.** There is no picture to read, which shuts people out. A hidden field that people leave empty refuses who fills it (400), as in [self-registration](patron-account.md) (item 36), and the form needs the token of its own cookie.
7. **Limits**, so that nobody fills the list: 10 reports of one record waiting at once, 500 without a name, and 20 of one patron. A report past them is refused (429), says why, and keeps the text. A report solved frees its place.
8. **Sent twice.** The same text on the same record, while the first waits, is kept once, and the person is thanked again.
9. **The record changes.** A report goes with its record: deleting the record deletes its reports, and restoring it does not bring them back. When two records are merged, the reports of the one that goes wait on the one kept, and undoing the merge takes them back.
10. **Thanks.** After sending, the page thanks the person and leads back to the record. It promises that the library will check, and no answer.

## 2. The cataloger's list

11. **Where.** `/equipe/acervo/erros-apontados`, "Mistakes reported by the public", in the Catalog hub. The hub says under "Pending" how many wait.
12. **Who.** Whoever holds the cataloging permission. The oldest report comes first, 50 a page, with the total. The title opens the record in the catalog.
13. **No patron data.** The catalog shows no patron: a line only says that the report has a name. Whoever may also open patron records gets a link to it, where the message to the patron is written and the opening is recorded, as always.
14. **Solving.** "Solved" takes the line off the list. "Show the solved ones too" lists every one kept, and "Reopen" puts one back. A line someone else marked in the meantime changes nothing, and the page says so (409).
15. **How long.** A solved report is deleted 180 days after it was solved, with the next write on the list. One that waits is never deleted by time.

## 3. History and privacy

16. The History of the record says that the public reported a mistake, and who marked it as solved or reopened it. `audit_log` has the record and the moment, never the text nor whether it has a name (`catalog.report_record`, `catalog.solve_record_report`, `catalog.reopen_record_report`).
17. A signed report is in the patron's data export. Anonymizing the patron takes the name off the report, which stays. Merging two patron records moves it to the one kept.
18. **Switching from Koha.** `OpacCatalogConcerns` on becomes "patrons signed in", which is who Koha lets in, and off becomes "nobody".
19. **Koha's open concerns** (`tickets` without a day of solution) come to the cataloger's list, as one text with the title and the body, with the patron who reported and the day. They come whatever the choice and the limits of item 7, since the library asked for them. A text longer than 1,000 characters is cut, and the report of the switch says how many were.
20. A concern of a record that did not come stays in Koha, and so does a solved one. When its patron did not come, or was anonymized, the concern comes without a name. Switching again adds nothing twice.
21. The answers to the concerns (`ticket_updates`) stay in Koha: they are a conversation of the staff, and here the record keeps what was done, in its History. The list of what was left behind counts them.

## 4. Edge cases

1. The choice is turned off while someone writes: the report is refused and the page says that the library no longer takes them. What waits stays on the list, which says that the choice is off.
2. The record is hidden from the public, and not from this patron, by its [visibility rule](../catalog/opac-visibility.md): who sees the record may report it.
3. A patron signs out while writing: with "anyone", the report goes without a name; with "patrons", it is refused.
4. The record is deleted between the page and the sending: the answer is the one of a withdrawn record.

## 5. Origin in Koha

- `Koha::Ticket`, `Koha::REST::V1::Tickets`, `opac-detail.tt` ("Report a concern"), `cataloguing/concerns.pl`, the count of `mainpage.pl`; preferences `OpacCatalogConcerns`, `CatalogConcerns`, `CatalogerEmails`.

## 6. Deviations and choices

- **Without signing in, when the library wants.** Koha takes concerns from patrons signed in only. Most people who find a mistake have no reason to sign in for it, and the limits of items 6 and 7 hold programs back.
- **One text, no title.** Koha asks for a title and a body. The record is already the title.
- **Solved or not, instead of a ticket.** Koha's concerns have statuses, an assignee, and a thread of public and private updates. A library with one cataloger needs none of it; whoever wants to answer writes the patron a message.
- **The text is not kept for good**, since it is the free writing of a person.

## 7. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
