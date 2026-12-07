# Budgets, funds and currencies (v0)

> Status: v0, task 11.3 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 11, approved by Paulo on 2026-12-06 with PR #537). Paulo moved it ahead of 11.2 on 2026-12-07, since 11.2 waits for Phase 10's vendor registry (10.4) and this task needs no vendor. Base: [purchase suggestions](suggestions.md), [staff profiles](../operations/staff-profiles.md), [Koha cutover](../migration/koha-cutover.md), [Koha verification](../migration/koha-verification.md).

A library spends its acquisitions money from **budgets** (a period with a total, such as "2027") divided into a tree of **funds** (such as "Books > Children"). Each order line of task 11.4 is charged to one fund, and each fund shows how much it was given (allocated), how much is waiting on open lines (ordered), how much was received or invoiced (spent), and what is left (available). Prices in a foreign **currency** are converted at the currency's rate. Koha calls the budget a "budget period" (`aqbudgetperiods`) and the fund a "budget" (`aqbudgets`); this specification uses the library's words. Task 11.3 is delivered in three parts:

- **11.3a**: currencies, their page and permission, and their switch (items 1 to 7).
- **11.3b**: budgets and the fund tree, who may use a fund, the totals as one pure function, and the suggestion's fund and price (items 8 to 23), in three parts:
  - **11.3b1**: budgets and funds with their rules, pages and permissions (items 8 to 15 and 23), in three steps: the rules as pure functions (b1a), their storage, commands and permissions (b1b), and the pages (b1c: the budget list in c1, the fund tree in c2a, and who may use each fund, with the desk the staff member works at, in c2b);
  - **11.3b2**: the totals of a fund and of its subtree and its warnings (items 16 to 20) as one pure function (b2a), proven against Koha's sums on recorded order lines (b2b); the budget page shows them, and `[acquisitions]` takes the two settings of item 19, once order lines exist (task 11.4), since before it every total is zero;
  - **11.3b3**: the switch of budgets, funds and their users, and the suggestion's fund, price and currency (items 21 and 22).
- **11.3c**: closing the year: copying a budget with its funds and moving unreceived lines (items 24 to 27), with the ADR on prices and the cent.

Order lines, invoices and their adjustments arrive with tasks 11.4 and 11.5; until then every fund's ordered and spent amounts are zero, and items 17 to 20 are written and proven with recorded lines.

## 1. Behavior

### Currencies (11.3a)

1. **The currency.** A currency is a code from the official ISO 4217 list (three capital letters, the codes of the list published by the maintenance agency, embedded at build time like the other official lists, leaving out the funds and the codes with no minor unit, such as gold, testing and "no currency"), a symbol of 1 to 5 characters, whether the symbol comes before the amount and whether a space separates them, and a rate. Each code is used once. Koha's free-text `currency` name is not kept: the code is the name.
2. **The rate.** The rate says how much one unit of the currency is worth in the library's currency: a foreign price times the rate is the price in the library's currency (Koha: `acq.js`, `calcNeworderTotal`, `listprice * exchangerate`). It is kept as an integer of hundred-thousandths (5 decimal places, as Koha's `float(15,5)`), greater than zero and at most 99,999.99999.
3. **The active currency.** Exactly one currency is active once any exists: the library's own, in which every amount of budgets, funds and lines is kept. Its rate is always 1 (Koha's form forces 1.0 for the active one). Making another currency active takes the flag from the old one in the same write (Koha: `Koha::Acquisition::Currency::store`) and sets the new one's rate to 1; amounts already stored are not converted, so the page warns before the change once any budget exists. The active currency cannot be archived or deleted.
4. **Archive.** An archived currency stays on what used it and is no longer offered for new vendors and lines (Koha: `archived`).
5. **Delete.** A currency used by a vendor (task 11.2) or an order line (task 11.4) cannot be deleted; it can be archived. Koha shows the counts and deletes anyway; the Elzevir refuses, since a line's price would lose its currency.
6. **The page.** `/equipe/aquisicao/moedas` lists the currencies (code, symbol, rate, active, archived) and adds, edits, archives and deletes them, with the permission `currencies` (Koha: `currencies_manage`). A library with no currency sees a note asking for its own.
7. **The switch.** `migrate-koha` brings `currency`:
   - the code is `isocode` when it is a valid ISO 4217 code, otherwise `currency` when it is one; otherwise the row is listed in the report, and `--currency NAME=CODE` (repeatable) names its code, as `REAL=BRL` for the copy's active currency, whose `isocode` is empty;
   - the rate, symbol, position, space, active and archived flags come as they are (a missing symbol becomes the code, a longer one is cut to 5 characters, both counted); a code the Elzevir already has stays as it is, so running the switch again adds nothing, and an active Koha currency that is new takes the place of the Elzevir's active one; a rate with more than 5 decimal places cannot occur (Koha's column has 5); a rate of 0 or empty is listed and the row is left out, except the active one, which gets 1;
   - two Koha rows that give the same code are listed and the second is left out; Koha's name stays beside the code (table `koha_currencies`) so later tasks map vendors, lines and suggestions to the currency; `--currency` wins over `isocode` and the name, since the person running the switch typed it;
   - a dump with no active currency, or whose active one is left out, is reported, and the switch asks for `--currency`;
   - `verify-koha` compares the currencies by Koha name: code, rate, symbol and flags; it takes the same `--currency` names as the switch, and a currency it would leave out but finds in the Elzevir is a difference without a cause.
   - Proof: `tools/koha-parity/currencies_switch.pl` stored fictional currencies with Koha's own code on the oracle, inside a transaction undone afterward, and recorded them in `crates/elzevir-store/tests/data/koha-currencies-oracle.sql`. Koha accepted a second currency with USD's ISO code, one without a rate and one without a symbol, and storing an active currency took the flag from the other each time. The store replays the stores and keeps the same active currency after each one, and the CLI test runs `migrate-koha` and `verify-koha` on the recording.

