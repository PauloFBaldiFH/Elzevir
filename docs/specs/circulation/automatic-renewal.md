# Automatic renewal (v0)

> Status: v0, task 7.5 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Base: [renewal](renewal.md). Part a covers the loan and patron flags, the daily run and the result on the loan. Part b covers the result notice (items 9 to 14). Part c covers the screens (items 15 to 17). Part d covers the migration from Koha (items 18 to 20). Part e covers the proof on the oracle (items 21 to 23). Criterion: **renewed, refused for a hold, refused for debt and refused for the time limit, as Koha decides**. Based on Koha 26.05.05.

A loan the rules mark for automatic renewal is renewed by the library's daily run, without the patron asking, as long as it could be renewed at the desk. The patron learns the result by e-mail.

## 1. Behaviour

### The flags

1. **The loan.** A checkout takes the flag "automatic renewal" from the circulation rule `auto_renew` in effect for the checkout (branch, patron category and Item policy, as the loan period). A value Perl reads as true marks it; empty, absent or `0` does not (Koha: `C4::Circulation::AddIssue`). The loan keeps the flag for its whole life: a later change of the rule does not change loans already made. With the choice `circulation.loans.staff_set_automatic_renewal` on (Koha: `AllowSetAutomaticRenewal`, on by default; [policy choices](../operations/policy-choices.md), item 54), the checkout form of the patron record has the box "Renew automatically", which marks that loan whatever the rule says. It cannot take off the mark the rule gives, as in Koha. The box is ticked for one checkout, kept while that checkout waits for a confirmation or an exception, and empty again for the next. For a patron who turned automatic renewal off (item 2) the box is disabled and says so. With the choice off there is no box, and the server ignores a request for the mark.
2. **The patron.** Each patron has "renew my loans automatically", on by default (Koha: `borrowers.autorenew_checkouts`, default 1). With it off, none of the patron's loans is renewed automatically, and their flags stay as they are.

### The daily run

3. The daily run, `circ.auto_renew`, which the server attempts every hour with the notices, runs once a day like Koha's cron (`automatic_renewals.pl -c` in `koha-common.cron.daily`). The first attempt of the day takes effect. It comes before the fines of the day, as in Koha (EMP-9 of the audit of 2026-12: it came after them, and where the library renews nothing for who owes, the fine of the first day stopped the renewal and then grew), and after the holds that end or come back that day.
3a. **The days the server was off (EMP-8 of the audit of 2026-12; DEV-0093).** A small library turns its computer off for the holidays. When it comes back, the run goes first through each day on which this server ran no task at all, in order, as if it ran on that day at the same time, and then through today: a loan that renews itself is renewed on the days it would have been, and the patron is not charged for a computer that was off. At most the latest 60 such days. A day on which any other task ran is not one of them, so turning the automatic renewal off for a while and on again makes up for nothing; neither is any day before the first run the history has. Each renewal is kept with the day it counts for, and the patron's notices are queued with it.
4. It looks at every loan with the flag whose patron has automatic renewal on, in patron order (Koha: `Koha::Checkouts->search({ auto_renew => 1, 'patron.autorenew_checkouts' => 1 })`). A loan that cannot be read is left as it is and told ([automatic tasks](../operations/tasks.md), item 6a).
5. **The decision**, for each loan, in Koha's order (Koha: `C4::Circulation::CanBookBeRenewed` with `$cron`, and `_CanBookBeAutoRenewed`). The rules are those of the desk renewal ([renewal](renewal.md), item 4).
   1. An on-site loan is not renewed (`onsite_checkout`). Then, where the library chose that a patron whose enrolment ended does not renew alone, the loan of such a patron is not renewed (`auto_account_expired`; [patron account](../opac/patron-account.md), item 23a), and the patron is told (item 10).
   2. **Too late** (`auto_too_late`): with `no_auto_renewal_after`, from the moment the loan was made plus that many days (or hours with `lengthunit` `hours`), when the run is at that moment or after it; with `no_auto_renewal_after_hard_limit`, from the start of that day.
   3. **Too soon** (`auto_too_soon`): the soonest moment is the due date less `noautorenewalbefore` days (or hours), at the start of the day with `NoRenewalBeforePrecision` = `date` and a loan in days, as at the desk. With `noautorenewalbefore` empty, a loan in days is renewed from the start of the day it is due, so that the run of that day renews it before it is late; Koha waits for the due time, at 23:59, and its nightly run then always finds the loan one day late and charges that day (EMP-10 of the audit of 2026-12; DEV-0092). For a loan in hours the soonest moment is the due time. A run before the soonest moment does not renew.
   4. Then the limits of the desk renewal, in its order: no renewals left (`too_many`), a suspended patron where the library chose it (`restriction`, by `RestrictionBlockRenewing`; [desk exceptions](desk-exceptions.md), item 29), overdue loans (`overdue`, by `OverduesBlockRenewing`), the balance over `FineNoRenewals` (`too_much_owing`), a loan the library asked back (`recalled`; [recall](recall.md), item 16), and a hold (`on_reserve`).
   5. Otherwise the loan is renewed. It is the last renewal (`auto_renew_final`) when the renewals the rule allows are exactly one more than those made.

   `ItemsDeniedRenewal` (empty), `UnseenRenewals` (off), recalls and bookings stay at Koha's defaults and do not refuse.
