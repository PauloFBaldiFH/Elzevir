# Checkout

> Status: task 3.4, parts a (pure domain decision) and b (the `circ.checkout` command and loans table), with the oracle recording. Based on Koha 26.05.05.

## 1. Behavior

### Checkout limit (`too_many`)

1. The limit applies to the branch controlling checkout, the patron category, and the item policy. The caller resolves the branch (Koha: `CircControl`, the item's home branch by default) and identifies the branch for each current loan.
2. The effective `maxissueqty` rule (or `maxonsiteissueqty` for on-site checkout) comes from `effective_rule` ([rules](rules.md), item 3). The following count against it:
   - loans from the rule's branch when it names one;
   - if the rule names a policy, only loans under that policy;
   - if it applies to any policy, loans under policies with no `maxissueqty` rule of their own at the same branch for the rule's category or the patron's category.
3. Next, all loans at the controlling branch count against `patron_maxissueqty` (and `patron_maxonsiteissueqty`), the branch and category rule.
4. Comparison (Koha: `_check_max_qty`):
   - an on-site loan counts as a regular loan when `ConsiderOnSiteCheckoutsAsNormalCheckouts` is enabled (default) and then counts against both limits;
   - without an on-site limit, only the regular limit applies. A blank limit means unlimited;
   - the rule value is read as a Perl number: the decimal number at the start of the text, rounded up, or 0 if none;
   - a patron already holding as many loans as the limit allows is over the limit. Switching a loan of the same item between regular and on-site adds no loan.
5. When no limit rule covers the request, nothing can be checked out (Koha: `NO_RULE_DEFINED`, maximum 0).
6. The result gives the reason (regular, on-site, no rule), count, maximum as written in the rule, and rule scope.

### Check (`check_checkout`)

7. The check returns three lists, each in Koha order: blockers, confirmations, and warnings. Checkout is possible when the first list is empty.
8. Order and effect:
   - suspended patron: blocks ([suspension](suspension.md));
   - patron with expired account: blocks;
   - item checked out to the same patron: asks for renewal confirmation, and limits do not count;
   - item checked out to someone else: asks for confirmation, or only warns that it will be checked in when `AutoReturnCheckedOutItems` is enabled (off by default);
   - limit reached: needs a desk exception with `AllowTooManyOverride` enabled (default; [desk exceptions](desk-exceptions.md), item 21), otherwise blocks. With a limit of 0, first asks for confirmation that the patron cannot borrow;
   - item not for loan (`notforloan` differs from 0): blocks, or needs a desk exception with `AllowNotForLoanOverride` enabled (off by default; desk exceptions, item 22);
   - withdrawn item (`withdrawn` greater than 0): blocks;
   - restricted item (`restricted` equals 1): blocks;
   - lost item: according to `IssueLostItem`, asks for confirmation, warns (default), or does nothing.
9. Koha preferences are passed as `CheckoutSettings` with Koha defaults.

### Loan period (`loan_rule`)

10. The loan period comes from the effective branch, category, and policy rules, as in Koha:
    - missing `issuelength` means 0 days. Missing `renewalperiod` means 0, and blank means "use `issuelength`";
    - any `lengthunit` other than `hours` means days;
    - blank or missing `daysmode` falls back to `useDaysMode` (default `Calendar`);
    - `hardduedate` with no `hardduedatecompare` uses 0: every return is due on the fixed date. A `hardduedatecompare` outside -1, 0, and 1 never applies.

### Command (`circ.checkout`)

11. Requires circulation permission. Receives the patron, barcode, desk branch, whether the checkout is on-site, whether staff already confirmed, and time in the library time zone.
12. Trim surrounding spaces from the barcode (Koha: `barcodedecode` without a filter). Unknown barcode, unknown patron, or unknown desk branch is rejected.
12a. **What is done to a scanned barcode (`W2-28`, twenty-first group).** `circulation.loans.barcode_filter` (Koha: `itemBarcodeInputFilter`, nothing) reads what a scanner or a person typed before the Item is looked for, always after the spaces around it are gone:
    - `whitespace` takes every space out, inside the barcode too;
    - `cuecat` decodes the third part of what a CueCat reader sends;
    - `T-prefix` turns a `T`, a digit and a number into `T` and seven digits, without that first digit; `T0` and the rest stay, and a number alone gets the `T`;
    - `EAN13` puts zeros before a shorter code whose check digit is right, such as a UPC-A, up to 13 digits.

    The store reads the barcode in one place, so checkout, return, renewal, holds, transfers, self-checkout, the Item status page, Item lists, the inventory, the catalog's search by barcode and the account entries find the same Item from the desk, the OPAC, the API and SIP2. What was typed stays in the messages and in `audit_log`. A barcode typed or scanned into the grid of Items is read the same way when it is saved (Koha: `Koha::Item::store`), so the label is found at the desk. The Items saved before a filter was chosen keep their barcodes, and so do imported ones: a library that turns a filter on checks that its Items have the barcode the filter gives.
    Text that is not in the form the filter reads stays as it is. Koha turns some of it into a barcode nobody has (`T-prefix` makes `T0000000` of any word); the answer is the same, "unknown barcode", with what was typed shown. Koha's `libsuite8` filter does not exist: it writes the branch's code into the barcode, and a branch has no code here.
13. The controlling branch is the branch where the item is (Koha: `CircControl` = `ItemHomeLibrary` with `HomeOrHoldingBranch` = `holdingbranch`, the defaults). The patron's current loans count by each item's branch. The due date uses that branch's rules and calendar, without opening hours or `ReturnBeforeExpiry` (the defaults), and is truncated to the minute.
14. Blockers reject with their list. Required confirmations reject with their list until staff confirm. Warnings are returned with checkout.
15. An item the patron already has is rejected even with confirmation: the desk renews it ([renewal](renewal.md)). An item on loan to another patron is returned and lent in the same step, after confirmation or without it ([desk exceptions](desk-exceptions.md), item 31).
16. Checkout stores patron, item, desk branch, time, due date, and whether it is on-site. The item moves to the desk branch and ceases to be lost (Koha: `AddIssue`).
17. Loans are excluded from the import summary.

### Outside this part

18. Debt is covered by [patron accounts](account.md). Manual restrictions and current overdue loans come with the patron record. Holds the item fills are in [holds](holds.md), items 16 and 17. Lost card and invalid address (`GNA`, `LOST`) come with patron registration that records them. Elzevir has no parent item types, so Koha's parent-type limit rule does not apply here.

### On-site checkout (task 7.8)

19. On-site checkout is off unless the library turns it on under Administration > Policy choices ([policy choices](../operations/policy-choices.md), item 29) or, with nothing saved there, with `[circulation] on_site_checkouts = true` in `elzevir.toml` (Koha: `OnSiteCheckouts`, off by default). When it is off, the desk shows no on-site option and a request for one is treated as a regular checkout. `switch-from-koha` saves the value Koha had.
20. An on-site loan is due at 23:59 of the checkout day in the library time zone. No loan rule, hard due date, calendar, or patron expiry changes that date (Koha: `circ/circulation.pl` passes `today_due_date_and_time` to `AddIssue`, which then skips `CalcDateDue`).
21. Limits count on-site loans against `maxonsiteissueqty` (item 2). Every other check in item 8 applies as for a regular checkout.
22. An on-site loan is never renewed (Koha: `CanBookBeRenewed` returns `onsite_checkout`), and the patron record marks it "On site" in place of the renewals left.
23. Out of scope: `OnSiteCheckoutsForce` (on-site checkout for a blocked patron), `OnSiteCheckoutAutoCheck`, `SwitchOnSiteCheckouts` (turning overdue on-site loans into regular loans), and `SpecifyDueDate`.

### Explained refusals (item `W1-14`)

24. Every reason that refuses a checkout, or asks the staff to confirm it, shows as one line with four parts in this order: the fact, the value in force, the source of that value, and the next step ([interaction patterns](../interface/interaction-patterns.md), §1.8). Several reasons show as several lines, in the order of item 8. The decision does not change: only the text does.
25. The source of a rule value is the rule that decided, as the check found it: `too_many` returns the scope of the limit rule (item 6), and the screen names that scope (branch, patron category and circulation policy, "any" for an open dimension). The screen does not resolve the rules again. When no rule covers the loan, the line says that no circulation rule sets the limit here, so the limit is 0.
26. A library-wide value that decides a line (`noissuescharge` 5.00 and `AllFinesNeedOverride` on for the patron's own debt, `IssueLostItem` "alert" for a lost Item) reaches the check from the single policy resolution with its source, and the refusal carries that source ([ADR 0021](../../adr/0021-single-policy-resolution.md), §3; [policy choices](../operations/policy-choices.md)). The line names the value as the interface does, by the question its choice asks on the screen of the choices (“Above what debt can a patron not borrow?”), and says where it comes from: Koha's default, when nothing else set it; the `elzevir.toml` key that set it; or the value the library saved, with the version of the choices. **No refusal names a Koha preference**: a library that never used Koha does not know those names, so they stay on the screen of the choices, as the origin of each choice and as words to search by. A test reads every refusal, from every source and in both languages, and every message of the interface but the report of the switch from Koha, against the list of Koha's preferences. The screen resolves nothing again, so the line shows what decided this operation. `noissuescharge` is the choice `circulation.debt.checkout_debt_limit` (item `W1-8b`; [policy choices](../operations/policy-choices.md), item 23), and `AllFinesNeedOverride` is the choice `circulation.desk_blocks.all_fines_need_override` (item `W1-8c`; [desk exceptions](desk-exceptions.md), item 8); `IssueLostItem` is the choice `circulation.desk_blocks.lost_item_checkout` (item `W2-28`; desk exceptions, item 23). `AllowFineOverride`, `AllowTooManyOverride` and `AllowNotForLoanOverride` decide whether a reason refuses or asks to confirm; the line's verb shows that. `AllowFineOverride` is a choice since `W1-8c`, and a debt it lets through needs a desk exception (desk exceptions, item 10); the other two are choices since `W2-28`, and what they let through needs a desk exception too (desk exceptions, items 21 and 22).
27. The guarantees' and family limits come from the patron's category ([guarantors](guarantors.md), item 10). A line about another patron's data (their debt, a loan or a hold of theirs) states the amount or the fact and never names that patron.
28. The next step of a rule value depends on the account: with the permission that changes it, circulation policy for a rule and money and patron blocks for a choice of debt or blocks ([staff profiles](../operations/staff-profiles.md), item 43d), the line names where the rule is changed (Administration › Circulation rules); without it, the line says that only an account with that permission changes it. The value of a choice adds, in the same way, where the choice is changed (Administration › Policy choices) or who changes it, whatever it came from: a value saved there wins over the file and over Koha's default. A value with no choice yet has no screen to point to, so it adds no such step.
29. The lines, in English (pt-BR in the language pack):

| Reason | Fact and value | Source | Next step |
|---|---|---|---|
| Suspended until a date | Suspended until the date | The patron's restriction | Lift it in the patron's restrictions, or lend from that date |
| Suspended until lifted | Suspended, with no end date | The patron's restriction | Lift it in the patron's restrictions |
| Enrolment over | Enrolment ended on the date | The patron's record | Renew the enrolment |
| Debt over the limit | Owes the amount; the limit is the amount | The choice of the checkout debt limit, from its source (item 26) | Receive a payment in the patron's account |
| Guarantees' or family debt | They owe the amount; the limit is the amount | The patron category | Receive a payment |
| Loan limit (refused or to confirm) | Count of limit | The rule's scope, or no rule | Return a loan, change the rule (item 28), or open a desk exception while `AllowTooManyOverride` allows it |
| Category may borrow none | The limit is 0 | The rule's scope, or no rule | As above |
| Any debt (to confirm) | Owes the amount | The choice of confirming any debt, from its source (item 26) | Confirm, or receive a payment |
| Not for loan, withdrawn, restricted | The Item's status | The Item's record | Change the Item's status in the catalog |
| Lost (to confirm) | The Item is lost | The choice of the lost Item at checkout, from its source (item 26) | Confirm: lending marks it found |
| On loan to another patron, already with this patron, held for another patron | The fact | The loan or the hold | Check it in first; for this patron, renew instead; for a hold, confirm |

### The due date before the checkout (item `W2-16`)

30. **Before any reading**, the patron record shows beside the checkout field the due date a checkout would give now: "(policy): due (date)". The policy is the one of most of the latest 200 loans of the library or, before the first loan, of most of its first 200 Items; the rules and the calendar are those of the desk's branch, and the patron's category and expiry count as in the checkout. It is information and refuses nothing. With "on site" ticked it is not shown, since that loan ends today (item 20).
31. **An Item that waits for confirmation or a desk exception** shows its own due date beside its barcode, by its own policy and the branch that holds it (item 13), so the staff confirm knowing the date. When what it asks to confirm is a shorter loan, that line already says both dates ([high holds](high-holds.md)) and this one is left out. Neither is it shown for an Item on loan, which is renewed or returned first.
32. The date told and the date given come from the same functions (item 10, [due date](due-date.md)). Nothing is shown when the period gives no date, or when there is no Item yet. Koha shows the date only after the checkout, or before it when the staff typed one (`SpecifyDueDate`); choosing the date comes in the item's next pull request.

## 2. Origin in Koha

- `C4::Circulation::CanBookBeIssued` (order of rejections, preferences).
- `C4::Circulation::TooMany` and `_check_max_qty`.
- `C4::Circulation::GetBranchBorrowerCircRule` (`patron_maxissueqty`).
- `circ/circulation.pl` (`today_due_date_and_time` for on-site checkout).
- `C4::Circulation::AddIssue`, `GetLoanLength`, `GetHardDueDate`, `_GetCircControlBranch`; `Koha::CirculationRules::get_effective_daysmode`.
- Tests: `t/db_dependent/Circulation/TooMany.t`.

## 3. Parity

`exigida`. Evidence: `crates/elzevir-domain/src/checkout.rs` tests port cases from `TooMany.t` (no rules, limits of 0, no on-site limit, on-site checkout filling that limit, blank limit, general and specific rules, patron limit, Perl numbers) and the order of `CanBookBeIssued`. `crates/elzevir-store/tests/checkout.rs` checks out through the command against the database: due date with calendar, renewal requested, limit, no rule, patron and item rejections, lost item. `crates/elzevir/tests/checkout_oracle.rs` replays each oracle response through the command in `scenarios/circulacao/emprestimo.koha.json` (no loans, limit 0, withdrawn item, policy limit, policy with its own limit not counting against the general limit, renewal, patron limit, general limit) and compares `blockers`, `confirms`, and `warnings` keys, count, maximum, and rule. `tools/checkout-recorder/record.py` records by checking out to the example patron in the disposable VM, querying `GET /api/v1/checkouts/availability`, checking everything back in, and verifying that rules and loans returned to their original state.

On-site checkout (items 19 to 22): `crates/elzevir-store/tests/in_library.rs` and `crates/elzevir/tests/holds_to_pull.rs`, and a [desk day](../migration/desk-day.md) on a copy of the oracle (2026-12-03) with an on-site checkout, its refused renewal, a regular checkout and its renewal gave 6 of 6 steps the same as Koha.

## 4. Edge cases

1. Rule text `"4 books"` means 4. Text `"many"` means 0, and nothing can be checked out.
2. An all-policy rule with a limit of 3 and a rule specific to the DVD policy: DVD loans do not count against the 3.
3. Renewal while at the limit: asks for no limit confirmation.

## 5. Deviations

None.
