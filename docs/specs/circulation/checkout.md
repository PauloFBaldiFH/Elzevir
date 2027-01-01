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
   - an on-site loan counts toward the loan limit too while `circulation.loans.on_site_counts_in_limit` is on (Koha: `ConsiderOnSiteCheckoutsAsNormalCheckouts`, on; [policy choices](../operations/policy-choices.md), item 77), so it needs room in both limits. With it off, each kind of loan counts only against its own limit: on-site loans leave the loan limit free, and an on-site loan goes ahead when the loan limit is full. The situation of the patron's record counts the same way as the checkout;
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
12. Trim surrounding spaces from the barcode (Koha: `barcodedecode` without a filter). Unknown barcode, unknown patron, or unknown desk branch is rejected. A book of the library that is not in the collection gets a [minimal record](desk-record.md) first, without leaving the patron's record (its items 18 to 23).
12a. **What is done to a scanned barcode (`W2-28`, twenty-first group).** `circulation.loans.barcode_filter` (Koha: `itemBarcodeInputFilter`, nothing) reads what a scanner or a person typed before the Item is looked for, always after the spaces around it are gone:
    - `whitespace` takes every space out, inside the barcode too;
    - `cuecat` decodes the third part of what a CueCat reader sends;
    - `T-prefix` turns a `T`, a digit and a number into `T` and seven digits, without that first digit; `T0` and the rest stay, and a number alone gets the `T`;
    - `EAN13` puts zeros before a shorter code whose check digit is right, such as a UPC-A, up to 13 digits.

    The store reads the barcode in one place, so checkout, return, renewal, holds, transfers, self-checkout, the Item status page, Item lists, the inventory by list and the one at the shelf, course reserves, a hold for any edition, the catalog's search by barcode and the account entries find the same Item from the desk, the OPAC, the API and SIP2. A test lists every query by barcode of the store, and a new one that does not pass there fails it (audit of rules, CFG-8). What was typed stays in the messages and in `audit_log`. A barcode typed or scanned into the grid of Items, the minimal record of the desk, the copies of a serial issue or those of an order line is read the same way when it is saved (Koha: `Koha::Item::store`), so the label is found at the desk. The undo of a checkout goes by the Item's own barcode, not by what was scanned. The Items saved before a filter was chosen keep their barcodes, and so do imported ones: a library that turns a filter on checks that its Items have the barcode the filter gives.
    Text that is not in the form the filter reads stays as it is. Koha turns some of it into a barcode nobody has (`T-prefix` makes `T0000000` of any word); the answer is the same, "unknown barcode", with what was typed shown. Koha's `libsuite8` filter does not exist: it writes the branch's code into the barcode, and a branch has no code here.
13. The controlling branch is the one the network chose ([which branch supplies the rule](branch-rules.md), items 2 to 5): the branch where the item is, unless the library says otherwise. The patron's current loans count by the branch each one belongs to. The due date uses the controlling branch's rules and calendar, without opening hours or `ReturnBeforeExpiry` (the defaults), and is truncated to the minute.
14. Blockers reject with their list. Required confirmations reject with their list until staff confirm. Warnings are returned with checkout.
15. An item the patron already has is rejected even with confirmation: the desk renews it ([renewal](renewal.md)). An item on loan to another patron is returned and lent in the same step, after confirmation or without it ([desk exceptions](desk-exceptions.md), item 31).
16. Checkout stores patron, item, desk branch, time, due date, and whether it is on-site. The item moves to the desk branch and ceases to be lost (Koha: `AddIssue`).
17. Loans are excluded from the import summary.

### Outside this part

18. Debt is covered by [patron accounts](account.md). Manual restrictions and current overdue loans come with the patron record. Holds the item fills are in [holds](holds.md), items 16 and 17. Lost card and invalid address (`GNA`, `LOST`) are restrictions here, and the switch from Koha places them ([patrons](../migration/koha-patrons.md), item 15b). Elzevir has no parent item types, so a limit counts the Items of its own type alone ([DEV-0066](../../known-deviations.md)).

### On-site checkout (task 7.8)