5a. **Debt first.** With the choice `circulation.debt.debt_blocks_automatic_renewal` on ([policy choices](../operations/policy-choices.md), item 44; Koha: `FineNoRenewalsBlockAutoRenew`, off), a balance over the renewal limit refuses the loan right after "too late" and before "too soon" (`auto_too_much_owing`). With no renewal limit, any debt refuses it, as in Koha, which compares the debt with an empty limit. A loan refused so gives a notice of its own (item 10), unlike `too_much_owing`. The desk and the patron renew by the limit alone. The recording `koha-overdue-restrictions-oracle.tsv` has Koha's 72 answers.
5b. **No later due date** (`no_later_due_date`; [renewal](renewal.md), item 5a; DEV-0090). A loan the run would renew until the day it is due already, or sooner, is refused: a hard due date was reached, or the enrolment ended where the library asks for the return before it. The loan keeps its renewals and one fine that grows by the day. Koha "renews" it every night: with a fine of 1.00 a day, ten days late became 1 + 2 + ... + 10 = 55.00, and ten renewals were spent. The refusal gives a notice (item 10), once, so the patron knows that the loan no longer renews itself.
6. **The renewal** is that of the desk ([renewal](renewal.md), items 5 and 6): the new due date by `renewalperiod` and the branch calendar, the count plus one and the moment. The period starts from the due date or from the run, by the policy choice ([policy choices](../operations/policy-choices.md), item 29) or, with nothing saved there, by `[circulation] automatic_renewal_base` in `elzevir.toml` (Koha: `AutomaticRenewalPeriodBase`; `due_date` by default, or `now`; the switch from Koha saves the library's value).
7. **The result on the loan** (Koha: `issues.auto_renew_error`). A renewal that is not the last leaves no result; the last renewal leaves `auto_renew_final`; a refusal leaves its reason. The run answers how many loans it renewed and how many it refused.
8. **Changed result** (Koha: the `$updated` of `Koha::Checkout::attempt_auto_renew`). A renewal always counts as changed. A refusal counts as changed when its reason differs from the stored one, except `too_many` after `auto_renew_final`.

### The result notice

9. **The preference** (Koha: the message `Auto_Renewals` of `borrower_message_preferences`). Beside the notices before and on the due date ([due notices](due-notices.md), items 1 to 3), a patron and a patron category have at most one preference for the automatic renewal notice: whether the patron wants one notice for all the loans of the run ("digest") or one per loan. It means an e-mail; no preference is no notice. It is written, copied to new patrons and refused in the same way as the other two.
10. **One per loan.** Without digest, a loan gives a notice when the run renews it, or refuses it with a changed result (item 8) for one of `too_many`, `on_reserve`, `restriction`, `overdue`, `auto_too_late`, `auto_account_expired`, `auto_too_much_owing` or `no_later_due_date`. A refusal for `too_much_owing` or `onsite_checkout` gives none, because Koha's cron lists the reasons it notifies and those two are not among them; `auto_too_soon` never gives one. Each notice has that one Item and its result.
11. **Digest.** With digest, the patron gets one notice for the run when any of the patron's loans was renewed or refused with a changed result other than `auto_too_soon`. It lists every loan of the patron the run looked at, except those refused for `auto_too_soon`, each with its result, changed or not (Koha: the letter `AUTO_RENEWALS_DGST`, whose items skip `auto_too_soon`). Here `too_much_owing` and `onsite_checkout` count as Koha's digest counts them.
12. **Sender and address.** Both kinds come from the patron's home branch (Koha: `branchcode` and `from_address` of the patron's library). The notice goes to the patron's e-mail address; a patron without one gets it in the queue as failed, like the other e-mail notices ([due notices](due-notices.md), item 12).
13. **Turning it off.** The policy choice ([policy choices](../operations/policy-choices.md), item 29), else `[circulation] automatic_renewal_notices` in `elzevir.toml` (on by default), is Koha's `AutoRenewalNotices` = `preferences`, the default. Off is `never`; `cron` is off as well, because it follows the cron's `--send-notices`, which Koha's `koha-common.cron.daily` does not pass. The switch from Koha saves it.
14. **Text.** The notice is sent like the other e-mail notices ([notices](notices.md), items 18 to 21). Its built-in text, in the server language, has one line per Item: the title and barcode, and "renewed until" the new due date, the same with "the last automatic renewal" for `auto_renew_final`, or "not renewed" with the reason. The library can change the text on the "Notices" screen ([notices](notices.md), items 34 to 37), with the placeholders `{name}`, `{library}` and `{items}`.

