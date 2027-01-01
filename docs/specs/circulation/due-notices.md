# Notices before and on the due date (v0)

> Status: v0, task 7.4 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27). Base: [notices](notices.md). Part a: the preferences, the daily run, the text and their tests. Part b: the screens of the preferences (item 5). Part c: the migration of Koha's preferences (items 16 and 17). Part d: the proof on the oracle (items 18 to 20). Criterion: **the same set of notices Koha generates for the same day**. Based on Koha 26.05.05.

A patron who chooses so gets an e-mail some days before a loan is due (Koha: the advance notice, letter `PREDUE`) and on the day it is due (Koha: the due notice, letter `DUE`). Each patron chooses, and a new patron starts from the choices of the patron's category.

## 1. Behaviour

### Preferences

1. **The patron's preferences** (Koha: `borrower_message_preferences` and `borrower_message_transport_preferences`, messages `Advance_Notice` and `Item_Due`). A patron has at most one preference for each of the two notices:
   - **before the due date**: the number of days before, from 1 to 30, and whether the patron wants one notice for all the loans due that day ("digest") or one notice per loan;
   - **on the due date**: whether the patron wants a digest or one notice per loan.

   A preference means a notice by each of its transports, e-mail and mobile ([message preferences](message-preferences.md), item 19). No preference is no notice. Koha also offers phone, which the Elzevir does not have (section 6).
2. **The category's preferences** (Koha: the same tables with a `categorycode`): each patron category has preferences of the same shape. A patron added to the category, by hand, by import or by the switch from Koha, starts with a copy of them (Koha: `SetMessagingPreferencesFromDefaults`, called when a patron is created). A later change to the category does not change its patrons, and moving a patron to another category does not change the patron's preferences.
3. **Writes.** `patrons.set_due_notices` replaces both preferences of a patron, with the patrons permission (Koha: `edit_borrowers`) or by the patron on the OPAC (Koha: `EnhancedMessagingPreferencesOPAC`, on by default). `circ.set_due_notices` replaces those of a category, with the notices permission. Days outside 1 to 30, or an unknown patron or category, are refused without any writes.
4. A patron category with preferences cannot be deleted.
5. **Screens.** The same fields appear in three places: the patron's edit form (`/equipe/leitores/{id}/avisos`), the patron's OPAC account (`/conta/avisos`) and, for each category, the "Notices" screen (`/equipe/admin/avisos/vencimento`). Each notice is a box, with its days and digest under it, faded while the box is off. The patron's form and the OPAC say when the library has no e-mail address of the patron. Days outside 1 to 30 redisplay the form with the reason, without writes. On the two staff forms, choices someone else changed while the form was open are not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7); on the "Notices" screen, changes to different categories are both kept.

### The daily run

6. The daily run, `circ.queue_due_notices`, which the server attempts every hour with the overdue notices, runs once a day like Koha's cron (`advance_notices.pl -c` in `koha-common.cron.daily`). The first attempt of the day takes effect. A loan that cannot be read is left out and told ([automatic tasks](../operations/tasks.md), item 6a).
6a. **Days the server was off.** The notice before the due date whose day passed since the last run still goes out while the due date is ahead, with the real due date in it, and at most once for a loan. The notice of the due date itself never goes out late: the next day it would be wrong, and the overdue notices take over. The last run is the row of `daily_runs`; with none, only today counts, so a new library sends nothing for the past. Koha looks at today alone ([DEV-0074](../../known-deviations.md)).
7. **The loans it looks at** (Koha: `C4::Circulation::GetUpcomingDueIssues`, `-m` 30 by default). Every loan out, with or without a lost Item, whose due date is from today to 30 days after today. The days until the due date are calendar days between today and the due date in the library time zone, without the calendar (Koha: `TO_DAYS(date_due) - TO_DAYS(NOW())`).
8. **On the due date.** A loan due today gives a due notice when its patron has the "on the due date" preference.
9. **Before the due date.** A loan due in exactly as many days as the patron's "before" preference gives an advance notice. A loan due in another number of days gives none.
10. **One per loan.** Without digest, each loan gives its own notice, from the branch where the loan was made (Koha: `--frombranch item-issuebranch`, the default), with that one Item.
11. **Digest.** With digest, the patron gets one notice of each kind for the day, from the patron's home branch, with every loan of the patron due in that number of days, at any branch (Koha: `send_digests` without `--digest-per-branch`, letters `PREDUEDGST` and `DUEDGST`).
12. **Address.** The notice goes to the patron's e-mail address. A patron without one still gets the notice in the queue, as failed, which is how Koha's queue ends after its sender finds no address (`NO_EMAIL`). There is no printed notice: Koha has no print for these notices.
13. The run's response gives how many notices entered the queue.

