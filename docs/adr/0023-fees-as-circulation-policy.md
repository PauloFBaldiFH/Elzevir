# ADR 0023: Fees as circulation policy

- **Status:** accepted, alternative B (Paulo, 2026-12-20, roadmap card
  `T-ADR-03`). Card `W2-33` follows this ADR.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", evolution wave 2, group 2.4 (`W2-33`).
- **Basis:** decision D10 of the v7.5 audit (approved by Paulo on
  2026-12-19): a fee is a generic rule tied to the circulation policy, which
  the library creates freely, and no Koha item type enters the core. The
  architectural boundary of `CLAUDE.md` (no local codes in the core) and
  [ADR 0021](0021-single-policy-resolution.md) (one policy resolution, the
  choice registry).
- **Specifications it governs:** [rules](../specs/circulation/rules.md)
  (the three kinds stored without effect), [account](../specs/circulation/account.md)
  (the debit types `RESERVE`, `RESERVE_EXPIRED`, `RENT`, `RENT_DAILY`,
  `RENT_RENEW`, `RENT_DAILY_RENEW`), [holds](../specs/circulation/holds.md),
  [checkout](../specs/circulation/checkout.md), [renewal](../specs/circulation/renewal.md)
  and [SIP2](../specs/circulation/sip2.md) (deviation `DEV-0005`), each
  updated by the `W2-33` slice that touches it.

## Context

Koha charges four fees that the Elzevir keeps today without applying:

1. **Hold fee.** The circulation rule `hold_fee` (scope branch, category and
   item type), charged according to the `HoldFeeMode` preference: when the
   hold is placed, when it is collected, or, by default (`not_always`),
   only when it is placed and no Item of the record is available
   (`Koha::Hold::charge_hold_fee`).
2. **Expired hold fee.** The rule `expire_reserves_charge`, with the
   `ExpireReservesMaxPickUpDelayCharge` preference as its fallback, charged
   when a waiting hold expires unpicked (`Koha::Hold::cancel` with
   `charge_cancel_fee`).
3. **Rental fee.** Koha keeps it on the **item type**
   (`itemtypes.rentalcharge`, `rentalcharge_daily`, `rentalcharge_hourly`,
   and two calendar flags), charged at checkout and, when chosen, at each
   renewal (`C4::Circulation::GetIssuingCharges`, `AddIssuingCharge`).
4. **Rental discount.** The rule `rentaldiscount`, a percentage by
   branch, category and item type, applied to the rental fee.

What exists on `main` (`51eb0f4`):

- The three rule kinds `hold_fee`, `expire_reserves_charge` and
  `rentaldiscount` are among the 57 kinds of `$RULE_KINDS`. The switch keeps
  their values (decision D3), and `W1-4` declares them "stored, no effect
  yet" on the rules screen ([rules](../specs/circulation/rules.md), item 16
  and its table). The Pass 2 probe `p2_rule_kinds_without_effect` proves
  that they decide nothing.
- The scope of a rule has three dimensions: branch, patron category and
  **circulation policy**, which takes the place of Koha's item type
  ([rules](../specs/circulation/rules.md), item 1). A circulation policy
  is a record the library creates; it is not a Koha code.
- The account already knows the debit types `RESERVE`,
  `RESERVE_EXPIRED`, `RENT`, `RENT_DAILY`, `RENT_RENEW` and
  `RENT_DAILY_RENEW`, but only the Koha migration writes them
  ([account](../specs/circulation/account.md), item 27).
- The SIP2 server omits `BV` (fee amount) in the checkout and renewal
  responses, because there is no fee (`DEV-0005`).
- The amount of a rental fee has no place at all: the item type that held
  it in Koha does not exist in the core.

## Decision

1. **A fee is a circulation rule.** Each fee is a rule kind of the same
   matrix as every other circulation rule, resolved by the one rule
   resolution (`effective_rule`) and explained by the same "Why this rule?"
   ([rules](../specs/circulation/rules.md), items 3, 4 and 14). Nothing
   about fees lives in a Koha item type, a code list or a separate table.