### Screens

15. **The patron's choice, at the desk.** The "Notices about loans" section of the patron's edit form has "renew the loans automatically" (item 2), which the patrons permission changes (Koha: `autorenew_checkouts` on the patron form). `patrons.set_auto_renew` writes it; an unknown patron is refused.
16. **On the OPAC.** The patron changes it on the account only when the library lets them, by the policy choice ([policy choices](../operations/policy-choices.md), item 29) or, with nothing saved there, by `[circulation] patrons_control_automatic_renewal`; it is off by default (Koha: `AllowPatronToControlAutorenewal`, 0 by default, and the switch saves it). Off, the account neither shows it nor accepts it.
17. **The loans.** The patron's loans at the desk and on the OPAC mark each loan with the flag, while the patron has automatic renewal on, as renewed automatically (Koha's OPAC: "scheduled for auto renewal"). After a run, a refusal other than `auto_too_soon` adds its reason (item 14's), as Koha's checkouts table shows `auto_renew_error`.

### Migration from Koha

18. **The switch** (`migrate-koha` and `switch-from-koha`) brings each patron's `borrowers.autorenew_checkouts` (absent or empty is on, Koha's default), each current loan's `issues.auto_renew` and its `issues.auto_renew_error`, and the rows of the message `Auto_Renewals` as the third preference (item 9), with the same rules as the other two ([due notices](due-notices.md), item 16): by e-mail and SMS, phone only counted, a row without transport counted as never sent.
19. **A result Koha names but the Elzevir does not have** (`too_unseen`, `auto_unseen_final`, `auto_account_expired`, `item_denied_renewal`, `recalled` and the like, which only preferences left at their defaults here never give) comes as no result, and the report counts it. The next run then counts its result as changed (item 8).
20. `verify-koha` compares the patron's flag (field `autorenew_checkouts` of `borrowers`) and each loan's flag and result (fields `auto_renew` and `auto_renew_error` of `issues`), and the preferences with the other two (field `borrower_message_preferences`).

### Proof on the oracle

21. **Koha's run.** `tools/koha-parity/auto-renewals-setup.sql` puts fictional patrons, loans, holds, a debt, the rules and the `Auto_Renewals` preferences on the disposable oracle, after a backup. The copy is dumped before the run. `automatic_renewals.pl -c` then runs, and `tools/koha-parity/auto_renewals.py` records, by Koha's numbers only, the loans marked for automatic renewal (result, due date and renewals) and the e-mail result notices (patron, letter, branch and Items). The backup is restored afterwards.
22. **The Elzevir's run.** `elzevir auto-renew-koha --data-dir <data> <record>`, on the switch of the copy made before Koha's run, runs `circ.auto_renew` at the moment Koha's started, with the base and notices of `elzevir.toml`, and reads the same by Koha's numbers. A loan of an Item without a Koha number has nothing to be compared with.
23. **The comparison.** Each loan pairs by Item: patron, result, due date and renewals must be the same. Each notice pairs by patron, letter and Items, and the branch must be the same. Any difference, or anything on one side only, fails the command. Notices by SMS or phone are counted, not compared.

## 2. Edge cases

1. A loan due in 3 days with `noautorenewalbefore` empty: not renewed, `auto_too_soon`. On the run of the day it is due, it is renewed, with no fine.
2. The same loan with `noautorenewalbefore` 3: renewed on the run three days before.
3. A loan with a hold for someone else: `on_reserve`, and the next run again refuses without a change.
4. A patron owing more than 100: `too_much_owing`.
5. `no_auto_renewal_after` 30 with a loan made 30 days ago: `auto_too_late`, before any other reason.
6. `renewalsallowed` 2 with one renewal made: renewed with `auto_renew_final`; the next run refuses with `too_many`, which is not a change.
7. A patron with automatic renewal off: the loan is not looked at.
8. The run twice on the same day: the second does nothing.
9. A patron with the notice per loan: a renewal gives a notice; `on_reserve` twice gives one notice, at the first run; `too_much_owing` gives none; `auto_too_soon` none.
10. A patron with the digest and three loans, one renewed, one too soon, one refused again for the same hold: one notice with the renewed loan and the held one.
11. A digest patron whose only change is `auto_too_soon`: no notice.
12. `automatic_renewal_notices = false`: the run renews and queues nothing.
13. The patron turns automatic renewal off at the desk: the loans lose the mark, and the run does not look at them (item 4).
14. `patrons_control_automatic_renewal` off: the OPAC has no choice, and a post of it is refused.
15. A loan refused for a hold shows the reason; one too soon shows only the mark.
16. In the switch, a patron with `autorenew_checkouts` 0 keeps it off; a loan with `auto_renew` 1 and `auto_renew_error` `on_reserve` keeps both, and the next run with the same hold sends no notice.
17. In the switch, a loan whose `auto_renew_error` is `too_unseen` comes without a result, and the report counts it.

