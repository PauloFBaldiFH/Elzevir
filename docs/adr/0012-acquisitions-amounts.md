# ADR 0012: Acquisitions amounts in integer millionths, shown in cents

- **Status:** accepted by Paulo on 2026-12-06 with the Phase 11 plan (PR #537),
  recorded here as task 11.3c asks. The types exist since tasks 11.3a and 11.3b.
- **Specification:** [budgets, funds and currencies](../specs/acquisitions/budgets.md),
  items 2, 8, 17 to 19, 24 and 27; [doc 03](../architecture/03-reconstruction-strategy.md),
  Phase 11, "Prices and the cent".

## Context

Elzevir keeps money as `Money(i64)` in cents (CLAUDE.md, "Money is an integer").
Circulation needs no more: fines and fees are typed and stored to the cent, in Koha
too.

Koha's acquisitions columns keep six decimals (`decimal(28,6)`): order prices, budget
totals and fund amounts. With `OrderPriceRounding` empty, as on the copy, Koha sums
unrounded values. A list price of 33.33 with a 10% discount gives an estimated cost
of 29.997, so three copies commit 89.991, shown as 89.99; rounding each copy to cents
first gives 90.00. A fund's ordered and spent amounts are such sums (`GetBudgetOrdered`,
`GetBudgetSpent`). Doc 03 asks that they equal Koha's cent for cent after the switch,
so cents alone cannot hold them.

Koha computes in Perl floating point and lets MariaDB round to six decimals on
storage: the year close changes amounts by a percentage (`CloneBudgetPeriod`) and
cuts them down to a step (`_round`); the receipt multiplies prices by rates and
quantities. A float in Elzevir would carry those errors into stored money.

Three ways were weighed:

1. **Cents everywhere** (`Money`). Simple and already in use, but a fund's totals
   differ from Koha's whenever lines carry fractions of a cent.
2. **A decimal crate** (arbitrary precision). Exact, but a new dependency for what a
   fixed scale already covers, and a second way of writing money in the code.
3. **Integer millionths** in acquisitions, as Koha's columns, with cents for display
   and for anything that leaves acquisitions.

## Decision

1. Acquisitions amounts are `Amount(i64)` in millionths of the currency unit
   (`elzevir_domain::acquisitions::amount`): zero or more, at most twelve whole digits
   (999,999,999,999.999999), so that sums of a few thousand amounts stay inside `i64`.
   Budget totals, fund amounts and thresholds, suggestion prices and totals, and
   order-line prices (task 11.4) use it. SQLite stores the integer.
2. Sums and differences that may pass the largest amount or go below zero (a fund's
   ordered, spent and available amounts) are `Balance(i128)` in millionths
   (`acquisitions::totals`).
3. Other scales are fixed integers too: an exchange rate in hundred-thousandths, as
   Koha's `float(15,5)` (`ExchangeRate`); a warning percentage and the year close's
   percentage in hundredths; discount and tax rates in ten-thousandths (task 11.4).
4. Every product is computed exactly in `i128` and rounded once, to the millionth,
   half away from zero, which is how MariaDB stores Koha's float in `decimal(28,6)`.
   A step cut (`_round`) is a floor of the exact value. No acquisitions code uses
   `f64`.
5. Rounding each line's price to the cent before summing (Koha's `OrderPriceRounding`
   set to `nearest_cent`) is `PriceRounding::NearestCent`, a library setting in
   `elzevir.toml` from task 11.4; the default keeps the millionths, as the copy does.
   The cent cast rounds halves away from zero, as MariaDB's `CAST(x*100 AS SIGNED)`
   does.
6. An amount is shown to the cent, halves away from zero (`Amount::cents`), in the
   reader's language. An amount becomes `Money` in cents only when it leaves
   acquisitions, such as an Item's price on receipt (task 11.5).
7. Forms take amounts with up to six decimal places and either decimal mark
   (`Amount::parse`); a refusal names the field.

## Consequences

- Fund totals equal Koha's to the millionth: the recorded proof of task 11.3b2 matched
  96 sums and 13 casts, and the year close of task 11.3c1 matched 67 copied amounts,
  where Koha's floating point gave the same figures as the exact computation.
- Two money types exist: `Money` in cents for circulation and `Amount` in millionths
  for acquisitions. The conversion is explicit and happens at one place per flow.
- A library sees cents everywhere, while the stored millionths keep the next sum
  right.
- Should Koha's floating point and the exact computation ever disagree in a recorded
  scenario, the difference is a documented deviation, not a float in Elzevir.