### Text

14. The notice is sent like the other e-mail notices ([notices](notices.md), items 18 to 21). Its built-in text, in the server language, says that the Items are due soon (before) or today (on the date), with one line per Item (title, barcode, due date).
15. Both notices have a text the library can change on the "Notices" screen ([notices](notices.md), items 34 to 37), with the placeholders `{name}`, `{library}` and `{items}`. The same text serves one loan and a digest.

### Migration from Koha

16. **The switch** (`migrate-koha` and `switch-from-koha`) reads `message_attributes`, `borrower_message_preferences` and `borrower_message_transport_preferences`, and brings the rows of the six messages of [message preferences](message-preferences.md), item 1 (`Advance_Notice` and `Item_Due` here). Other messages stay behind.
    - A row comes with its `email` and `sms` transports, its `days_in_advance` and `wants_digest`.
    - A row whose only transports are by phone (`phone`, `itiva`) does not come. The report counts it, and counts the patrons left with no message because of it.
    - A row Koha never sends does not come either, and the report counts it: a row without transports, and an advance row with days outside 1 to 30. Koha sends nothing without a transport; on the due date, the script takes the `Item_Due` path, so an advance at 0 days never goes out; and `advance_notices.pl -m 30` looks no further than 30 days.
    - A category's rows become its preferences when the switch first takes the category. A category the switch finds by name keeps its own preferences, unless Koha's category has some.
    - A patron the switch adds gets Koha's own rows, in place of the copy of the category's that adding makes (item 2): in Koha, the patron's rows are what the script reads. A patron a former run added keeps its preferences.
17. `verify-koha` compares each migrated patron's preferences with those item 16 gives. A patron whose preferences differ is a difference in `borrowers`, field `borrower_message_preferences`.

### Proof on a copy of the library

18. **Koha's side.** On a copy (the oracle's, backed up with `mysqldump` and restored after), `tools/koha-parity/due-notices-setup.sql` adds fictional patrons, loans and preferences, a second branch, and e-mail letters reduced to `<<items.content>>`. Then `advance_notices.pl -c --itemscontent itemnumber` runs, and `tools/koha-parity/due_notices.py` reads the day's `PREDUE`, `PREDUEDGST`, `DUE` and `DUEDGST` from `message_queue` as JSON: for each notice by e-mail or SMS, the `borrowernumber`, the letter, the transport, the branch and the `itemnumber`s ([message preferences](message-preferences.md), item 28). The branch of one loan's notice is the one whose address sent it; a digest's is the patron's home branch, which Koha's letter names (`send_digests`). Notices by phone or print are counted only. No name, address, card number or barcode is written.
19. **The Elzevir's side.** `elzevir due-notices-koha --data-dir DIR LIST.json`, after `switch-from-koha` of the same copy, gives the notices the daily run would queue on the recorded day (items 7 to 11), by Koha's numbers, without writing anything.
20. **Report.** Each notice is paired by patron, letter, transport and Items: the same, from another branch, or on one side only. The command fails on any difference.

## 2. Edge cases