2. **The four fees and their kinds.**

   | Fee | Kind | Scope | Charged as |
   |---|---|---|---|
   | Hold | `hold_fee` (exists) | branch, category, policy | `RESERVE`, when the hold fee choice says (item 3) |
   | Expired hold | `expire_reserves_charge` (exists) | branch, category, policy | `RESERVE_EXPIRED`, when a waiting hold expires unpicked |
   | Rental | `rental_fee`, `rental_fee_daily`, `rental_fee_hourly` (new) | branch, category, policy | `RENT` and `RENT_DAILY` at checkout; `RENT_RENEW` and `RENT_DAILY_RENEW` at renewal |
   | Rental discount | `rentaldiscount` (exists) | branch, category, policy | A percentage taken off the rental fee before it is charged |

   The three new kinds take the place of Koha's `itemtypes.rentalcharge`,
   `rentalcharge_daily` and `rentalcharge_hourly`: an amount per
   circulation policy is a rule with branch and category "any". Whether
   the daily and hourly fees count closed days is the calendar question of
   `W1-8d`, not a flag of each fee.
3. **When the hold fee is charged is a library choice.** `HoldFeeMode`
   becomes a choice of the holds group in the choice registry
   ([ADR 0021](0021-single-policy-resolution.md)), with Koha's three values
   and Koha's default. `ExpireReservesMaxPickUpDelayCharge` becomes the
   fallback value of `expire_reserves_charge`, read through the same
   resolution.
4. **The desk says the fee before it is charged.** The checkout preview
   of the due date (`W2-16`) and the hold form state the fee and its
   source ("This loan has a fee of R$ 2.00: rule of policy X"). A fee that
   resolves to zero, or to no rule, does not appear anywhere, so a library
   that charges nothing sees nothing.
5. **SIP2 reports the fee.** The checkout and renewal responses carry `BV`
   and the fee type, and a checkout with a fee asks for the fee
   acknowledgement (`BO`) as Koha does (`C4::SIP::ILS::Transaction::Checkout`).
   `DEV-0005` is closed.
6. **The Koha switch maps item types to policies, as it already does.**
   The switch already brings each Koha item type as a circulation policy and
   resolves a rule's item type to that policy
   ([Koha cutover](../specs/migration/koha-cutover.md), item 7a). An item
   type that carries a rental charge gives its amounts to that policy, as
   `rental_fee` rules with branch and category "any". No item type code enters the core:
   the mapping lives in the Koha adapter, at the boundary.
7. **Glossary.** The term is "fee" (`tarifa`), apart from "fine"
   (`multa`), as the glossary fixes it with `W1-5c` (P2-GLO-04).

## Alternatives compared

| | **A. Fee on the circulation policy record** | **B. Fee as rule kinds of the matrix** (chosen) | **C. A fee table of its own** |
|---|---|---|---|
| Where the amount lives | A column of the policy record | A rule, scope branch × category × policy | A table "fees" with its own scope |
| Rental by category or branch | Not possible without a second place | Yes, as every rule | Yes, with a second resolution |
| Discount | A second place (the rule `rentaldiscount`) | The same matrix | Its own column |
| Resolution and "Why?" | Two readers | One, the existing one | Two |
| Koha values kept (D3) | Rental moves; three kinds stay | All four stay in place | All four move |
| Closer to Koha | Rental yes, the rest no | Hold fees yes; rental becomes richer than Koha's (by scope) | No |

A splits one fee across two places. C creates a second resolution, against
ADR 0021. B adds three rule kinds and no table.

## Consequences

- `$RULE_KINDS` grows from 57 to 60 kinds; `rule_effect` declares the
  four fee kinds and the three new ones as "decides" when `W2-33` gives
  them effect, and the probe `p2_rule_kinds_without_effect` is inverted for
  the three kinds that exist.
- The rules screen shows a group "Fees". A library that charges nothing
  leaves it empty.
- Payment, write-off and voiding work on fee debits as on any debit.
- The SIP2 deviation `DEV-0005` is closed in
  `docs/known-deviations.md`; its section stays, because numbers are not
  used again.
- Out of this ADR, because no card places them: the enrolment fee and the
  card replacement fee by patron category (Koha `categories.enrolmentfee`
  and the `NEW_CARD` debit). The design admits them as two more kinds with
  category scope, if Paulo asks.

## Reversal

Before `W2-33` merges, rejecting this ADR changes nothing: the three kinds
stay "stored, no effect yet". After it merges, the rewind of its migration
removes the three new kinds and their rules; the three Koha kinds go back
to "stored, no effect yet", with their values kept.
