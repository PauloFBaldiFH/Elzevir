# Loans overdue, as a work list (v0)

> Status: v0. The staff home counts the loans overdue (interface specification, §22 item 14) and the count opened nothing. This list is where it leads. Based on [checkout](checkout.md), [lost items](lost-items.md), [staff profiles](../operations/staff-profiles.md) (active branch, items 50 to 55) and the list pattern ([interaction patterns](../interface/interaction-patterns.md), 1.1).

## 1. Expected behavior

1. **What it lists.** `GET /equipe/circulacao/atrasados` lists every open loan past its due time, except those of lost Items: the same loans the home and the Circulation hub count. One reading gives the count and the rows, so the two cannot drift apart. The due time is compared as a moment, not as text: a loan of hours due earlier today is in the list.
2. **Where.** The list is of the session's active branch, by the branch the loan was made at, as the count is. The page names the branch and says that the header changes it. An institution without branches lists everything. There is no branch filter and no "every branch": the individual loans of several branches at once stay in the reports, which ask for report branches ([staff profiles](../operations/staff-profiles.md), items 31 to 39).
3. **Who.** Staff who operate the desk (`operate_desk`), whose home shows the count. It opens no new data: they already see the due date of any Item. Others get the refusal page.
4. **Columns.** The due day (with the time, unless it is the end of the day), how late the loan is in calendar days ("due today" for a loan of hours), the title, and the barcode, which opens the Item's status page for staff who may use it. An Item without a barcode says so. **No patron**: neither name, card nor contact, and no link to one. No export either. The overdue list with patrons and contacts, to phone or write to them, is roadmap item `W2-19`.
5. **Order and pages.** The first due first, or by title; 50 rows a page, with "Loans 51 to 100 of 120". The order and the page are in the address. A page past the end goes to the last one.
6. **Empty.** "No loan is overdue."
7. **Entries.** The home's overdue count and the Circulation hub's "Pending" line open it, and it is among the hub's lists.

## 2. Origin in Koha

`circ/overdue.pl` lists the overdues of the logged-in library with the patron's name and contacts, under the permission `overdues_report`. This list is not a port of it: it answers "which Items are late here", and the patron side waits for `W2-19`. The definition of overdue is the desk's own ([checkout](checkout.md)).

## 3. Proof

`crates/elzevir-store/src/pending.rs` (the list and the count over loans in several time zones, both orders, the pages) and `crates/elzevir/tests/overdue_list/mod.rs` (the home's number, the hub's number and the list's total are the same at each branch; no patron on the page; the refusal).
