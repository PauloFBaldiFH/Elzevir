# A problem reported in a page of the OPAC (v0)

> Status: v0, item `W4-11` (PR 7e) of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [mistakes reported in records](record-reports.md), [appearance](../interface/appearance.md) (the foot of the pages), [policy choices](../operations/policy-choices.md) and [LGPD](../circulation/lgpd.md). Based on Koha 26.05.06.

A page may not open, a button may do nothing, a text may be hard to read. The library rarely finds out, because whoever meets the problem gives up and leaves. A link at the foot of every page of the OPAC leads to a short form, and whoever keeps the portal finds the message on a list.

## 1. The form on the OPAC

1. **The choice.** `catalog.portal.page_problems` (Koha: `OPACReportProblem`), under Administration > What the public does not see: nobody, patrons signed in, or anyone. "Nobody" in a new library, as in a new Koha.
2. **The link.** While the choice lets someone in, the foot of every page of the OPAC shows "Report a problem with this page". It shows with the next page opened after the choice changes, without restarting the server. The staff pages do not have it.
3. **The page** is `GET /problema`. While nobody may report, it answers 404. With "patrons", who is not signed in is led to sign in. Search engines are asked to leave it out.
4. **Who sends it.** As in [record reports](record-reports.md), item 4: nobody has to say who they are, and a patron signed in may tick the box that does.
5. **Which page.** The form says the address of the page the person came from, as the browser tells it, and sends it with the text. It keeps the path alone: what comes after `?` may be a key sent by e-mail, such as the one that changes a password. The search is the exception, because its words are what the person was looking at, and the form shows them before sending. An address of the staff or of another server is not kept. When the browser does not say, the problem goes without a page.
6. **The text and the programs.** The text has from 5 to 1,000 characters, and a hidden field and the form's token keep programs out, as in record reports, items 5 and 6.
7. **Limits.** 10 problems of one page waiting at once, or of no known page; 500 without a name; 20 of one patron. A problem past them is refused (429), says why, and keeps the text.
8. **Sent twice.** The same text on the same page, while the first waits, is kept once.
9. **Thanks.** After sending, the page thanks the person and leads back to the page they were on.

## 2. The list

10. **Where and who.** `/equipe/portal/problemas`, "Problems reported in the pages", in the Portal hub, for whoever holds the permission for news and pages. The oldest comes first, 50 a page, with the total. The address of the page opens it.
11. **No patron data.** A line only says that the problem has a name. Whoever may also open patron records gets a link to it.
12. **Solving.** "Solved" and "Reopen" work as in record reports, item 14, and the hub says under "Pending" how many wait.
13. **How long.** A solved problem is deleted 180 days after it was solved, with the next write on the list. One that waits is never deleted by time.

## 3. By e-mail

14. With `problems_to` in `[notices]`, one or more addresses, whoever keeps the portal gets a message about the problems reported since the last one. It goes as the message to the cataloger does (record reports, item 25).
15. The message says how many there are and where the list is. It does not have the pages nor what people wrote.

## 4. History and privacy

16. `audit_log` has the kind and the moment (`opac.report_page_problem`, `opac.solve_page_problem`, `opac.reopen_page_problem`), never the page, the text nor whether it has a name. A page of the OPAC is not an entity with a History, so no History shows them; the list with the solved ones says when each was solved. A signed problem is in the patron's data export; anonymizing the patron takes the name off; merging two patron records moves it to the one kept.
17. **Switching from Koha.** `OPACReportProblem` on becomes "patrons signed in", which is who Koha lets in, and off becomes "nobody"; so does on without `KohaAdminEmailAddress`, where Koha does not open the form. When it was on, `KohaAdminEmailAddress` becomes `problems_to`, since that is who Koha writes to.
18. The problems kept in Koha (`problem_reports`) stay there: they are about the pages of Koha's OPAC, which the switch leaves behind. The list of what was left behind counts them.

## 5. Edge cases

1. The choice is turned off while someone writes: the address answers 404, as the form does. What waits stays on the list, which says that the choice is off.
2. Someone changes the hidden address of the page: it is read again on the server by the rule of item 5, so the list never leads out of the OPAC.
3. Someone else marked the line in the meantime: nothing changes and the page says so (409).

## 6. Origin in Koha

- `opac/opac-reportproblem.pl`, `Koha::ProblemReport`, `tools/problem-reports.pl`, `opac-bottom.inc`; preferences `OPACReportProblem` and `KohaAdminEmailAddress`.

## 7. Deviations and choices

- **Without signing in, when the library wants**, for the same reason as in record reports: who cannot sign in has a problem to report too.
- **One recipient, set by the library.** Koha asks the patron whether to write to the library or to the site's administrator, which the patron cannot know.
- **No title and no user name.** Koha asks for a title and always records who sent it.
- **Solved or not**, where Koha has "new", "viewed" and "closed".

## 8. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