1. "Before" at 3 days: a loan due in 3 days gives a notice; due in 2 or 4 days, none.
2. "On the due date" with no "before": a loan due today gives a notice, a loan due tomorrow none.
3. Two loans due in 3 days, made at two branches, without digest: two notices, each from its branch. With digest: one notice from the patron's home branch with both Items.
4. A digest for a patron with one loan due in 3 days and one in 5, "before" at 3 days: one notice with the first loan only.
5. A loan already overdue: no notice from this run (the overdue notices handle it).
6. A patron without an e-mail address: a failed notice, not sent.
7. The run twice on the same day: the second does nothing.
8. A new patron of a category with "before" at 2 days gets the same; a change to the category afterwards leaves the patron as is.
9. Days 0 or 31 refused.
10. In the switch, a patron with an advance by e-mail and SMS gets it by both, and one by SMS only gets it by SMS; a patron with it by phone only gets nothing, and the report counts the patron.
11. In the switch, a patron of a category with preferences, without rows of its own in Koha, gets no notice, as in Koha.

## 3. Origin in Koha

- `misc/cronjobs/advance_notices.pl` (`-c`, defaults `-m 30`, `--frombranch item-issuebranch`, no `--digest-per-branch`).
- `C4::Circulation::GetUpcomingDueIssues`.
- `C4::Members::Messaging::GetMessagingPreferences`, `SetMessagingPreference`, `SetMessagingPreferencesFromDefaults`.
- `installer/data/mysql/mandatory/sample_notices_message_attributes.sql` and `sample_notices_message_transports.sql` (the messages and their transports: email, sms, phone).
- `C4::Letters::EnqueueLetter` and `_send_message_by_email` (`NO_EMAIL`).
- `installer/data/mysql/kohastructure.sql`: `message_attributes`, `borrower_message_preferences`, `borrower_message_transport_preferences`.

## 4. Parity

`exigida` for the notices generated: patron, kind, branch and Items (items 6 to 12). Evidence in part a: `crates/elzevir-domain/src/due_notice.rs` (each rule and edge cases 1 to 5 and 9) and `crates/elzevir-store/tests/due_notices.rs` (the run on the database, edge cases 6 to 8, category in use). Part b: `crates/elzevir/tests/patron_login.rs` (the three screens, permissions, refused days) and `crates/elzevir-web/src/due_notices.rs` (the fields), checked in a browser at 1280 and 390 px, light and dark. Part c: `crates/elzevir-store/tests/koha_due_notices.rs` (item 16, edge cases 10 and 11, a second run, and item 17), with the fictitious rows of `crates/elzevir-app/tests/data/koha-due-notices.sql`. Part d: the proof on the oracle on 2026-12-03 (items 18 to 20): six fictional patrons (one-loan advance at two branches, advance and due-date digests across two branches, a due notice with an overdue loan beside it, SMS only, no e-mail address, a digest of one loan), 12 loans; `verify-koha` without differences; 7 of 7 e-mail notices the same, and Koha's one SMS notice counted. The comparison is tested in `crates/elzevir-app/src/koha_due_notices.rs`, the notices by Koha's numbers in `crates/elzevir-store/tests/koha_migration.rs`, and the recorder in `tools/tests/test_due_notices.py`.

## 5. Deviations and choices

- **Phone.** Koha's `phone` transport is not brought; the switch reports the patrons whose preferences had only it. SMS is the mobile transport ([message preferences](message-preferences.md), item 13).
- **Koha sends twice when its cron runs twice a day.** The Elzevir runs once a day (item 6), like the overdue notices.
- **Address.** Koha reads the address when it sends; the Elzevir stores it when it queues, like the other notices.
- **Sender of a digest.** Koha's digest letter names the patron's home branch, but Koha sends it from the address of the branch of the last loan it read, an accident of `advance_notices.pl` (seen on the oracle: a digest of loans at two branches went from the second). The Elzevir uses the home branch for both, so replies go to the branch the letter names.

## 6. Out of this version

- Koha's phone transport.
- `--digest-per-branch`, `--frombranch item-homebranch` and `--library`.
- Applying a category's preferences to its existing patrons (Koha: `borrowers-force-messaging-defaults.pl`).
- The other messages of Koha's table (check-in, checkout, hold reminder, expiry), which came with their own tasks ([message preferences](message-preferences.md), item 1). The automatic renewal notice shares these preferences and screens ([automatic renewal](automatic-renewal.md), item 9).