## 3. Origin in Koha

- `misc/cronjobs/automatic_renewals.pl` (`-c`), `Koha::Checkout::attempt_auto_renew`.
- `C4::Circulation::CanBookBeRenewed`, `_CanBookBeAutoRenewed`, `GetSoonestRenewDate` (`$is_auto`), `AddRenewal` (`automatic`), `AddIssue` (`auto_renew`).
- `installer/data/mysql/kohastructure.sql`: `issues.auto_renew`, `issues.auto_renew_error`, `borrowers.autorenew_checkouts`.
- `installer/data/mysql/en/mandatory/sample_notices.yml`: `AUTO_RENEWALS`, `AUTO_RENEWALS_DGST`; `installer/data/mysql/mandatory/sample_notices_message_attributes.sql`: `Auto_Renewals`.
- `misc/cronjobs/automatic_renewals.pl`: `_ProcessRenewals`, `send_digests` (`AutoRenewalNotices`).

## 4. Parity

`exigida` for the decision and the new due date (items 5 to 8). Evidence in part a: `crates/elzevir-domain/src/auto_renewal.rs` (the decision in Koha's order, the stored and changed results, the flag of the rule) and `crates/elzevir-store/tests/auto_renewal.rs` (the run on the database: edge cases 1 to 8, the base `now`, and a rule changed after the checkout). `crates/elzevir/src/config/mod.rs` tests `automatic_renewal_base`, and `crates/elzevir-app/src/koha_prefs/mod.rs` its import. Part b: `renewal_notices` in `crates/elzevir-domain/src/auto_renewal.rs` (items 10 and 11), `crates/elzevir-store/tests/auto_renewal.rs` (the queue, edge cases 9 to 12), `crates/elzevir/src/notice_mail.rs` (the text, item 14) and `crates/elzevir/tests/patron_login.rs` (the preference on the three screens, item 9). Part c: `crates/elzevir/tests/patron_login.rs` (the patron's choice at the desk and on the OPAC, with and without the library's leave, items 15 and 16, edge cases 13 and 14), `crates/elzevir-store/tests/auto_renewal.rs` (the loans' mark and the command, edge cases 13 and 15) and `crates/elzevir-web/src/print_notices.rs` (the mark as shown, item 17). Part d: `crates/elzevir-app/tests/koha_migration.rs` (the flags and results read, the unknown result counted, edge case 17), `crates/elzevir-store/tests/koha_migration.rs` (the flags and results written, edge case 16), `crates/elzevir-store/tests/koha_due_notices.rs` (the `Auto_Renewals` preference, item 18) and `crates/elzevir-app/src/koha_verify/mod.rs` (the fields compared, item 20). The next run without a notice for an unchanged result is edge cases 3 and 9. Part e: on the oracle on 2026-12-03, with `AutomaticRenewalPeriodBase` `now` and `AutoRenewalNotices` `preferences`, 11 of 11 loans and 4 of 4 notices were the same as Koha's: two renewed, one renewed for the last time, two too soon, two refused for a hold (one again, without a notice), one refused for debt, one too late, one of a patron with automatic renewal off and one by SMS only; three single notices and one digest. `verify-koha` found no difference without a cause. Evidence of the tools: `crates/elzevir-app/src/koha_auto_renewals.rs`, `crates/elzevir-store/tests/koha_migration.rs` (the run by Koha's numbers) and `tools/tests/test_auto_renewals.py`. The first moment of an automatic renewal (item 5) is compared with the cases of `crates/elzevir-store/tests/data/koha-renewal-dates-oracle.tsv`, recorded by `tools/koha-parity/renewal_dates.pl`: the same as Koha's by the exact time, but for DEV-0092.

## 5. Deviations and choices

- **Once a day.** Koha renews again when its cron runs twice; the Elzevir runs once a day, like the notices.

## 6. Out of this version

- `--digest-per-branch` and the parallel loops of the cron.
- Koha's phone transport for the result notice, as for the other notices; the mobile transport is in [message preferences](message-preferences.md), item 19.
