# Renewal

> Status: task 3.5, parts b and d. Holds and outstanding debt were added in task 3.10c. Suspension blocks desk renewal only where the library chose it (`RestrictionBlockRenewing`, off by default; [desk exceptions](desk-exceptions.md), item 29). Based on Koha 26.05.05.

## 1. Behavior

1. The `circ.renew` command requires circulation permission and takes the barcode, time (in the library's time zone), and whether staff override limits (Koha: `override_limit`).
2. Rejections, in this order, with no writes:
   - unknown barcode, then item not checked out (Koha: `no_checkout`);
   - on-site checkout (`onsite_checkout`), even with a limit override;
   - no renewals remaining (`too_many`): `renewalsallowed` is absent, empty, zero, or no greater than renewals already made, read as a Perl number;
   - overdue (`overdue`), according to `OverduesBlockRenewing`: `allow` (default) never blocks, `block` blocks if any of the patron's loans is overdue, and `blockitem` only if this loan is overdue;
   - outstanding debt (`too_much_owing`): the patron's balance, debits minus unused credits, exceeds the limit of `FineNoRenewals` (Koha's default 100.00), which the library sets as the choice `circulation.debt.renewal_debt_limit` ([policy choices](../operations/policy-choices.md), item 23): "No limit" (Koha's blank or `0`) never refuses, and a limit of 0.00 refuses any balance above zero;
   - hold (`on_reserve`): an unfilled hold on this item, or a hold the item would fill under the same rules as check-in (`CheckReserves`). Such a hold blocks renewal even if another item of the record is available, unless the library chose item 2a;
   - too soon (`too_soon`): with `norenewalbefore`, renewal is valid only from the due date minus that many days (or hours if `lengthunit` is `hours`). With `NoRenewalBeforePrecision` = `date` and a loan in days, start at the beginning of that date. The default `exact_time` uses the exact time. The rejection includes the earliest date.
   With the choice `circulation.debt.credits_lower_renewal_debt` off (Koha: `FineNoRenewalsIncludeCredits`, on by default; [policy choices](../operations/policy-choices.md), item 53), the debt is what the patron owes, and an unused credit does not lower it. The desk, the portal, the API, SIP2, the daily run, and the patron's situation list read the same debt.
   A patron renewing alone whose enrolment ended is refused before all of these where the library chose so (`card_expired`; [patron account](../opac/patron-account.md), item 23a).
2a. With the choice `circulation.holds.renew_when_copies_fill_holds` (Koha: `AllowRenewalIfOtherItemsAvailable`, off by default; [policy choices](../operations/policy-choices.md), item 45), a hold on the record does not block renewal when the other Items can fill the whole queue:
   - a hold on this very Item still blocks, as it waits for this one alone. Suspended holds, holds already set aside, and holds on another chosen Item do not count;
   - each hold, in queue order, takes one other Item that is on the shelf (not on loan, on order, set aside, lost, withdrawn, or "not for loan"; damaged counts only where damaged Items take holds) and that its patron may hold where it stands, by the same rules as placing a hold, without the hold counts. One Item serves one hold, so two holds need two Items;
   - only `onshelfholds` = 1 ("Yes") serves a hold. With 0 or 2 an Item on the shelf takes no hold while it is there, so the renewal stays refused, as in Koha;
   - a patron who already has an Item of the record on loan is served by none of them, unless the library takes holds on patrons' own loans (`AllowHoldsOnPatronsPossessions`);
   - the desk, the patron account, the API, SIP2 and the automatic renewal answer the same, since all read the same check.
2b. A hold for a later day ([holds](holds.md), item 3b) blocks renewal from that day on. With the choice `circulation.holds.later_day_blocks_renewal` (Koha: `FutureHoldsBlockRenewals`, off by default; [policy choices](../operations/policy-choices.md), item 52), a hold on this very Item already does `circulation.holds.count_days_ahead` days before. A hold on any Item of the record does not, whatever the choice, as in Koha.
2c. **A loan that renews itself, renewed by hand.** A loan marked for automatic renewal, of a patron who has it on ([automatic renewal](automatic-renewal.md), items 1 and 2), is refused right after the on-site check for what would stop the daily run, in this order: the enrolment ended, where the library leaves such patrons to the desk (`auto_account_expired`); the rule ended its automatic renewals (`auto_too_late`); the debt is looked at first (`auto_too_much_owing`, its item 5a). The limit override passes them. The run's own "too soon" does not refuse a renewal by hand: `norenewalbefore` decides, as for any loan. The desk, the patron account, the API and SIP2 answer the same (Koha: `_CanBookBeAutoRenewed`, which `CanBookBeRenewed` asks whoever renews).
3. A limit override bypasses counts, overdue status, outstanding debt, and the earliest date. The hold still blocks renewal. In Koha, renewing an item on hold requires a different permission (`AllowRenewalOnHoldOverride`), which Elzevir does not have yet.
4. Rules and calendar use the branch where the item is, the patron category, and item policy, as for [checkout](checkout.md), item 13.
5. The new due date starts from the current due date (`ManualRenewalPeriodBase` = `date_due`, the default) or time of renewal (`now`), according to the policy choice ([policy choices](../operations/policy-choices.md), item 29) or, with nothing saved there, to `[circulation] renewal_base` in `elzevir.toml` (`due_date` by default, or `now`; the switch from Koha saves the library's value). This applies at the desk, in OPAC, in the API, and in SIP2. Calculation uses `renewalperiod` (or `issuelength` when `renewalperiod` is empty; absent counts as 0, as in Koha). The result is truncated to the minute, as Koha stores it.
6. Renewal stores the new due date, increments the renewal count by one, and records the time. The closed loan carries the count.
6a. **The fine of a late loan.** Before the due date changes, a late loan is charged its fine up to the time of the renewal, as a late check-in would be ([account](account.md), items 3 to 6), and the fine stops growing: it becomes `RENEWED`, and what was paid of it stays paid. A fine that had grown is closed even when the loan is no longer late. If the loan is late again, it grows a new fine of its own, so the first one is never lowered to the amount of the second. The desk says the fine it charged, on the patron record, at the renewal desk and for a batch as one total. This holds for every way to renew: the desk, the OPAC, the API, SIP2 and the daily run of automatic renewals.
6b. **The restriction of an overdue notice.** When the renewal leaves the patron with no overdue loan, the restriction an overdue notice made ([notices](notices.md), item 15) is lifted. With another loan overdue, it stays. A suspension for a late check-in is not touched.
6c. **Each renewal is kept.** Besides the loan's count and latest moment, each renewal is a row of its own with the loan, the Item, the moment, the branch where it was made (item 15; the lending branch when none is known), and who made it: the staff at a desk, the patron on the OPAC or through the API, the patron at a self-check machine, or the [automatic run](automatic-renewal.md) (Koha: `checkout_renewals`). It names no patron: the loan does, for as long as it may. It outlives the return and the Item, as the loan's own history does. [Reports](../operations/reports.md#circulation-movements-in-a-report) read it.
   - The renewals from before this record come from the audit log, which has those asked for at a desk or by the patron. Of the others only the latest of each loan is known, and it says neither who made it nor where, so it stays at the lending branch.
   - Loans brought from Koha or from a file bring the latest renewal, marked as brought from another system. Koha's own list of renewals stays behind, and the [switch report](../migration/koha-left-behind.md) counts it.
6c. **Renewing when the fine is paid.** With the choice `circulation.loans.renew_when_fine_is_paid` (Koha: `RenewAccruingItemWhenPaid`, off by default; [policy choices](../operations/policy-choices.md), item 55), a credit that takes the growing fine of a late loan to zero renews that loan, as the desk would without going past any refusal:
   - any credit counts: a payment, a write-off, a replacement, a compensation, a discount, and the credits waiting, used by the staff or by the library itself; only a forgiven fine does not;
   - each loan is tried right after its own fine is paid, in the order the debts are paid, so what the patron still owes at that moment counts for the debt limit of item 2. Paying two fines at once may renew only the last;
   - the renewal charges the fine up to that moment (item 6a), so a payment of the amount the last daily run left may renew the loan and leave a small new debt;
   - a refused renewal does not undo the payment. A fine paid in part, or already closed by a return, renews nothing;
   - the desk says, below the payment, the new due date or why the loan was not renewed, as for a batch (item 19). A check-in that gives money back says how many loans it renewed. The payment shows in the History of each Item it renewed. Voiding the payment later does not undo the renewal.
7. Renewing through checkout (the item is already with the same patron) is still rejected. Staff use renewal. The desk (3.6) brings both together.

### Explained refusals (item `W1-14`)

8. Every refused renewal states the fact, the value in force, the source of that value, and the next step, as for [checkout](checkout.md), items 24 to 28. The refusal carries the rule that decided (`renewalsallowed` for `too_many`, `norenewalbefore` for `too_soon`), as `can_renew` found it, and the screen names its scope without resolving the rules again. The library-wide values that refuse (`OverduesBlockRenewing`, `FineNoRenewals`) carry their source from the single policy resolution, and the line names them as checkout, item 26 says: by the question of the choice, never by the Koha preference.
9. The lines, in English (pt-BR in the language pack):

| Reason | Fact and value | Source | Next step |
|---|---|---|---|
| `onsite_checkout` | An on-site loan is due today | On-site checkout (item 22 of checkout) | Return it at the end of the day |
| `item_denied_renewal` | The library does not renew Items like this one | The list of what is not renewed (item 9b), with the condition the Item meets | Return it by the due date |
| `too_many` | Renewed N times; the rule allows M | The `renewalsallowed` rule's scope, or no rule (0 renewals) | Return the Item and lend it again if no hold waits, or change the rule (checkout, item 28) |
| `overdue` | An overdue loan blocks renewals | The choice of renewals with overdue loans, from its source | Return the overdue loans, or renew through a desk exception ([desk exceptions](desk-exceptions.md), item 17) |
| `too_much_owing` | Owes the amount; the limit is the amount | The choice of the renewal debt limit (Koha's default 100.00), from its source | Receive a payment, or renew with the limit override |
| `on_reserve` | Another patron's hold waits for the Item (never named) | The hold queue | Return the Item so it can fill the hold |
| `too_soon` | Renewals open on the date, N days (or hours) before the due date | The `norenewalbefore` rule's scope | Renew from that date, or with the limit override |

### Items whose loans are not renewed (item `W2-28`)

9b. The library lists what an Item has when its loan is not renewed, on the page of the Item statuses (`/equipe/circulacao/situacoes`): a location, a collection, no location or no collection, a circulation policy, or a status (lost, damaged, withdrawn, or "not for loan", on order included). One is enough. An example is the collection of new books, so that each goes around sooner. The list starts empty, and then only the circulation rules decide.
   - The refusal is `item_denied_renewal`. It comes after the on-site loan and before everything else, and neither the limit override nor a desk exception passes over it: the library takes the condition out of the list instead (Koha: `C4::Circulation::CanBookBeRenewed`).
   - The desk, the renewal by barcode, the patron account, `/api/v1` (`left_out`), SIP2 ("Item renewal is not allowed", the text of `C4::SIP::ILS::Transaction::Renew`) and the automatic renewal give the same answer. The automatic renewal notice says why.
   - Changing the list needs the permission of the circulation policy and shows in the History of the circulation rules. A location, a collection or a policy in the list is in use, so it cannot be removed from the registries. A status number that no Item takes, zero, is refused.
   - The switch reads `ItemsDeniedRenewal`: `location`, `ccode`, `itype`, `itemlost`, `damaged`, `withdrawn` and `notforloan`, with the values on one line or one on each. A code is every record of that code, in each branch. The report counts what names a code the library does not have and what it could not bring: another column of `items`, or a line that is not a list.
   - `null` and `~` are an Item without one. `NULL`, as the help of the preference in Koha writes it, is read by Koha as a code of that name and denies nothing, so the switch counts it as unknown and the library's renewals do not change.
   - Koha: `Koha::Item::is_denied_renewal` and `CanBookBeRenewed`, recorded by `tools/koha-parity/no_renewal.pl` (116 cases) and replayed by `crates/elzevir-domain/tests/no_renewal_oracle.rs`, with no difference.

### Renewal by barcode (item `W1-6`)

10. The renewal desk, `/equipe/circulacao/renovacao`, renews by the Item's barcode alone: the Item identifies the loan, so no patron is opened first (Koha: `circ/renew.pl`). It needs circulation permission, like the `circ.renew` command; without it the page is the refusal that names the permission (staff profiles, item 27).
11. It uses the same command as the patron record, with the same time, `renewal_base`, and no limit override, so a barcode gets the same answer at both places. Several loans of one patron are renewed on the patron record (items 16 to 19).
12. A renewal that goes through says so in one line with the barcode and the new due date. A refusal starts with a line that names the barcode, followed by the lines the patron record gives for the same loan, word for word (item 9, or the unknown barcode). An Item that is not on loan says so in one line, with a link to the Item's status. Nothing about the patron is shown (interface §18).
13. The field follows the "operate by barcode" pattern ([barcode scan](../catalog/barcode-scan.md)): it is empty and focused after each answer, and each reading is one renewal. Two readings of the same barcode renew twice when the rules allow it, as two renewals at Koha's desk do; the rules (`norenewalbefore`, `renewalsallowed`) are what stop a second one.
14. The header's Renewal scope (interface §22, items 2 and 6) renews at the first reading (decision F-07, item `W2-01`): the header's form sends the barcode with `POST /equipe/busca`, the server renews through the same function as this desk, and without scripts the answer is this desk saying what happened, its field empty and focused. A link to `GET /equipe/busca?escopo=renovacao&q=…` still only opens the desk with the code filled in, because following a link never writes. With scripts the answer is one line of the header's result strip, with the same sentences and, for an Item not on loan, the link to look it up, and the operator stays on the screen they were on ([barcode scan](../catalog/barcode-scan.md), item 20).
15. A renewal made by staff records where it was made: the session's active branch ([staff profiles](../operations/staff-profiles.md), items 50 to 55), at this desk, in the header and on the patron record, kept as `desk` in the command's audit entry (Koha: the `branch` that `AddRenewal` keeps in its statistics). It records the place and decides nothing: the rules, the calendar and the new due date stay those of the Item's holding branch (item 1). A renewal on the OPAC, by SIP2 or through the API carries no branch, and an installation without branches records none.

### Several loans at once on the patron record (items `W2-04` and `W2-17`)

16. The Loans section of the patron record (interface §24.2, item 8) renews the marked loans or all of the patron's loans (Koha: "Renew selected" and "Renew all" on the checkout table). It needs the circulation desk permission, like a single renewal. "Renew marked" without a mark changes nothing and says to mark one.
17. Each loan is renewed by the command of its own "Renew" button, in the order of the list, with the same time, the session's branch and no limit override, so a batch gives each loan the answer it would get alone. There is one audit entry per renewed loan, and a refused loan does not stop the others. A desk exception stays one loan at a time: its own "Renew" button asks for the reason ([desk exceptions](desk-exceptions.md), item 17). An on-site loan is never renewed, and "all" says so.
18. The loans are read again when the form arrives. A marked barcode that is not on loan to this patron any more is named and left alone, so the form never reaches another patron's loan. When the system has no room for more commands, what was renewed stays renewed and the answer says how many loans were not tried.
19. The answer says first how many loans were renewed until each new due date, then why each of the others was not, in the words of item 9 (fact and value, source, next step) with the title and barcode. Loans refused for the same reason share one line that names them all, so a debt that stops forty renewals is explained once. When nothing was renewed, the page is a refusal (422).

### What a loan says, and the same answer everywhere (item `W2-17`)

20. A loan on the patron record and on the patron's own account says how many renewals are left and, while it is too soon, the moment it can be renewed from (Koha: `GetSoonestRenewDate`, shown in the renewal column of the checkout table). It is the moment the renewal itself compares with (item 2, `too_soon`), read from the same rule, so the line and the refusal never disagree. Nothing is said when no rule sets it, when it has passed, when no renewal is left, or for an on-site loan. A hold of someone else and the last result of the [automatic renewal](automatic-renewal.md) (item 17) are told beside it.
21. The same loan is refused for the same reason wherever the renewal is asked for: the header's Renewal scope, the patron record, the patron's own account, and a self-check terminal (SIP2 message `29`, and `65` for all loans at once). All four send the same command to the same rules; only the words change, because the desk names the source and the next step, the patron is told what they can do, and the terminal gets Koha's message. Two checks come before the rules and are not reasons of the loan: a restriction in effect, which sends the patron to the desk ([patron account](../opac/patron-account.md)), and a terminal's blocked patron ([SIP2](sip2.md), items 28 and 28a).

### Renewals prepared first and confirmed after (assistant, stage E6)

22. Several loans of one patron can be renewed in two steps: a rehearsal, which says what would happen to each and writes nothing to the loans, and a confirmation, which renews each loan as it was shown or leaves it. The [assistant](../interface/assistant.md) (section 7) uses it. Both need the circulation desk permission.
23. The rehearsal takes the patron, the branch and the time, and optionally a last due day: with it, only the loans due up to that day enter. It runs the renewal of item 1 on each loan, in the order of the patron's list, inside the writer's transaction, and takes everything back at the end. So a rehearsal is right also where one renewal changes the next: the fine of a late loan may pass the debt limit, and a late loan renewed may free the others. It never overrides a limit. More than 50 loans are refused with the number, and the patron record renews them.
24. The confirmation rehearses again first. If any loan would not have the same answer as shown (the same loan, due date, new due day and fine, or the same refusal), nothing is renewed and the answer says that the loans changed since they were shown. The days are compared, not the minutes, because a loan by the hour counts from the moment of the renewal.
25. Then each loan goes through the command of its own "Renew" button, as in item 17, with what was shown for it: the loan, its due date, the new day and the fine. The command renews exactly that or refuses (`changed`), so nothing that happens between the two steps, and no confirmation sent twice, renews a loan twice. The loans that the rehearsal found refused are not sent.
26. Each renewal has its own audit entry, so the History of the Item and the [end of a loan](lgpd.md) (items 35 to 39) treat it as any other. The rehearsal has an entry with the patron and no loan, because it reads what the patron has. It shows in the patron's History only.

## 2. Origin in Koha

- `C4::Circulation::CanBookBeRenewed`, `GetSoonestRenewDate`, `AddRenewal`, `GetRenewCount` (remaining renewals).

## 3. Parity

`exigida`. Evidence so far: `crates/elzevir-domain/src/renewal.rs` (pure decision), `crates/elzevir-store/tests/checkout.rs` (renewal through the command: too soon, renewal from the due date and from renewal time, count, override, no loan, closed loan count), and `crates/elzevir/tests/checkin_oracle.rs`, which replays `scenarios/circulacao/devolucao-renovacao.koha.json` (recorded by `tools/checkin-recorder/record.py`): too soon (`too_soon`), renewal with the branch calendar (same new date as Koha), and renewal limit (`too_many`). Debt and holds (`crates/elzevir-store/tests/checkout.rs`, tests for fines above the limit and for holds) were not recorded in the oracle, which has only one patron and does not allow a hold for someone else.

## 4. Edge cases

1. `renewalsallowed` = `"many"`: read as 0, no renewals.
2. Empty `norenewalbefore`: no earliest date.
3. Renewing an overdue loan with `allow`: renewal succeeds and the new due date starts from the old due date. With `renewal_base = "now"`, the period starts at renewal time.

## 5. Deviations

None.