19. On-site checkout is off unless the library turns it on under Administration > Policy choices ([policy choices](../operations/policy-choices.md), item 29) or, with nothing saved there, with `[circulation] on_site_checkouts = true` in `elzevir.toml` (Koha: `OnSiteCheckouts`, off by default). When it is off, the desk shows no on-site option and a request for one is treated as a regular checkout. `switch-from-koha` saves the value Koha had.
20. An on-site loan is due at 23:59 of the checkout day in the library time zone. No loan rule, hard due date, calendar, or patron expiry changes that date (Koha: `circ/circulation.pl` passes `today_due_date_and_time` to `AddIssue`, which then skips `CalcDateDue`).
21. Limits count on-site loans against `maxonsiteissueqty` (item 2). Every other check in item 8 applies as for a regular checkout.
22. An on-site loan is never renewed (Koha: `CanBookBeRenewed` returns `onsite_checkout`), and the patron record marks it "On site" in place of the renewals left.
23. **From on-site to regular in one step (`W2-29`).** While `circulation.loans.switch_on_site` is on (Koha: `SwitchOnSiteCheckouts`, off; [policy choices](../operations/policy-choices.md), item 78), a patron who borrows the Item they are using on site takes it home without a separate return. The on-site loan ends as a return at the desk, with what a late one brings, and the regular loan starts with its own due date; the desk is told so. The loan that ends leaves room in the loan limit when on-site loans count toward it (item 4; Koha's `$delta`). Every other check applies as for any checkout. With the choice off, the desk returns the Item first, as before.
    Two differences from Koha. An on-site checkout of an Item the patron already has on site is still refused: Koha "switches" it to the same on-site loan, which counts one more checkout and changes nothing. And a reading within five minutes of the on-site checkout never switches it ([barcode scan](../catalog/barcode-scan.md), item 30): a reader that beeps twice must not send home a book lent for the reading room. Koha rewrites the loan in place; here both loans stay in the History and in the reports.
23a. **Proof.** The proof of items 4 and 23 against the oracle is `tools/koha-parity/on_site.pl`: 64 cases of both choices, the loans the patron has and the kind of checkout.
23b. **On-site use by who cannot borrow (`W2-29`).** While `circulation.loans.on_site_when_blocked` is on (Koha: `OnSiteCheckoutsForce`, off; [policy choices](../operations/policy-choices.md), item 81), an on-site checkout goes ahead whatever would refuse a regular one: a suspended patron, overdue loans, an ended enrolment, a debt over the limit, the loan limits, an Item not for loan, withdrawn or restricted, or one held for another patron. The desk is told each of these once the loan is made; Koha says nothing. What a regular checkout sends to a [desk exception](desk-exceptions.md) goes ahead the same way, without one: the library already decided it for on-site use. What asks any desk account to confirm still asks, as in Koha, and an unknown barcode or an Item the patron already has is still refused. A regular checkout changes nothing, and neither the OPAC nor SIP2 lends on site.
23c. **Keeping the box (`W2-29`).** While `circulation.loans.keep_on_site` is on (Koha: `OnSiteCheckoutAutoCheck`, off; policy choices, item 82), "On site" stays checked after an on-site loan, for the next Item of the same patron. It never passes to another patron's record.

### A patron younger than the audience of the work (`W2-29`)

23d. **The check.** The choice `circulation.desk_blocks.younger_than_audience` ([policy choices](../operations/policy-choices.md), item 85; Koha: `AgeRestrictionMarker` and `AgeRestrictionOverride`) says what happens when the audience of the Work starts at an age the patron does not have on the day of the checkout: **lend** (Koha's default), **ask to confirm**, which any desk account does, or **refuse**. The refusal and the question name the age, the choice that minds it and what to do, and do not show the age of the patron. A patron with no date of birth, and a Work whose audience states no age, are never stopped, as in Koha. On site, item 23b applies.
23e. **The age in the audience.** Elzevir has no field of its own for a classification: it reads the target audience as written on the Work (`bf:intendedAudience`, MARC21 `521$a`), so the same text the public sees decides. It reads the first age, from 1 to 21, written as:
    - a classification or a word for age before the number: `FSK`, `USK`, `PEGI`, `BBFC`, `DJCTQ`, `ClassInd`, `age`, `idade`, `edad`, `âge` ("PEGI 12", "Ages 8-12"), and Finland's `K16`;
    - a number of years: "14 anos", "12 years", "16 años", "10 ans"; the lower end of a range ("6 a 10 anos" is 6);
    - a number with a plus sign: "16+", "+16".

    An age that is only a ceiling ("até 10 anos", "children under 8 years") states none, unless the text refuses who is under it ("não recomendado para menores de 16 anos" is 16). School grades state none.
    **Difference from Koha, on purpose.** Koha reads the number after a marker the library types in a preference, and nothing until it does. Here the usual ways are read with nothing to configure, which also reads "16 anos", with no marker in Koha. A library whose marker is another word writes the age in one of the ways above. "K 16", apart, is not read, as a "K" may be any letter. The coded audiences (`maudience`: adult, juvenile) state none: they tell the level of the content, not who may borrow it, and reading them would keep young people from most of a general collection. Koha does not read them either.
23f. **Holds and the switch.** While the choice asks or refuses, a hold of the title for a younger patron is refused (`ageRestricted`), before the other rules of the Item ([holds](holds.md), item 4): the desk may place it by a [desk exception](desk-exceptions.md) when the library lets it, and the OPAC sends the patron to the desk. Koha refuses the hold only in a library whose framework maps the age to a field. The switch from Koha brings the two preferences as one choice. Self-checkout never confirms, so it refuses in both cases.
    **Proof.** `tools/koha-parity/audience_age.pl`: the age of 18 texts, and the checkout and the hold of a patron one day short of the age, of that age and with no date of birth, without a marker and with one, under each value of the override.

### A title the patron already borrowed (`W2-29`)

23g. **The question.** While `circulation.desk_blocks.ask_previous_loan` is on (Koha: `CheckPrevCheckout`, off; [policy choices](../operations/policy-choices.md), item 89), the desk asks any account to confirm the loan of a title the patron already borrowed: another Item of the Instance is with them now (`CURRENTISSUE`), or one came back (`PREVISSUE`) in the days of `circulation.desk_blocks.previous_loan_days` (Koha: `CheckPrevCheckoutDelay`; 0 is any time). It serves who chooses books for a patron, such as a patron served at home. Of a title the library subscribes to only the same Item counts, as each issue is an Item of it. A copy that left the collection counts too, although Koha forgets it: it was the same title. When the choice about several copies asks of the copy the patron has now ([desk exceptions](desk-exceptions.md), item 33), it is asked once. Reading an Item the patron already has renews it or not as before, without this question.
23h. **Only who keeps a reading history.** The question is asked only of a patron who agreed to keep a reading history ([data protection](lgpd.md)), and nothing is read of the others: their returned loans carry no name, so an answer about them would be a history kept without consent. The question says only that the title was borrowed before, with no date and no list, and it is not kept with the loan. The agreement takes the place of Koha's exceptions by Item type, category and patron (`softno`, `softyes`): in Koha they pick who is asked about, and here each patron does it for themselves, which a library cannot do for them. An offline loan brought to the server does not record it.
23i. **Self-checkout** says it to the patron, in Koha's words, and lends, as Koha's terminal does unless its account blocks it.
    **Proof.** `tools/koha-parity/previous_loan.pl`: 96 cases of the four values of the preference, of 0 and 30 days, of a serial and another record, and of the loans the patron had.

### The parts of an Item (item `W2-15`)

23j. An Item that comes with parts ([Items](../catalog/item-batches.md), item 19) tells them in the answer of its checkout. While `circulation.loans.confirm_parts` is on (Koha: `CircConfirmItemParts`, off; [check-in](check-in.md), item 34), the desk is asked to confirm instead that every part goes with it (`ADDITIONAL_MATERIALS`), and any desk account confirms. A loan the desk extends asks as well, as in Koha. Self-checkout never confirms, so it sends the patron to the desk. The pieces of a kit are told the same way, with what is already missing of them ([kits](kits.md), item 9).

### Explained refusals (item `W1-14`)

24. Every reason that refuses a checkout, or asks the staff to confirm it, shows as one line with four parts in this order: the fact, the value in force, the source of that value, and the next step ([interaction patterns](../interface/interaction-patterns.md), §1.8). Several reasons show as several lines, in the order of item 8. The decision does not change: only the text does.
24a. **A yes answers what was asked (EMP-13 of the audit of 2026-12; DEV-0095).** The page that asks to confirm sends back what it asked: each reason and, for a debt, an amount; for overdue loans, how many; for a status, which. When something else needs confirming by then, as a hold placed on the OPAC while the patron looked for the money or a debt that grew, nothing is lent and the page asks again, with everything there is now. When nothing needs confirming any more, the Item is lent. Koha has one yes for whatever it finds (`issueconfirmed`). A terminal asks and answers within one message, and an exception opened with its reason follows the same rule.
25. The source of a rule value is the rule that decided, as the check found it: `too_many` returns the scope of the limit rule (item 6), and the screen names that scope (branch, patron category and circulation policy, "any" for an open dimension). The screen does not resolve the rules again. When no rule covers the loan, the line says that no circulation rule sets the limit here, so the limit is 0.
26. A library-wide value that decides a line (`noissuescharge` 5.00 and `AllFinesNeedOverride` on for the patron's own debt, `IssueLostItem` "alert" for a lost Item) reaches the check from the single policy resolution with its source, and the refusal carries that source ([ADR 0021](../../adr/0021-single-policy-resolution.md), §3; [policy choices](../operations/policy-choices.md)). The line names the value as the interface does, by the question its choice asks on the screen of the choices (“Above what debt can a patron not borrow?”), and says where it comes from: Koha's default, when nothing else set it; the `elzevir.toml` key that set it; or the value the library saved, with the version of the choices. **No refusal names a Koha preference**: a library that never used Koha does not know those names, so they stay on the screen of the choices, as the origin of each choice and as words to search by. A test reads every refusal, from every source and in both languages, and every message of the interface but the report of the switch from Koha, against the list of Koha's preferences. The screen resolves nothing again, so the line shows what decided this operation. `noissuescharge` is the choice `circulation.debt.checkout_debt_limit` (item `W1-8b`; [policy choices](../operations/policy-choices.md), item 23), and `AllFinesNeedOverride` is the choice `circulation.desk_blocks.all_fines_need_override` (item `W1-8c`; [desk exceptions](desk-exceptions.md), item 8); `IssueLostItem` is the choice `circulation.desk_blocks.lost_item_checkout` (item `W2-28`; desk exceptions, item 23). `AllowFineOverride`, `AllowTooManyOverride` and `AllowNotForLoanOverride` decide whether a reason refuses or asks to confirm; the line's verb shows that. `AllowFineOverride` is a choice since `W1-8c`, and a debt it lets through needs a desk exception (desk exceptions, item 10); the other two are choices since `W2-28`, and what they let through needs a desk exception too (desk exceptions, items 21 and 22). When the limit is an exception of a branch or of the patron category ([policy choices](../operations/policy-choices.md), items 109 to 113), the source names which one.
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
| Chosen date after the loan period (exception) | The date chosen, and when the period ends | The loan period and the calendar of the policy | Open a desk exception, or who can; or an earlier date |
| Not for loan, withdrawn, restricted | The Item's status | The Item's record | Change the Item's status in the catalog |
| Item of another branch, kept apart | The Item's branch | The choice that keeps branches apart, from its source (item 26) | Lend it at that branch |
| Patron of another branch, kept apart (to confirm) | The patron's branch | The choice that keeps branches apart, from its source (item 26) | Confirm |
| Lost (to confirm) | The Item is lost | The choice of the lost Item at checkout, from its source (item 26) | Confirm: lending marks it found |
| On loan to another patron, already with this patron, held for another patron | The fact | The loan or the hold | Check it in first; for this patron, renew instead; for a hold, confirm |

### The due date before the checkout (item `W2-16`)

30. **Before any reading**, the patron record shows beside the checkout field the due date a checkout would give now: "(policy): due (date)". The policy is the one of most of the latest 200 loans of the library or, before the first loan, of most of its first 200 Items; the rules and the calendar are those of the desk's branch, and the patron's category and expiry count as in the checkout. It is information and refuses nothing. With "on site" ticked it is not shown, since that loan ends today (item 20). Where a loan costs something, its fee is beside the date ([fees of loans](rental-fees.md), item 9).
31. **An Item that waits for confirmation or a desk exception** shows its own due date beside its barcode, by its own policy and the controlling branch (item 13), so the staff confirm knowing the date. When what it asks to confirm is a shorter loan, that line already says both dates ([high holds](high-holds.md)) and this one is left out. Neither is it shown for an Item on loan, which is renewed or returned first. The fee of that loan is beside its date too.
32. The date told and the date given come from the same functions (item 10, [due date](due-date.md)). Nothing is shown when the period gives no date, or when there is no Item yet. Koha shows the date only after the checkout, or before it when the staff typed one (`SpecifyDueDate`, items 33 to 37).

### The due date chosen at the desk (item `W2-16`)

33. **Another date for the loan.** An account with the "Choose the due date" permission ([staff profiles](../operations/staff-profiles.md), item 41) has "Return by another date" under the checkout field, opened with `F7` (`F6` is the return date of the Check-in scope, on every screen): a day, and "Keep for this service". The loan is then due at 23:59 of that day, as a loan period in days is, whatever the calendar, the loan period, the hard due date, and the end of the enrolment say, which is what Koha does with the date it is given (`duedatespec`; the recording lends until a Sunday, a holiday, and a day after the enrolment ends). Only the desk has the field: SIP2, the OPAC, and the checkout from the catalog and the header lend for the loan period.
34. **A day before the checkout** asks to be confirmed (Koha: `INVALID_DATE`), because the loan starts overdue; it serves a loan written on paper before. Any account that may choose the date confirms it. Today asks nothing.
34a. **The rules can do it too (EMP-2 of the audit of 2026-12).** A hard due date of a term that ended, or an enrolment that ended with "return before the enrolment ends" on, makes the loan due before today: it starts overdue, and is fined from that day on. The desk is asked before lending, with the same reason (Koha: `INVALID_DATE`, for a date chosen or computed), and any desk account confirms it. The question names the date and where it comes from. A self-check terminal has nobody to confirm and refuses, as in Koha ("Item cannot be issued: INVALID_DATE"). The [loan simulator](loan-simulator.md) says it asks, and the [rules screen](rules.md) says it beside a hard due date that has passed, unless the date is a floor (comparison 1), where it changes nothing. An on-site loan ends today and asks nothing; one written down at a desk without the server already happened and is recorded as it was.
35. **How long it lasts.** The date serves the next reading, and the field is empty again after it. An Item just lent and read again ([barcode scan](../catalog/barcode-scan.md), item 30) empties it too, since nothing is left to lend. With "Keep for this service" it stays for every reading until the field is emptied or closed, or the service ends (interface §24.4, item 5): the next patron, "End service", and the time without activity all drop it. While a date is in force the field is a colored strip that says so, and the due date of item 30 is not shown. A refusal and a confirmation leave the date in its field. It serves every code of a list ([barcode scan](../catalog/barcode-scan.md), item 23) and, while codes of the list are still not lent, stays with them. An Item offered by the search of the catalog ([desk search](desk-search.md), item 5) is lent until it too. The server lends by the date in the form that was sent, which is the one on the screen, and never by one it remembers.
36. **The server checks it.** From an account without the permission the server refuses any date, sooner ones too, and lends nothing. What is not a date is refused, not taken as an empty field.
37. **The ceiling is the due date of the loan period**, as item 10 calculates it, with the enrolment's end when the library turned that on. Up to it nothing is asked. After it the checkout needs a [desk exception](desk-exceptions.md) with its reason, from an account with that permission; Koha asks nothing. When many patrons wait for the record ([high holds](high-holds.md)), a date up to the shorter due date asks nothing, and a later one asks for the shorter loan: confirming lends for the shorter period, and "Keep the loan period" lends until the chosen date, still under the ceiling. An on-site loan ends today, and the field is not shown while "on site" is ticked (item 20). The patron's and the Item's History say which date the desk asked for.

### Undoing a checkout (item `W2-34`)

38. **A checkout made by mistake is undone at the desk**, and only there ([ADR 0024](../../adr/0024-undoing-a-checkout.md)): SIP2, the OPAC, the API and the automatic runs never undo. It is offered within the service in progress in which the Item was lent (interface §24.4). After that the way back is a check-in. Undoing is not a check-in: it asks nothing of the return rules and starts no transfer.
39. **Who, and why.** The account that made the checkout undoes it; another account needs the desk exception permission ([desk exceptions](desk-exceptions.md)). The writer checks it by the account of the checkout in the audit log, whatever the page showed. A reason is always required, from the register of reasons of the desk exceptions, or written while the register offers none.
40. **What goes back.** In one transaction:
    - the loan leaves the open loans and does not enter the returned ones, so neither the reading history nor the circulation report sees it;
    - the Item is again in the branch that held it, and lost again, with its date, if the checkout found it so (item 16);
    - the status and the location that the library's rules changed at the checkout ([lost items](lost-items.md), items 5 to 7) are again what they were (EMP-12 of the audit of 2026-12: an Item could stay not for loan with no apparent reason);
    - the borrower's hold that the checkout filled is as it was: waiting for pickup with its last day, or at its place in the queue, suspended if it was, with the queue renumbered ([holds](holds.md), item 17). It keeps its number, which a hold placed in between no longer takes ([history](../catalog/history.md), section 4, item 8). Where one placed by an older version has it, the hold comes back with a new number. A hold of another patron over which the Item was lent never changed;
    - the Item leaves the patron's checkout notice that has not gone out, and an empty notice is not sent. A notice already sent stays, and does not stop the undo;
    - the day of the patron's latest checkout goes back, unless another checkout has it;
    - the charges of the loss and the claim of a return that the checkout closed with no credit, where the library gives nothing back ([lost items](lost-items.md), item 16), are open again, so that a later finding still gives back what the rules say;
    - the patron's on-site loan of the Item that became this one is open again, and the desk is told. It leaves the returned loans, and its place in a checkout notice that has not gone out comes back.

    The checkout answers with what it found, and the service keeps it; nothing of it is stored with the loan, so an ended service leaves nothing behind.
41. **When it is refused**, with nothing written: the loan is not open (returned, or undone already, so an undo sent twice does nothing the second time); it was renewed, or the automatic renewal tried; the account has a charge for it; a notice of its due date exists; any other operation touched the Item (a hold placed on it, a transfer, a change of status or of its record); or the checkout found a lost Item and gave money back or charged for it ([lost items](lost-items.md), items 9 to 15), which an undo would have to charge again; or the checkout ended an on-site loan that was late, whose end charged or suspended as the rules say. Each of these leaves the check-in as the way back, and the refusal says so.
42. **The History keeps both.** `audit_log` keeps the checkout as it was written and the undo, with its account, reason and instant. The patron's, the Item's and the hold's History show “Lent” and “Checkout undone”, with the reason.
43. The checkout and the undo touch the loan, so the availability in the OPAC and in the index follows both.
44. **“Lent in this service”.** While something is lent in the service in progress, the patron record lists it below the results of the checkout, the latest first: title, barcode, due date, and “Undo checkout”. It has what was lent from the record, read alone or in a list ([barcode scan](../catalog/barcode-scan.md), item 23), and what was lent from the catalog to the patron being served (interface §24.4). An Item returned, undone, or lent again elsewhere leaves the list. One that was renewed, or that settled the charges of a loss, stays without the button and says to return it. The list belongs to the staff session: another browser, another patron's record opened in between, “End service” and the time without activity all empty it, and what the session kept goes with it.
45. **Undoing asks why first.** The button shows the reason form in the place of the desk exception's, with the focus in it: the library's reasons and a note, or a required text while there are none. Only the second button undoes. The answer says that the checkout is undone and, when it is so, that the hold is back, and the focus returns to the barcode field. A missing reason keeps the form with the note already written, as in the desk exception's; any other refusal says to return the Item.

## 2. Origin in Koha

- `C4::Circulation::CanBookBeIssued` (order of rejections, preferences).
- `C4::Circulation::TooMany` and `_check_max_qty`.
- `C4::Circulation::GetBranchBorrowerCircRule` (`patron_maxissueqty`).
- `circ/circulation.pl` (`today_due_date_and_time` for on-site checkout; `duedatespec` and `stickyduedate` for the date typed at the desk, items 33 to 35).
- `C4::Circulation::AddIssue`, `GetLoanLength`, `GetHardDueDate`, `_GetCircControlBranch`; `Koha::CirculationRules::get_effective_daysmode`.
- Tests: `t/db_dependent/Circulation/TooMany.t`.

## 3. Parity

`exigida`. Evidence: `crates/elzevir-domain/src/checkout.rs` tests port cases from `TooMany.t` (no rules, limits of 0, no on-site limit, on-site checkout filling that limit, blank limit, general and specific rules, patron limit, Perl numbers) and the order of `CanBookBeIssued`. `crates/elzevir-store/tests/checkout.rs` checks out through the command against the database: due date with calendar, renewal requested, limit, no rule, patron and item rejections, lost item. `crates/elzevir/tests/checkout_oracle.rs` replays each oracle response through the command in `scenarios/circulacao/emprestimo.koha.json` (no loans, limit 0, withdrawn item, policy limit, policy with its own limit not counting against the general limit, renewal, patron limit, general limit) and compares `blockers`, `confirms`, and `warnings` keys, count, maximum, and rule. `tools/checkout-recorder/record.py` records by checking out to the example patron in the disposable VM, querying `GET /api/v1/checkouts/availability`, checking everything back in, and verifying that rules and loans returned to their original state. A hard due date that has passed (item 34a) is compared with the five cases of `crates/elzevir-store/tests/data/koha-renewal-dates-oracle.tsv`, recorded by `tools/koha-parity/renewal_dates.pl`: the desk is asked where Koha asks.

On-site checkout (items 19 to 22): `crates/elzevir-store/tests/in_library.rs` and `crates/elzevir/tests/holds_to_pull.rs`, and a [desk day](../migration/desk-day.md) on a copy of the oracle (2026-12-03) with an on-site checkout, its refused renewal, a regular checkout and its renewal gave 6 of 6 steps the same as Koha.

Chosen due date (items 33 to 37): `tools/koha-parity/chosen_due_dates.pl` recorded 17 cases on the oracle (`crates/elzevir-store/tests/data/koha-chosen-due-dates-oracle.tsv`), and `crates/elzevir-store/tests/checkout_policy_choices/chosen_due.rs` replays the 15 the field can send, all with Koha's due date. The other 2 give a time, or none, which the field does not send.

Undoing (items 38 to 45) has no Koha scenario, because Koha has no such operation. `crates/elzevir-store/tests/checkout_policy_choices/undo.rs` compares every row of every table before the checkout and after the undo, for a suspended hold in the middle of the queue, a hold waiting for pickup, a lost Item, and an Item held for another patron, and covers each refusal of item 41 and each account of item 39. `crates/elzevir/tests/service_in_progress.rs` covers the list and the form over HTTP (items 44 and 45).

## 4. Edge cases

1. Rule text `"4 books"` means 4. Text `"many"` means 0, and nothing can be checked out.
2. An all-policy rule with a limit of 3 and a rule specific to the DVD policy: DVD loans do not count against the 3.
3. Renewal while at the limit: asks for no limit confirmation.

## 5. Deviations

DEV-0016 in [known deviations](../../known-deviations.md): a chosen due date after the loan period needs a desk exception. DEV-0020: a checkout made by mistake can be undone (items 38 to 43).
