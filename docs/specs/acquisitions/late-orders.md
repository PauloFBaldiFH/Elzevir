# Late orders and claims (v0)

> Status: v0, task 11.6 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 11, approved by Paulo on 2026-12-06 with PR #537), approved by Paulo on 2026-12-17 (PR #1109), written ahead of the code. Base: [baskets and order lines](orders.md), [vendors](vendors.md), [budgets, funds and currencies](budgets.md), [late issues and claims](../serials/late-issues.md) (the serials counterpart, whose e-mail this task reuses), [notices](../circulation/notices.md), [Koha cutover](../migration/koha-cutover.md), [Koha verification](../migration/koha-verification.md). Koha 26.05.05: `Koha::Acquisition::Orders::filter_by_lates` and `filter_by_active`, `Koha::Acquisition::Order` (`claim`, `claims`, `claims_count`, `claimed_date`), `Koha::Acquisition::Basket::days_late`, `acqui/lateorders.pl` and its template, `acqui/lateorders-export.pl` with `csv/lateorders.tt`, `acqui/moddeliverydate.pl`, `C4::Letters::SendAlerts` (`claimacquisition`), the letter `ACQCLAIM`, the preferences `AcquisitionsDefaultEmailAddress`, `AcquisitionsDefaultReplyTo`, `ClaimsBccCopy` and `ClaimsLog`, the table `aqorders_claims`, and the tests `t/db_dependent/Koha/Acquisition/Order.t` (`filter_by_late`, `claim*`) and `t/db_dependent/Acquisition.t`.

A line of a closed basket waits for the vendor to deliver it (task 11.5 receives it). When it takes too long, the line is **late**: staff list the late lines, correct the date they now expect, export the list, and **claim** the lines from the vendor by e-mail. Each line keeps every claim made for it. Koha's tables are `aqorders` (the line's `estimated_delivery_date`), `aqbooksellers` (`deliverytime`) and `aqorders_claims`. Claims are entities of their own, since the LC ontology has none; nothing here touches the BIBFRAME core.

Task 11.6 is delivered in four parts, each a pull request of about 500 lines:

- **11.6a1**: the rule that finds late lines as one pure function, the claims kept per line, the command that records a claim, and the new permission `receive` (items 1 to 4, 9 and 13). The permission comes here because it guards the late list and the claim, and the writer needs a command for each permission; task 11.5b reuses it for receiving.
- **11.6a2**: the late orders page with its filters and totals, the expected delivery date changed by line, and the CSV export (items 5 to 8).
- **11.6b**: the claim e-mail, its text, its sender, the claim button, and the claims on the line's page (items 10 to 12 and 14).
- **11.6c**: the switch of `aqorders_claims`, `verify-koha`, and the proof on the oracle (items 15 and 16). It follows the switch of lines (task 11.4e), whose Koha numbers it needs, and receiving (task 11.5b), so that the proof includes partly received lines.

## 1. Behavior

### Which lines are late (11.6a1)

1. **A late line.** A line is late when all of these hold (Koha: `filter_by_lates` with `filter_by_active`):
   1. its basket is closed ([orders](orders.md), item 5), so a standing basket, which is never closed, has no late lines;
   2. its status is ordered or partially received, so a new, complete or cancelled line is never late;
   3. it has received fewer copies than it ordered;
   4. its basket was closed at least the chosen number of days ago (item 2): the closing day is today minus that number or earlier, in the library's time zone;
   5. when the staff member gives an expected delivery window (item 3), its expected delivery date falls in it.

   A line in a foreign currency, on an inactive vendor, or on a fund of a closed budget is late like any other, as in Koha.