### Budgets and funds (11.3b)

8. **The budget.** A budget has a description (1 to 200 characters), a first and a last day (the last not before the first), a total (an amount in the active currency, optional; a total of zero means none, as Koha's `check_parent_total.pl` reads it), active and locked flags. Koha: `aqbudgetperiods`. Active budgets are the ones whose funds are offered for new lines; a locked budget's funds and amounts cannot be changed (Koha hides the edit links of a locked budget's funds).
9. **The fund.** A fund belongs to one budget and has a code (1 to 30 characters, unique within its budget without regard to case, since the year close and the switch match funds by code and Koha's database compares codes without case), a name (1 to 80 characters), an optional parent fund of the same budget, an optional branch, an allocated amount (zero or more), two optional warning thresholds (a percentage of the allocated amount with two decimal places, up to 1,000%, and an amount; zero means none, as Koha's default), notes, an optional owner (a staff account) and who may use it (item 12). Koha: `aqbudgets`.
10. **Amounts given.** The funds without a parent cannot be given together more than the budget's total, when it has one; the children of a fund cannot be given together more than their parent (Koha: `admin/check_parent_total.pl`, return codes 2 and 1). Editing a fund counts its own old amount as free. Lowering a fund below what its children were given, or a budget's total below what its top funds were given, is refused too, so the rule holds after every change. Koha warns in the browser and saves anyway, and does not warn at all when nothing is free (its check reads a free amount of 0 as "no limit"); the Elzevir refuses with the amount still free. Amounts are kept in millionths (Koha's `decimal(28,6)`) and typed with the reader's decimal mark (a comma in Portuguese, a point in English), the other mark grouping thousands.
11. **Moving a fund.** A fund cannot become a child of itself or of one of its descendants (Koha: `CheckBudgetParent`), nor of a fund of another budget.
12. **Who may use a fund.** Each fund says who may order from it, Koha's `budget_permission`:
    - anyone with the acquisitions permissions (0);
    - only its owner (1), or anyone when it has none;
    - its owner, its users, and staff whose desk is the fund's branch (2);
    - its owner and its users (3).
    The permission `all_funds` (Koha: `budget_manage_all`) uses and edits every fund. One pure function decides it (Koha: `CanUserUseBudget`, `CanUserModifyBudget`); it filters the funds offered on order lines (11.4) and the funds a staff member may edit.
13. **Delete.** A budget with funds cannot be deleted (Koha: `aqbudgetperiods.pl`, `failed_delete_funds_exist`). A fund with children cannot be deleted (Koha: `aqbudgets.pl`). A fund with order lines, invoice shipping or adjustments cannot be deleted either: Koha's foreign key deletes its order lines with it, which the Elzevir refuses.
14. **The pages.** `/equipe/aquisicao/orcamentos` lists budgets (description, days, total, active, locked, funds count), active ones first and then the latest, with add, edit, lock and delete; a budget with funds shows no delete button, and the edit form shows the total with every decimal place it holds, so saving it unchanged keeps it; `/equipe/aquisicao/orcamentos/{id}` shows the fund tree with, for each fund and subtree, allocated, ordered, spent and available, the warning when a threshold is passed, and the lines behind each total once task 11.4 exists. Funds are added (also under a chosen fund), edited, moved and deleted there; the parent select never offers the fund itself or its own funds, and a fund with funds under it shows no delete button. Both pages open to anyone with `budgets`, `funds` or `all_funds`: the list's forms and buttons only to `budgets`, the tree's only to `funds` or `all_funds`, and to no one while the budget is locked. The fund form names the owner, the rule and the users (active staff accounts), and each fund's row says who may use it. Staff accounts have no branch of their own, so a staff member who changes funds without `all_funds` says on the page which branch they work at (`?unidade=`); each change sends it as the desk, and without it a fund open to its branch is changed only by its owner, its users or `all_funds`.
15. **Permissions.** `budgets` adds, edits, locks and deletes budgets and closes the year (Koha: `period_manage`); `funds` adds, edits and deletes the funds a staff member may edit (Koha: `budget_add_del`, `budget_manage` and `budget_modify`); `all_funds` as item 12, and it is enough on its own, as Koha's `budget_manage_all` passes without `budget_modify`. Editing, moving or deleting a fund needs the right to edit it; adding or moving a fund under a parent needs the right to edit the parent too. The writer checks it with the staff member's permissions at the time and the desk they work at, which a rule 2 fund may name. Koha's `planning_manage` has no counterpart (section 5).
16. **Warnings.** A fund warns when its own ordered plus spent, with the line being ordered, pass the percentage of the allocated amount or the amount, whichever is set, and when the line costs more than is available (Koha: `budget_encumb`, `budget_expend`, `acqui/addorder.pl`); a limit warns only when strictly passed, and the fund list shows the same warnings with nothing being ordered.
17. **Ordered.** A fund's ordered amount is the sum, over its order lines not cancelled and with nothing received, of the estimated cost times the quantity, plus the adjustments of open invoices marked "encumber while open" (Koha: `GetBudgetOrdered`); an adjustment of an open invoice without that mark counts nowhere until the invoice closes. A partial receipt splits a line (task 11.5), so the received part counts as spent and the rest as ordered.
18. **Spent.** A fund's spent amount is the sum, over its order lines not cancelled and with something received, of the unit price (or the estimated cost when it has none) times the quantity, plus the shipping costs of invoices charged to it, open or closed, plus the adjustments of closed invoices charged to it (Koha: `GetBudgetSpent`). A line whose price is unknown adds nothing, as SQL's `SUM` skips it, and shipping costs and adjustments are never rounded.
19. **Tax and rounding.** The prices summed include tax when the library says so (`[acquisitions] fund_values_include_tax`, default true as Koha's `CalculateFundValuesIncludingTax`) and exclude it otherwise (Koha: `FieldsForCalculatingFundValues`). With `[acquisitions] price_rounding = "nearest_cent"` each unit price is rounded to the nearest cent before multiplying, as Koha's `CAST(x*100 AS SIGNED)/100` does (MySQL's cast of a decimal rounds halves away from zero rather than cutting; 11.3b2 records it on the oracle); by default nothing is cut and sums keep their millionths (Koha: `OrderPriceRounding`, empty on the copy), shown to the cent.
20. **Subtree and available.** A subtree's ordered and spent are its fund's plus every descendant's (Koha: `GetBudgetHierarchyOrdered`, `GetBudgetHierarchySpent`); available is allocated minus ordered minus spent, for the fund and for the subtree. One pure function in `elzevir_domain` computes every total from the funds and the lines, with the lines behind each total.
21. **The suggestion's fund and price.** A suggestion may name a fund, a price, a currency and a quantity (Koha: `budgetid`, `price`, `currency`, `total`); the worklist filters by fund, and the reminder of unprocessed suggestions to a fund's owner stays out (section 5).
22. **The switch.** `migrate-koha` brings `aqbudgetperiods`, `aqbudgets` and `aqbudgetborrowers`:
    - budgets with their days, total, active and locked flags; a budget whose last day is before its first is listed and left out with its funds;
    - funds with code, name, parent, branch (through the switched branches), amounts, thresholds, notes, owner and users (through the switched staff accounts; a borrower without a staff account is left out of the users and counted), and who may use the fund;
    - a fund whose parent is in another budget, or whose code repeats one of its budget, is listed and left out with its children;
    - amounts with fractions of a cent are kept in millionths (Koha's `decimal(28,6)`);
    - `sort1_authcat` and `sort2_authcat` of budgets and funds, and `aqbudgets_planning`, are counted in the report, not brought (section 5);
    - Koha's ids stay in `koha_keys` so tasks 11.4 to 11.6 map lines, invoices and suggestions to funds; `verify-koha` compares budgets and funds by Koha number.
    The switch re-reads `suggestions.budgetid`, `price`, `currency` and `total` for the suggestions it brought (item 21).
23. **Search.** Budgets and funds are few and listed in full; they are not in the search index. A line's fund is searched with the lines (task 11.4).

### Closing the year (11.3c)

24. **Copy a budget.** A budget is copied with new days and description, with all its funds in the same tree, their owners and users (Koha: `CloneBudgetPeriod`, `CloneBudgetHierarchy`). The copy is active. Options: mark the original inactive; set every fund's amount to zero; or change every amount and the total by a percentage, cut down to a multiple of a step (Koha: `amount_change_percentage`, `amount_change_round_increment`, `_round`).
25. **Move unreceived lines.** The order lines of a budget that are not cancelled and not fully received move to the fund with the same code in another active budget (Koha: `MoveOrders`). A fund with no match is listed and its lines stay. On request, each fund's unspent amount (allocated minus ordered minus spent, when positive) is added to its match (Koha: `move_remaining_unspent`).
26. **One write.** A copy or a move is one command in one transaction, refused on a locked target budget, and its report names the funds and counts the lines moved.
27. **Prices and the cent.** An ADR records why order-line amounts are integer millionths and totals are shown in cents (doc 03, Phase 11).

## 2. Edge cases

1. A budget total of 1,000.00 with two top funds of 300.00: a third of 500.00 is refused with 400.00 free, one of 400.00 accepted; editing one of the 300.00 funds to 800.00 is refused with 700.00 free, to 700.00 accepted.
2. A child given more than its parent has free: refused with the amount free.
3. Moving "Books" under "Books > Children": refused.
4. Making EUR active while BRL is active: BRL loses the flag, EUR's rate becomes 1.
5. Deleting the active currency, or archiving it: refused.
6. A Koha currency `REAL` with empty `isocode` and no `--currency`: listed; with `--currency REAL=BRL`: brought as BRL.
7. A fund with permission "owner only" and no owner: anyone with the permissions uses it, as Koha.
8. A line of 3 copies at 33.33 with 10% discount: ordered 89.991 without rounding, 90.00 with `nearest_cent` (29.997 rounded to 30.00, times 3).
9. Copying a budget of 1,000.00 with +10% and a step of 50: 1,100.00; a fund of 333.33 becomes 366.66, cut to 350.00.
10. Moving lines to a budget that lacks one of the codes: the other funds' lines move; that fund is listed and its lines stay.
11. Deleting a fund that has a child: refused; a fund with an order line: refused.

## 3. Origin in Koha

- `Koha::Acquisition::Currency::store`, `admin/currency.pl` and its template (active rate 1.0, the delete counts).
- `C4::Budgets`: `AddBudgetPeriod`, `ModBudgetPeriod`, `DelBudgetPeriod`, `AddBudget`, `ModBudget`, `DelBudget`, `CheckBudgetParent`, `BudgetHasChildren`, `GetBudgetHierarchy`, `GetBudgetOrdered`, `GetBudgetSpent`, `GetBudgetHierarchyOrdered`, `GetBudgetHierarchySpent`, `CanUserUseBudget`, `CanUserModifyBudget`, `CloneBudgetPeriod`, `CloneBudgetHierarchy`, `MoveOrders`, `_round`, `FieldsForCalculatingFundValues`; `C4::Acquisition::get_rounding_sql`.
- `admin/aqbudgetperiods.pl`, `admin/aqbudgets.pl`, `admin/check_parent_total.pl`, `acqui/ordered.pl`, `acqui/spent.pl`.
- Tests: `t/db_dependent/Budgets.t`, `t/db_dependent/Koha/Acquisition/Budgets.t`, `Funds.t`, `Currencies.t`.

## 4. Parity

Budgets are not one of CLAUDE.md's parity areas, but doc 03 asks that each fund's and subtree's ordered and spent amounts equal Koha's cent for cent for the same lines, with tax included and excluded and with rounding off and to the cent, so a library sees the same figures after the switch. The intentional differences are refusals where Koha only warns or deletes too much (items 5, 10 and 13), the ISO 4217 code in place of a free name (item 1), and the rate of the active currency set to 1 on activation (item 3).

## 5. Out of this version

- Budget planning by statistical category (`aqbudgets_planning`, `planning_manage`) and the statistical fields `sort1` and `sort2` (doc 03, Phase 11).
- Fetching exchange rates from a service: rates are typed by staff, as in Koha.
- The reminder of unprocessed suggestions to a fund's owner (`TO_PROCESS`).
- Amounts in a library currency whose minor unit is not the cent (ISO 4217 minor units other than 2): amounts are kept and shown in hundredths.
