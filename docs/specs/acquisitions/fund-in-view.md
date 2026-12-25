# The fund in view and what waits in purchasing

Evolution item `W4-14`, part 5 (doc 03, "Evolution wave 4"; Pass 3, S-AQU-05). Whoever buys sees the money while choosing the fund, and the hub of Acquisitions says what waits. The sums, the limits and the confirmation are those of [budgets](budgets.md), items 16 to 20, and [orders](orders.md), item 17; nothing here computes them another way.

## 1. What Koha does

The line form of Koha (`acqui/neworderempty.pl`) offers the funds by name and shows no amount; the warning comes after saving (`addorder.pl`, `confirm_budget_exceeding`), and the figures are on the page of budgets. Koha has a page of uncertain prices of one vendor (`acqui/uncertainprice.pl`) and a list of late orders; it has no list of the funds near their limit, nor of the baskets left open. The Elzevir keeps the warning and shows the figures before it.

## 2. Rules

### The fund on the line form

1. **What it shows.** With a fund chosen, the form of a line, new or stored, shows what the fund was given, what it has ordered, what it has spent, what is available, what this line costs, and **what is left after this line**. The figures are the fund's own, as in the warning, and not those of the funds below it.
2. **The line's cost.** It is the cost that saving would charge: the same pricing (list price, currency, discount, tax, rounding, copies) and the library's choice to sum with tax or without. A stored line being changed counts its old cost as free. While a field cannot be read, the page shows the fund's figures and says that the line's cost waits for it.
3. **The warnings.** The warnings of [orders](orders.md), item 17, show with the figures, before saving. Saving still asks for the confirmation: the figures inform, and the writer decides.
4. **When it changes.** The figures follow the form as it is filled, and nothing is written. They are read from the server with the person's session: a fund that the person may not order from, a basket they may not manage and a line changed by someone else are refused with the reason, as saving would. Without scripts, the page shows them for the fund that the form opened with or came back with.

### The pending lists

5. **Funds near the limit.** The funds of active budgets that passed a limit: the warning percentage or amount set on the fund, or, when the fund has neither, **90%** of what it was given; and those that use more than they were given. Each says why it is there.
6. **Baskets left open.** The baskets still open more than **30 days** after they were created, oldest first; the page takes another number of days, from 0 to 3,650. Standing baskets are never closed, so they are left out.
7. **Uncertain prices.** The lines whose price is marked uncertain and that are neither cancelled nor complete, oldest first. A basket with one cannot be closed ([orders](orders.md), item 5).
8. **The page.** `/equipe/aquisicao/pendencias` shows one list at a time (`?lista=verbas`, `cestas` or `precos`), and each entry opens the fund's budget, the basket or the line. The funds ask for the permission to see budgets and the other two for the permission to work with baskets; a list that the person may not read is not offered. The page needs one of them.
9. **Nothing cut in silence.** Each list says how many entries it has and shows 50 a page.
10. **The hub.** The "Pending" section of Acquisitions has a line for each list with entries, with its count, which opens that list, and one for the open invoices, which opens the [invoice list](receiving.md) with only them. The suggestions to evaluate and the late order lines were there already.

## 3. Edge cases

- A fund that was given nothing and uses nothing is not near its limit; one that was given nothing and uses something is past it.
- A line of no price costs zero: what is left is what is available. The mark of an uncertain price does not change the sum.
- A line that costs more than is available shows an amount below zero as what is left.
- A budget that is not active has no fund on the list, since nothing is ordered from it.
- Two people order from the same fund at once: each sees the figures of the moment, and the writer compares again when saving.

## 4. Out of this version

The number of days and the 90% are not choices of the library: the days are typed on the page, and a fund with a limit of its own uses it. The funds below the chosen one are summed on the budget's page only. No message is sent about a pending list.
