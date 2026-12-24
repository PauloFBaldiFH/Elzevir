# The enrolment fee (v0)

> Status: v0, item `W2-24` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), asked by Paulo on 2026-12-22 ("Sim, igual ao Koha e desligada"). Based on: [ADR 0023](../../adr/0023-fees-as-circulation-policy.md), [circulation rules](rules.md), [account](account.md) and [patrons](patrons.md). Based on Koha 26.05.06.

A library may charge for the enrolment: an amount for each patron category, posted on the account of who enrols and of who renews. A new library charges nothing, because no category has an amount.

## 1. Behavior

### The amount

1. **A circulation rule.** The amount is the rule `enrolment_fee`, of Elzevir's own, in the group "Fees" of the [rules screen](rules.md). Koha keeps it in the category (`categories.enrolmentfee`), so the rule goes by patron category and not by branch or circulation policy. A rule for any category holds for the categories without their own.
2. **No rule, or zero, is no fee.** Nothing is posted and no screen speaks of it.
3. **Who sets it** is the account that changes the rules that charge or suspend ([rules](rules.md), item 5). The change shows in the History of the rules, as any other rule's.

### When it is posted

4. **At the enrolment**, a debit `ACCOUNT` of the amount of the category: a patron registered at the desk, a dependent, a person who registers on the portal, and a new patron of a [spreadsheet](patron-sheet.md).
5. **At the renewal**, a debit `ACCOUNT_RENEW`: at the desk, from the list of the enrolments about to end, and by the patron on the portal ([self-renewal](self-renewal.md)). A new last day typed on the patron form or given by a [change of many patrons](patron-batches.md) is not a renewal and posts nothing, as in Koha.
6. **At a change of category**, a debit `ACCOUNT_RENEW` of the amount of the **new** category, while the choice `circulation.enrolment.fee_on_category_change` ([policy choices](../operations/policy-choices.md)) is on. It holds for every way a patron changes category: the form, the acceptance of a registration, a spreadsheet, a change of many patrons, and the [change by age](category-ages.md). Off, only an enrolment and a renewal charge.
7. **The debit** belongs to the branch of the patron, has the moment of the operation, and is written in the same transaction: refused operations charge nothing. It is paid, reduced, cancelled and refunded as any other debit, and it counts for the debt limits.
8. **What charges nothing:** saving the record with the same category, replacing the card, merging records, the switch from Koha, and an import from another system, which brings patrons already enrolled.

### Undoing

9. **Undoing a change of many patrons** ([patron batches](patron-batches.md), items 18 to 20) also cancels the fee the batch posted, with a credit `CANCELLATION`. A patron who has already paid any part of it, or had it reduced, stays as they are and counts as changed since: giving money back is a decision of the desk. The undoing itself posts no fee.

### Said before it is charged

10. **On the registration form**, each category that has a fee shows its amount beside the name, where the [ages](category-ages.md) are. The form of a patron on file, the acceptance of a registration and the change of many patrons are changes of category: their lists show the amounts while item 6 is on.
11. **On the record**, beside "Renew enrolment", the amount the renewal adds to the account; after the renewal the message says what was added.
12. **On the portal**, the page of the renewal and the form of the registration say the amount before the person confirms.
13. **On the preview of a change of many patrons** to a category with a fee, while item 6 is on, how much each patron is charged.
14. **On the list of categories**, the amount of each one, with the way to the rules of that category for who may change them.

### From Koha

15. **The switch** writes `categories.enrolmentfee`, when above zero, as the rule `enrolment_fee` of that category, in the same write as the other rules ([Koha cutover](../migration/koha-cutover.md), item 7f), and brings `FeeOnChangePatronCategory` as the choice of item 6. It posts no fee.

## 2. Edge cases

1. An amount of 0.01: a debit of 0.01.
2. A category with no rule, and a rule for any category: the amount of the rule for any category.
3. A category with a rule of zero, and a rule for any category: no fee.
4. The patron changes from a category with a fee to one without: nothing is posted, whatever item 6 says.
5. The button of the renewal pressed twice at the desk: two renewals and two fees, as two renewals of the enrolment are. On the portal the second is refused ([self-renewal](self-renewal.md), edge case 8).
6. A fee that takes a debt over the limit of a checkout: the enrolment goes through, and the next checkout is refused with the reason.
7. A registration on the portal kept until its e-mail is confirmed: the fee is posted at the confirmation, when the patron begins to exist.
8. A spreadsheet that is only previewed: nothing is posted.

## 3. Origin in Koha

- `Koha::Patron::add_enrolment_fee_if_needed`, called by `Koha::Patron::store` for a new patron and, with `FeeOnChangePatronCategory`, for a changed category, and by `Koha::Patron::renew_account`; `Koha::Patrons::update_category_to`; `t/db_dependent/Koha/Patron.t` and `Patrons.t` (subtests `add_enrolment_fee_if_needed`).

## 4. Parity

N3. `tools/koha-parity/enrolment_fees.pl` recorded 120 cases on the oracle (Koha 26.05.06): an enrolment, a renewal, a save and a change of category, with the preference absent, off and on, and the fee empty, 0.00, 0.01, 5.00 and 12.34 on each side. `crates/elzevir-store/tests/enrolment_fees.rs` replays them (`crates/elzevir-store/tests/data/koha-enrolment-fees-oracle.tsv`).

## 5. Deviations and choices

- **The branch of the debit** is the patron's. Koha takes the branch of the desk's session, and none on the portal. Here the commands of patrons carry no desk, and the enrolment belongs to the library of the patron.
- **The choice of item 6 starts on**, as Koha installs it. With no amount it charges nothing, so a new library is off until it writes an amount.
- **Said before it is charged** (items 10 to 13). Koha posts the fee without a word on the form.
- **Undoing** (item 9) has no equal in Koha, which cannot undo a change of many patrons.
- **Koha rounds nothing**: its column keeps six decimals. The switch rounds to the cent, as for every amount.
- **The card replacement fee** (`NEW_CARD`) stays out: Koha only posts it by hand.
