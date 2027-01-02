# Fees of loans

> Status: evolution item `W2-33`, PR 2 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit): the fee of a loan, by the loan, by the day or by the hour, and its discount. The fees of holds are [PR 1](hold-fees.md), and what a self-check terminal says of a fee is PR 3 ([SIP2](sip2.md), items 26a and 28b). Follows [ADR 0023](../../adr/0023-fees-as-circulation-policy.md). Based on Koha 26.05.06.

A library may charge for lending an Item, such as a film or a bestseller of the rental shelf. A library with no such rule charges nothing and sees nothing of this page.

## 1. How much

1. **Three rules** ([rules](rules.md)) of the group "Fees", each an amount by branch, patron category and circulation policy: `rental_fee` for each loan, `rental_fee_daily` for each day and `rental_fee_hourly` for each hour. Koha keeps them on the item type (`itemtypes.rentalcharge`, `rentalcharge_daily`, `rentalcharge_hourly`), so here they can also differ by branch and category. No rule, or zero, is no fee. An amount has whole cents.
2. **The rules are those of the loan**: the branch that supplies them, the patron's category and the Item's policy ([checkout](checkout.md), item 13).
3. **The discount** `rentaldiscount` is a percentage taken off `rental_fee` alone, never off the fees by day or hour (Koha: `C4::Circulation::GetIssuingCharges`). Koha reads it at the branch of the desk, not at the one whose rules lend the Item, and so does Elzevir. Where there is no desk, a renewal in the portal uses the patron's branch, and the automatic renewal only a discount of any branch. Half a cent is rounded as Koha rounds it, up or down by its binary fractions: 2.25 less 50% is 1.12, and 0.05 less 50% is 0.03. A discount of 100% or more leaves no fee.
4. **By the day or by the hour**, as the unit of the loan period (`lengthunit`) says: a loan by the day has the daily fee only, and one by the hour the hourly fee only (Koha: `Koha::Charges::Fees::accumulate_rentalcharge`). A missing or deliberately blank effective unit means days, as for the due date. An inherited `hours` still means hours. Apply this to future checkouts and renewals, including rules already saved or imported. Leave earlier debits untouched.
   1. The days are the ones between the date of the checkout and the due date, so a loan due the same day costs nothing.
   2. The hours are the whole hours between the two moments, each read to the minute, as in Koha. A due date is kept without seconds ([due date](due-date.md), item 3), so a loan of one hour made at 10:00:59 is due at 11:00:00 and costs its hour, though 59 minutes and one second went by.
   3. A renewal may bring the due date forward. Both count the time between the two dates all the same, as in Koha, but then no closed day is taken off the hours.
5. **Closed days cost nothing** by default: each closed day from the first to the last, both included, takes one day, or 24 hours, off the count. The choice `circulation.closed_days.rental_skips_closed_days` turns that off. Koha asks it of each item type (`rentalcharge_daily_calendar`, `rentalcharge_hourly_calendar`), both on at first; ADR 0023 makes it one choice of the library. A count that ends at or below zero is no fee.

## 2. When

6. **At the checkout** the fixed fee becomes a debit `RENT` and the one by time a debit `RENT_DAILY`, also when it is by the hour, as in Koha. The time runs to the due date the loan gets, so a date the desk chose, or a loan shortened for the queue, changes the fee. A checkout that charged a fee is not undone ([checkout](checkout.md), item 41): the way back is a check-in, and the debit is discounted, or refunded once paid ([account](account.md), items 45 and 46).
7. **At each renewal**, by hand, in the portal, at a terminal or automatic, the fees are charged again as `RENT_RENEW` and `RENT_DAILY_RENEW`. The time runs from the due date the loan had to the new one, whatever the new period is counted from (Koha: `C4::Circulation::AddRenewal`).
8. **The debits** name the Item and belong to the branch of the desk, or of the patron in the portal; an automatic renewal has no branch, as in Koha. They are debits like any other in the [account](account.md). An early return gives nothing back, as in Koha.

## 3. Said before it is charged

9. **The due date shown before the checkout** ([checkout](checkout.md), item 30) says the fee beside it: for the policy most lent, and for the Item that waits for confirmation. The checkout that charges it says the amount and where it comes from.
10. **A loan that costs something to renew says so** beside the renewals left, on the patron record and in the portal. At the desk the renewal says what it charged; in the portal the charge is a line of the account. The API gives `renewal_fee` for each loan and `fee` in the answer to a renewal ([api.md](../opac/api.md)).
11. **Asking before lending** (Koha: `RentalFeesCheckoutConfirmation`, off), choice `circulation.debt.confirm_rental_fee`: a loan with a fee asks the desk to confirm it, with the amount. A renewal does not ask, as in Koha.

## 4. A list of Items lent at once

12. **The fees of a list may take the patron over the debt limit** between one code and the next (Koha: `IssuingInProcess`, off), choice `circulation.debt.list_asks_debt_once`. Off, each code is checked against what the patron owes by then, so the fee of the first can refuse the second. On, once one code of the list was lent, the patron's debt is not asked again for the rest of that list. What the patron's family owes is asked until the first code is lent, whatever the choice, as in Koha. One code read alone is always checked: Koha's preference says it lets the fee of any loan pass, but it only acts on a list.

## 5. The switch from Koha

13. An item type with a charge gives its amounts to the circulation policy that stands for it, as rules of any branch and category ([Koha cutover](../migration/koha-cutover.md), item 7e). An amount at zero writes no rule. An amount with fractions of a cent is rounded.
14. When every item type that charges by the day or the hour ignores the calendar, the switch turns `rental_skips_closed_days` off. When some do and some do not, it stays on, and the report says which item types ignored it.

## 6. Proof

- 226 cases recorded on the oracle with `tools/koha-parity/rental_fees.pl` in `crates/elzevir-store/tests/data/koha-rental-fees-oracle.tsv`: 72 of the fixed fee and its discount, 130 of the fee by time on open and closed days, 8 loans and renewals from end to end, 8 of the debt of a list and 8 of the confirmation. All are replayed by `checkout_policy_choices::rental_fees` with the same answers.
- What the desk, the portal and the API say of a fee: `rental_fees` in `crates/elzevir/tests/patrons.rs`. What the switch brings: `koha_migration::rental_fees` and `crates/elzevir/tests/koha_switch_page.rs`.
- What never happens (a discount above the fee, closed days that add): property tests in `elzevir-domain`, `rental_fee`.
- What a terminal says and asks: 73 cases recorded on the oracle with `tools/koha-parity/sip_fees.pl` in `crates/elzevir/tests/data/koha-sip2-fees-oracle.tsv`, 51 checkouts and 22 renewals, replayed over the network by `crates/elzevir/tests/sip2_server.rs`.

## 7. Outside this part

- The fee in the notice of an automatic renewal: Koha's text does not have it either.
