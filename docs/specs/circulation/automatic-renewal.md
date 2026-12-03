# Automatic renewal (v0)

> Status: v0, task 7.5 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Base: [renewal](renewal.md). Part a covers the loan and patron flags, the daily run and the result on the loan. Part b covers the result notice and the screens. Part c covers the migration from Koha and the proof on the oracle. Criterion: **renewed, refused for a hold, refused for debt and refused for the time limit, as Koha decides**. Based on Koha 26.05.05.

A loan the rules mark for automatic renewal is renewed by the library's daily run, without the patron asking, as long as it could be renewed at the desk. The patron learns the result by e-mail.

## 1. Behaviour

### The flags

1. **The loan.** A checkout takes the flag "automatic renewal" from the circulation rule `auto_renew` in effect for the checkout (branch, patron category and Item policy, as the loan period). A value Perl reads as true marks it; empty, absent or `0` does not (Koha: `C4::Circulation::AddIssue`). The loan keeps the flag for its whole life: a later change of the rule does not change loans already made.
2. **The patron.** Each patron has "renew my loans automatically", on by default (Koha: `borrowers.autorenew_checkouts`, default 1). With it off, none of the patron's loans is renewed automatically, and their flags stay as they are.

### The daily run

3. The daily run, `circ.auto_renew`, which the server attempts every hour with the notices, runs once a day like Koha's cron (`automatic_renewals.pl -c` in `koha-common.cron.daily`). The first attempt of the day takes effect.
4. It looks at every loan with the flag whose patron has automatic renewal on, in patron order (Koha: `Koha::Checkouts->search({ auto_renew => 1, 'patron.autorenew_checkouts' => 1 })`).
5. **The decision**, for each loan, in Koha's order (Koha: `C4::Circulation::CanBookBeRenewed` with `$cron`, and `_CanBookBeAutoRenewed`). The rules are those of the desk renewal ([renewal](renewal.md), item 4).
   1. An on-site loan is not renewed (`onsite_checkout`).
   2. **Too late** (`auto_too_late`): with `no_auto_renewal_after`, from the moment the loan was made plus that many days (or hours with `lengthunit` `hours`), when the run is at that moment or after it; with `no_auto_renewal_after_hard_limit`, from the start of that day.
   3. **Too soon** (`auto_too_soon`): the soonest moment is the due date less `noautorenewalbefore` days (or hours), at the start of the day with `NoRenewalBeforePrecision` = `date` and a loan in days, as at the desk. With `noautorenewalbefore` empty, the soonest moment is the due date itself. A run before the soonest moment does not renew.
   4. Then the limits of the desk renewal, in its order: no renewals left (`too_many`), overdue loans (`overdue`, by `OverduesBlockRenewing`), the balance over `FineNoRenewals` (`too_much_owing`), and a hold (`on_reserve`).
   5. Otherwise the loan is renewed. It is the last renewal (`auto_renew_final`) when the renewals the rule allows are exactly one more than those made.

   `FineNoRenewalsBlockAutoRenew` (off), `BlockExpiredPatronOpacActions` (empty), `ItemsDeniedRenewal` (empty), `UnseenRenewals` (off), recalls and bookings stay at Koha's defaults and do not refuse.
6. **The renewal** is that of the desk ([renewal](renewal.md), items 5 and 6): the new due date by `renewalperiod` and the branch calendar, the count plus one and the moment. The period starts from the due date or from the run, by `[circulation] automatic_renewal_base` in `elzevir.toml` (Koha: `AutomaticRenewalPeriodBase`; `due_date` by default, or `now`; the switch from Koha brings the library's value through `import-koha-prefs`).
7. **The result on the loan** (Koha: `issues.auto_renew_error`). A renewal that is not the last leaves no result; the last renewal leaves `auto_renew_final`; a refusal leaves its reason. The run answers how many loans it renewed and how many it refused.
8. **Changed result** (Koha: the `$updated` of `Koha::Checkout::attempt_auto_renew`). A renewal always counts as changed. A refusal counts as changed when its reason differs from the stored one, except `too_many` after `auto_renew_final`. Part b sends the notice of a changed result, never for `auto_too_soon`.

## 2. Edge cases

1. A loan due in 3 days with `noautorenewalbefore` empty: not renewed, `auto_too_soon`. On the run after the due date, it is renewed.
2. The same loan with `noautorenewalbefore` 3: renewed on the run three days before.
3. A loan with a hold for someone else: `on_reserve`, and the next run again refuses without a change.
4. A patron owing more than 100: `too_much_owing`.
5. `no_auto_renewal_after` 30 with a loan made 30 days ago: `auto_too_late`, before any other reason.
6. `renewalsallowed` 2 with one renewal made: renewed with `auto_renew_final`; the next run refuses with `too_many`, which is not a change.
7. A patron with automatic renewal off: the loan is not looked at.
8. The run twice on the same day: the second does nothing.

## 3. Origin in Koha

- `misc/cronjobs/automatic_renewals.pl` (`-c`), `Koha::Checkout::attempt_auto_renew`.
- `C4::Circulation::CanBookBeRenewed`, `_CanBookBeAutoRenewed`, `GetSoonestRenewDate` (`$is_auto`), `AddRenewal` (`automatic`), `AddIssue` (`auto_renew`).
- `installer/data/mysql/kohastructure.sql`: `issues.auto_renew`, `issues.auto_renew_error`, `borrowers.autorenew_checkouts`.

## 4. Parity

`exigida` for the decision and the new due date (items 5 to 8). Evidence in part a: `crates/elzevir-domain/src/auto_renewal.rs` (the decision in Koha's order, the stored and changed results, the flag of the rule) and `crates/elzevir-store/tests/auto_renewal.rs` (the run on the database: edge cases 1 to 8, the base `now`, and a rule changed after the checkout). `crates/elzevir/src/config.rs` tests `automatic_renewal_base`, and `crates/elzevir-app/src/koha_prefs.rs` its import.

## 5. Deviations and choices

- **Once a day.** Koha renews again when its cron runs twice; the Elzevir runs once a day, like the notices.

## 6. Out of this version

- `--digest-per-branch` and the parallel loops of the cron.
- The staff checkbox that marks a loan at checkout regardless of the rule, and the patron's choice on the OPAC (part b decides).