2. **The delay.** A whole number of days from 0 to 999 (Koha's form takes up to three digits and names the number it refuses). The default is 0, as Koha's page reads an empty field: every line of a basket closed today or earlier is late, whatever its expected date. Anything else is refused, naming the field, and nothing is listed until it is corrected.
3. **The expected delivery date.** A line's expected date is the one typed on the line ([orders](orders.md), item 10; item 6 here), or else its basket's closing day plus the vendor's delivery time in days ([vendors](vendors.md), item 17), or plus 0 when the vendor has none (Koha: `COALESCE(deliverytime, 0)`). It is computed when the list is read, so a vendor's new delivery time moves the lines that have no date of their own. The window has an optional first and last day, compared by day:
   - with both, the expected date is between them, both included;
   - with only the first, the expected date is between it and today, as Koha adds today as the last day;
   - with only the last, the expected date is that day or earlier;
   - with neither, the expected date is not looked at, as in Koha: a line closed long enough ago is late even when it is expected next month.

   A first day after the last is refused, naming both fields (Koha's date picker prevents it).
4. **What a late line shows.** For each line, as Koha's table: the line's number, its basket's closing day with how many days ago that was (Koha: `days_late`, counted from the closing day, not from the expected date), its expected date, the vendor, the title with author, publisher and year, the copies ordered and still to receive, the retail price times the copies still to receive (Koha: `rrp × (quantity − quantityreceived)`), the basket with its name, its creation day and its basket group when it has one, the basket's managing branch (Koha shows the library of the staff member who created the basket), the budget and fund, how many times it was claimed and the day of each claim, its internal note and vendor note, and the ISBN. The list's foot adds the copies ordered and the cost of the copies still to receive. Amounts are in the library's active currency, as on the basket page.

### The page (11.6a2)

5. **The late orders page.** `/equipe/aquisicao/pedidos-atrasados`, linked from the acquisitions tools, shows the late lines of item 1 with a filter form: the delay, the first and last expected days, and the vendor. The vendor choice offers the vendors that have late lines for the delay and window chosen, by name, as Koha's list does; choosing one lists only its lines and lets staff tick them all at once. Lines come oldest expected date first, then by line number (Koha sorts by line number; the order is an interface choice). Without late lines the page says that nothing is late. A reader never sees the page.
6. **Changing the expected date.** Each line of the list has the expected date's field with "Save" (Koha: `moddeliverydate.pl`). Saving stores the day typed on the line, or clears it when empty, so the line again takes its basket's closing day plus the vendor's delivery time (item 3). Only the expected date changes, through the writer and the audit log (`acquisitions.change_delivery_date`), and the line gets a new version, so a form read before is refused as stale. It is allowed for a line of a closed basket that is ordered or partly received, by a staff member who may manage the basket ([orders](orders.md), item 4). This is the one change [orders](orders.md), item 10, allows on a closed basket's line besides items 19 to 22 there and the receipt of task 11.5. Koha checks only `order_manage`, without asking whether the staff member may manage that basket; Elzevir applies the basket's rule, as every other change to a line.
7. **The CSV export.** "Export as CSV" downloads the ticked lines as `late-orders.csv`, in UTF-8 with commas, with Koha's default columns (`csv/lateorders.tt`): the closing day with the days since, the expected date, the vendor, the title with author and publisher, the retail price times the copies still to receive with the total and the fund, the basket's name and number, the claim count, the last claim's day, the internal note, the vendor note and the ISBN, and a last row with the number of lines exported. With no line ticked it is refused, as Koha's page refuses it. The column headings come from Fluent in the staff member's language. Koha's export reads the vendor's delivery time without `COALESCE`, so a vendor without one exports an empty expected date where the page shows the closing day; Elzevir exports the date the page shows.
8. **The permission.** The page and the export need the new permission "receive orders" (`receive`; Koha: `acquisition` `order_receive`, which `lateorders.pl` and `lateorders-export.pl` require), on top of access to the staff interface. The migration that adds it grants it to every account and profile with administration, as the ordering permissions were granted ([orders](orders.md), item 4). Changing the expected date needs basket management instead (item 6).

### Claims (11.6a1 and 11.6b)

9. **Which lines can be claimed.** A line that is late without a window, that is: in a closed basket, ordered or partly received, with fewer copies received than ordered (item 1, points 1 to 3). The delay and window only choose what the page lists; they do not limit what can be claimed.
10. **One vendor at a time.** A claim names one vendor and at least one of its lines (Koha: `no_order_selected`). A line of another vendor's basket is refused, as Koha's page disables the other vendors' lines once one is ticked and `SendAlerts` takes the vendor of the first line. An unknown line is refused.
11. **The recipients.** The vendor's contacts that receive acquisitions claims ([vendors](vendors.md), item 20, each with an e-mail address): the e-mail goes to the primary contact for acquisitions, or else to the first such contact in the vendor's order, with a copy to the others. Koha does the same: `To` is the first `claimacquisition` contact ordered with `acqprimary` first, and the others are in `Cc`. A vendor without such a contact is refused with that reason (Koha: `no_email`).
12. **The e-mail.** The claim is sent at once, not queued, as Koha does and as the order e-mail is sent ([orders](orders.md), item 8). The sender is `[acquisitions] orders_from` when set, else `[notices.email] from`, and replies go to `[acquisitions] orders_reply_to` when set: Koha uses `AcquisitionsDefaultEmailAddress` and `AcquisitionsDefaultReplyTo` for orders and acquisitions claims alike. Without a mail server the claim is refused with that reason, and the page says so before staff tick anything. The text is the notice text `ORDER_CLAIM` ([notices](../circulation/notices.md), items 34 to 37), edited on the "Notices" screen, with the placeholders `{vendor}` (the vendor's name), `{contact}` (the recipient's name, empty when the contact has none) and `{lines}` (one line per claimed line: title, ISBN when it has one, basket name, closing day, copies ordered and still to receive, and the list price in the line's currency). Its built-in text is written after Koha's `ACQCLAIM` (subject "Item not received", one sentence per line saying that it has not been received). The screen shows it only when the library has a mail server, and never a short text for the phone, as `CLAIM` and `ORDER`. Koha lets a library keep several claim letters and pick one on each claim; Elzevir has one text, as for every notice; the switch of task 11.7 brings Koha's `ACQCLAIM`.
13. **What a claim records.** For each line claimed, one claim with today's day in the library's time zone (Koha: `Order::claim`, a row of `aqorders_claims` with `claimed_on`). A line's claim count is the number of its claims, and its last claim day the latest (Koha: `claims_count`, `claimed_date`). A claim changes nothing else on the line: neither its status, its version nor its expected date, as in Koha. The claims go with the line when it is removed ([orders](orders.md), item 11; Koha's foreign key cascades). Recording needs the permission `receive`; one audit entry (`acquisitions.claim_order_lines`) names the vendor, the lines and the day, where Koha logs the e-mail only with `ClaimsLog`.
14. **When it is recorded.** As in Koha, the claim is recorded only after the e-mail went: a refusal or a mail server that does not take the message records nothing and says why. The writer checks each line again when it records the claim: a line that is no longer claimable (item 9), for example received or cancelled since the list was read, gets no claim, since the vendor already has the e-mail, and the result names it. After sending, the page shows how many lines were claimed and to whom, and lists the lines again with their new counts; a refusal keeps the ticks and shows the reason. The line's page shows its claims with their days. Koha's `ClaimsBccCopy`, a copy to the staff member, has no counterpart, as staff accounts have no e-mail address ([late issues](../serials/late-issues.md), item 21).

### The switch and the proof (11.6c)

15. **The switch.** `migrate-koha` brings every row of `aqorders_claims` after the lines (task 11.4e), finding the line through its Koha number in `koha_keys`; a claim whose line did not come is counted and listed by Koha number. `claimed_on` comes as its day in the library's time zone. Running the switch again adds no claim twice: claims are brought only for lines the switch creates. The line's `estimated_delivery_date` comes with the line (task 11.4e), and the vendor's `deliverytime` with the vendor (task 11.2). The staff switch maps `acquisition` `order_receive` to `receive` (delivered with 11.6a1). `verify-koha` compares, by the line's Koha number, the claim count and the claim days.
16. **The proof.** A script in `tools/koha-parity/` creates on the oracle, with Koha's own code and inside a transaction rolled back at the end (with `AUTO_INCREMENT` restored, as the proofs of tasks 11.3 and 11.4 did), fictional vendors (with a delivery time, without one, inactive, without a claims contact, and with a primary and two other claims contacts), baskets open, standing, and closed 0, 1, 3, 5 and 10 days before the run, and lines new, ordered, partly received, complete and cancelled, with and without an expected date. It records, for the day of the run:
    - the lines `filter_by_lates` returns for the delays 0, 1, 3, 5 and 6, and for windows with a first day only, a last day only and both, with the vendors `lateorders.pl` offers;
    - the recipients, sender and reply address of `SendAlerts('claimacquisition')`, with Koha's mail transport replaced so nothing leaves the VM, the refusals `no_email` and `no_order_selected`, and the `aqorders_claims` rows after claiming twice;
    - the switch of those claims (item 15).

    The recording names the days as offsets from the day of the run, so Elzevir replays it on any day and must give the same lines, vendors, recipients and claims. Only one thread writes on the oracle at a time; if the oracle is off, the work stops until it is on.

## 2. Edge cases

1. A line of a basket closed today is late with the delay 0 and not with the delay 1.
2. A basket reopened after it was claimed leaves the late list, since it is open, and keeps its lines' claims; closed again, its lines count their days from the new closing day.
3. A partly received line is late for the copies still to come, and its cost counts only those.
4. A line whose expected date was cleared takes its basket's closing day plus the vendor's delivery time again; for a vendor without a delivery time, the closing day itself.
5. A line of a vendor whose delivery time changes moves in a window without being saved again.
6. Claiming a line received between the list and the claim sends the e-mail with it, records no claim for it, and names it.
7. Claiming twice on one day records two claims, as Koha creates a row on each call.
8. Two staff members changing one line's expected date: the second save is refused as stale.

## 3. Origin in Koha

Koha 26.05.05: `Koha::Acquisition::Orders::filter_by_lates`, `filter_by_active`; `Koha::Acquisition::Order` (`claim`, `claims`, `claims_count`, `claimed_date`); `Koha::Acquisition::Basket::days_late`; `C4::Letters::SendAlerts` (`claimacquisition`); `C4::Acquisition::GetOrder` (the export's columns); the pages `acqui/lateorders.pl`, `acqui/lateorders-export.pl`, `acqui/moddeliverydate.pl` and their templates; the letter `ACQCLAIM` in `installer/data/mysql/en/mandatory/sample_notices.yml`; the table `aqorders_claims`; the tests `t/db_dependent/Koha/Acquisition/Order.t` and `t/db_dependent/Acquisition.t`.

Read in the code, not in the documentation: `lateorders.pl` says the delay defaults to 30 days, but it reads an empty field as 0; and `filter_by_lates` builds a hash with the key `-or` twice when a window is given, so the condition "not fully received" is overwritten, which `filter_by_active` asks again, so nothing changes in the result.

## 4. Parity and differences

The late list, the recipients and the claims recorded are proven against the oracle (item 16). Differences chosen on purpose, each named above: the order of the list (item 5); the expected date in the export of a vendor without a delivery time (item 7); basket management for changing the expected date (item 6); one claim text in place of a choice of letters (item 12); no copy to the staff member (item 14); a claim's day in the library's time zone (item 13).

## 5. Out of this version

Koha's CSV profiles for late orders (`csv_profiles` with `used_for` `late_orders`); editing a line's notes from the late list (`modordernotes.pl`), since a closed basket's notes stay as ordered; Koha's `IndependentBranches` limit by library, as for every acquisitions permission ([late issues](../serials/late-issues.md), item 15); claims by EDIFACT; and automatic claims, which Koha does not have either.

## 6. Tests

1. Late lines: a line of a closed basket, ordered or partly received, is late; new, complete, cancelled, fully received lines and lines of open or standing baskets are not.
2. The delay: Koha's test values (baskets closed 1, 3 and 5 days ago, delays 0 to 6) give Koha's counts; 1,000, -1 and text are refused.
3. The window: with the first day only, the last day only and both, lines with their own date and lines with the vendor's delivery time give Koha's counts (`filter_by_late` subtest); a first day after the last is refused.
4. The vendors offered are those with late lines, by name, inactive ones included.
5. The expected date: saved, cleared, refused for a stale form, an open basket, a received or cancelled line, and a staff member who may not manage the basket; audited.
6. The export: the ticked lines with Koha's columns and the last row; none ticked is refused.
7. The permission: without `receive`, 403 on the page, the export and the claim, and the writer refuses the claim command; the migration grants it to accounts and profiles with administration.
8. The claim: to the primary acquisitions claims contact with the others in copy, else to the first; a vendor without claims contacts, an empty claim, a line of another vendor and an unknown line are refused and nothing is recorded; no mail server is said on the page; a mail server that refuses the message records nothing.
9. A recorded claim adds one claim dated today and changes nothing else on the line; a line received meanwhile gets none and is named; the count and days show on the page and the line's page.
10. On the oracle (11.6c): the same late lines, vendors, recipients and claims as Koha, and the switch brings every claim of the lines it brought.
