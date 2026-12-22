# Notices

> Status: task 3.9, parts a (overdue notice rules and notice queue), b (suspension by notice), c (email delivery), d (hold ready notice), e (notice rules screen), f (printed notices), g (editable text), and h (checkout receipt). Based on Koha 26.05.05.

## 1. Behavior

### Overdue notice rules

1. An overdue notice rule applies to a branch (or any branch) and patron category, with up to three levels. Each level has a number of overdue days, delivery methods (email, print, both, or neither), and whether it suspends the patron.
2. The days of levels that are present increase strictly (level 2 after 1, 3 after 2) and are positive. A level may be missing.
3. **Writes** use `circ.set_overdue_notice_rules` with the notices permission ([staff profiles](../operations/staff-profiles.md), item 43d). It takes branch, category, and levels, and replaces all levels for that scope. No levels deletes the rule. Out-of-order days, a repeated level or one outside 1 to 3, or unknown branch or category are rejected without any writes.
4. A branch or patron category used in a notice rule cannot be deleted.

### Which notices are generated

5. The daily run, `circ.queue_overdue_notices`, which the server attempts every hour alongside fines, runs once per day, like Koha's cron. The first attempt of the day takes effect and other attempts that day do nothing. It checks loans that came due by today and whose items are not lost.
6. The branch of a loan is the desk branch where the checkout was made (Koha: `OverdueNoticeFrom` = `cron`, which uses `issues.branchcode`).
7. **Branch rules.** Rules of the loan branch apply. When the branch has no notice rule for any category, rules for any branch apply. A branch with rules only for another category does not fall back to rules for any branch. The patron from the category without a rule receives no notice.
8. Among applicable rules, use the one for the patron's category. Without it, no notice.
9. **Overdue days** are calendar days between the due date and today in the library time zone (Koha: `OverdueNoticeCalendar` disabled by default). With the calendar enabled, closed days at the branch do not count and no notice is generated for a branch on a day it is closed. The calendar is an institution choice of the group "Closed days" under Administration ([policy choices](../operations/policy-choices.md), item 25), `circulation.closed_days.overdue_notice_calendar`, off by Koha's default; it blocks patrons through restricting levels, so a change needs its reason (evolution roadmap item `W1-8d`).
10. **Trigger** (Koha runs `overdue_notices.pl -t` daily): a level triggers on the day any of the patron's loans at that branch is overdue by exactly the number of days of the level. The notice lists that patron's loans at that branch with the same overdue period.
11. A patron receives at most one notice per level, branch, and day. Another run the same day does not duplicate it.
12. **Delivery methods.** Each method on the level generates a queued notice. Email for a patron without an email address becomes print. A patron receives at most one print notice per level and day, even when both email and print resolve to print.
13. Each queued notice stores patron, level, branch, method, address (the patron's email address for email), day, "pending" status, and items with due dates. Templates render the text on delivery (next part).
14. The run's response gives how many notices entered the queue.

### Suspension by notice

15. When the triggering level suspends, the patron receives an "overdue" suspension with no end date (Koha: `AddUniqueDebarment` of type `OVERDUES`), even with no delivery method. A patron already suspended for overdue items stays as is.
16. This suspension is added to any suspension from overdue check-in ([suspension](suspension.md)). The patron has at most one of each type. Checkout and holds are rejected while either applies. With an overdue suspension, the rejection is the indefinite one (`USERBLOCKEDNOENDDATE`).
17. By default it ends only when staff lift it (item 12 of [suspension](suspension.md)): checking items in does not lift it (`AutoRemoveOverduesRestrictions` = `no`). Since the run happens once per day, a suspension lifted that day does not return the same day.
17a. **When a return ends it.** The library may have the end of a loan end the suspension (the choice `circulation.desk_blocks.overdue_restriction_end`, [policy choices](../operations/policy-choices.md), item 44; Koha: `AutoRemoveOverduesRestrictions`). It is decided whenever a loan of the patron ends: a check-in, an Item lost, a long overdue Item charged, an Item returned by the next checkout and a list of Items marked returned. The patron's other loans, wherever they were made, are compared with the moment of the operation, not with a return date the desk dated back.
   - `when_no_overdue`: it ends when no other loan is past its due date and time.
   - `when_no_overdue_causing_debarment`: it ends when no other loan is as many days overdue as the first level that suspends, counting days as the notices do (item 9, with `OverdueNoticeCalendar`). The rule is the one of the patron's category at the ended loan's branch, or else the general one of the category. Without a rule, it ends at once. With a rule whose levels never suspend, it ends only when nothing else is due today or before: Koha then reads the days as zero.

   The recording `koha-overdue-restrictions-oracle.tsv` has the 180 cases of Koha (`tools/koha-parity/overdue_restrictions.pl`).

### Email delivery

18. The email server is configured in `[notices.email]` in `elzevir.toml`: sender (`from`), server (`host`), port (default 465 with `tls`, 587 with `starttls`, 25 with `none`), protection (`security`, default `starttls`), and, if the server requires it, username (`user`) and the name of the environment variable holding the password (`password_env`). The password is not in the file and never in the log. Without the section, nothing is sent and notices stay pending.
19. Every 15 minutes (Koha's cron schedule for `process_message_queue.pl`), the server sends up to 100 pending email notices, oldest first.
20. Text is composed on delivery in the server language: subject by level ("Overdue items," "Second notice," "Final notice") with the branch name, and body with the patron name, branch, and one line per item (title, barcode, due date). Replies go to the branch email address when it has one.
21. A notice accepted by the server becomes "sent." A permanent rejection (invalid address, 5xx response) becomes "failed" and is not retried. Server unavailability or temporary rejection leaves the notice pending and stops delivery until next time.
22. Print notices remain pending until staff print them (items 31 to 33).

### Hold ready for pickup

23. Each patron's "hold waiting" message preference ([message preferences](message-preferences.md), item 7) says whether a patron learns that a hold is waiting. With no preference there is no notice. In Koha this is the patron's `Hold_Filled` messaging preference, copied from the category. Until task 8.2a this was a choice of e-mail and print per category (`circ.set_hold_notice`), which migration 93 turned into preferences.
24. A notice enters the queue when a hold starts waiting for pickup ([holds](holds.md), item 12), either set aside at the pickup desk or received there after transit. A hold in transit generates no notice, and setting aside an already waiting hold generates no notice either.
25. Email to a patron with no address becomes print, with at most one printed notice, as in item 12.
26. The notice stores pickup branch, item, and last pickup date. The text gives title, barcode, branch, and pickup deadline. It is sent through the delivery process in items 18 to 21.
27. A category with message preferences cannot be deleted.

### Notice rules screen

28. The "Notices" screen (`/equipe/admin/avisos`, with the notices permission) lists the overdue notice rules, with rules for any branch first: branch, category, and for each level, days, methods, and whether it suspends. Each row opens the rule. Selecting a branch (or any) and category opens a rule that is still empty.
29. An open rule shows the three levels, each with days, email, print, and "suspend." Blank days remove a level. No levels deletes the rule. Save sends the item 3 command with the screen's levels. Days that are not positive integers or a command rejection redisplay the screen with the reason and the entered values, with no writes.
30. The same screen has each patron category's message preferences, the hold notice among them ([message preferences](message-preferences.md), item 6). Save sends `circ.set_due_notices` only for changed categories.

### Printed notices

31. The "Printed notices" screen (`/equipe/circulacao/avisos`, with circulation permission) shows up to 200 pending print notices, oldest first. Each shows patron name and address, and the subject and text from item 20, the same as email, in the server language.
32. When the browser prints the page, it removes header and buttons and puts one notice on each sheet.
33. "Mark as sent" marks only the notices the page displayed as sent (`circ.mark_notice`, which now requires circulation permission). A notice that arrived later stays pending. Koha: `gather_print_notices.pl` gathers pending print notices in a file and marks them sent.

### Notice text

34. Each notice has text (subject and body): first, second, and third overdue notices, hold ready, and the notices before and on the due date (Koha letters `ODUE`, `ODUE2`, `ODUE3`, `HOLD`, `PREDUE`, and `DUE`, [due notices](due-notices.md)), and the four decisions on a purchase suggestion (Koha letters `ACCEPTED`, `REJECTED`, `ORDERED` and `AVAILABLE`, [suggestions](../acquisitions/suggestions.md), item 24). Without library text, the item 20 default is used in the server language. The claim of serial issues to a vendor (`CLAIM`, [late issues](../serials/late-issues.md), item 19) has text too, with `{vendor}`, `{contact}` and `{issues}`, and no short text for the phone. The basket's order to a vendor (`ORDER`, [orders](../acquisitions/orders.md), item 8) and the claim of late order lines to a vendor (`ORDER_CLAIM`, [late orders](../acquisitions/late-orders.md), item 12) have text with `{vendor}`, `{contact}` and `{lines}` (the order also `{basket}`), no short text for the phone, and are shown while the server can send them. The alert of a new serial issue (`SERIAL_ALERT`, [serial alerts](../serials/history-and-alerts.md), item 27) has text and a short text for the phone, shown while the server has serials. The notice of an enrolment that ends (`MEMBERSHIP_EXPIRY`, [expiry notices](expiry-notices.md), item 7) has both too.
35. On the "Notices" screen, each notice shows library text or, if absent, the default with placeholders in place of data. Saving with the notices permission stores the library text (`circ.set_notice_text`). Saving text equal to the default or using "Restore default text" deletes the library text.
36. Placeholders: `{name}` (patron), `{library}` (branch), and `{items}` (one line per item in the item 20 format) for all notices. `{date}` (pickup deadline) only in the hold notice. A decision on a purchase suggestion has no `{items}`: it has `{name}`, `{library}`, `{title}`, `{author}` and `{reason}`. The alert of a new serial issue has no `{items}` either: it has `{name}`, `{library}`, `{title}`, `{issue}`, `{published}` and `{branch}`. The notice of an enrolment that ends has `{name}`, `{library}` and `{date}`, the last day of the enrolment. Subject is a single line up to 200 characters, and body up to 8,000. Empty text, a multiline subject, or a brace that does not open a placeholder for that notice is rejected without writes. The screen redisplays with the reason and entered values.
37. Text applies on delivery to email and print, including already queued notices. Data is inserted as is, and placeholders inside the data are not expanded again.

### Checkout receipt

38. The patron record has two links opening in a new tab, "Checkout receipt" and "Quick receipt" (`/equipe/leitores/{id}/recibo`, with `?rapido=1` for quick), with circulation permission. Opening a receipt goes into audit as opening the patron record.
39. The receipt shows patron name and card, date and time, and two parts: "Checked out," for loans due after now, and "Overdue," for those already due (Koha: `IssueSlip`, letter `ISSUESLIP`). Each line has title, barcode, and due date. A section without loans says "None."
40. The quick receipt shows only loans checked out or renewed today in the library time zone (Koha: `ISSUEQSLIP`). Browser printing removes header and back link from both. News from the Koha receipt is excluded.

## 2. Origin in Koha

- `misc/cronjobs/overdue_notices.pl` with `-t` (`debian/koha-common.cron.daily`), `C4::Overdues::GetBranchcodesWithOverdueRules`, `GetOverdueMessageTransportTypes`.
- `tools/overduerules.pl`: numeric days in increasing order. A level with days and neither notice nor suspension is rejected. Elzevir accepts such a level and does nothing (item 29 saves what the screen says).
- `overduerules` and `overduerules_transport_types` tables, `message_queue` (`C4::Letters::EnqueueLetter`).
- `C4::Reserves::ModReserveAffect` and `_koha_notify_reserve` (`Hold_Filled`, letter `HOLD`, printed when the email address is missing).
- `misc/cronjobs/gather_print_notices.pl` (print).
- `C4::Members::IssueSlip` (`ISSUESLIP` and `ISSUEQSLIP` receipts).
- `tools/letter.pl` and letters `ODUE`, `ODUE2`, `ODUE3`, and `HOLD` (text).
- `misc/cronjobs/process_message_queue.pl` (`*/15` in `debian/koha-common.cron.d`), `C4::Letters::SendQueuedMessages` and `_set_message_status`.
- `Koha::Patron::Debarments::AddUniqueDebarment`, `UpdateBorrowerDebarmentFlags` (`9999-12-31` when any restriction has no end), `DelUniqueDebarment`.
- `Koha::Calendar::days_between` (with `OverdueNoticeCalendar`), subtracting closed days including both endpoints.

## 3. Parity

`exigida` for trigger days. Koha's run is a cron script the recorder cannot reach through the API. Evidence comes from tests against the code read: `crates/elzevir-domain/src/notice.rs` (days with and without calendar, triggered level, delivery methods) and `crates/elzevir-store/tests/notices.rs` (branch and any-branch rules, category with no rule, exact overdue period, one notice per day, email becoming print, lost item excluded, level that suspends with no method, checkout rejected until staff lift suspension, repeat run on the same day does not suspend again, pending email notices with their items, marking sent). `crates/elzevir-store/tests/checkout.rs` tests the hold notice: none without preferences, none in transit, a print notice on arrival for a patron without email, and no duplicate when set aside again. The screen is tested in `crates/elzevir/tests/circulation_rules.rs` (writing and reading a rule, invalid days, hold preference, missing permission), and print in `crates/elzevir/tests/patrons.rs` (listing, marking as sent). The receipt is tested in `crates/elzevir-web/src/checkout_slip.rs` (sections and quick receipt) and `crates/elzevir/tests/patrons.rs` (against the server). Text is tested in `crates/elzevir-domain/src/notice_text.rs` (placeholders and rejections), delivery (library text instead of default), and screen (save, reject, restore default). Delivery is tested against a fake SMTP server in `crates/elzevir/src/notice_mail.rs` (accepted, rejected, unavailable), and text is tested in both languages.

`crates/elzevir-domain/tests/data/koha-notices-closed-days-oracle.tsv`: the oracle's two tests of `overdue_notices.pl` (whether the branch is skipped on the day of the run, and the days late by `days_between` or `delta_days`) under both values of `OverdueNoticeCalendar` (item 9), over 8 pairs of due date and run on a fictional branch closed on Sundays and four dated days around the turn of the year (due on a closed day, two closed days in a row, a run on a closed day). Recorded by `tools/koha-parity/notices_closed_days.pl` in a transaction rolled back, with `OVERRIDE_SYSPREF_OverdueNoticeCalendar`, since the script itself reads every overdue loan; the replay (`policy_notices_oracle.rs`) agrees on all 16 lines, and `crates/elzevir-store/tests/notices.rs` shows the saved choice deciding the run.

## 4. Edge cases

1. Loan 3 days overdue and level 1 at 3 days: notice today, none tomorrow at 4 days.
2. Two loans for one patron, one 3 and one 5 days overdue, with levels at 3 and 5: two notices, one per level, each with its own item.
3. Run occurs twice on the day: one notice.
4. Patron with no email address at a level with email and print: one printed notice.
5. Level that suspends with no methods: no queued notice, and the patron is suspended.

## 5. Configuration

- Koha needs both `overduenoticerequired` on the category and a row in `overduerules`. In Elzevir the rule suffices. A category without notices is a category without rules. An import maps disabled `overduenoticerequired` to no rule.
- Koha picks a template (`letter1`..`letter3`) per level and allows letters by branch and language in Template Toolkit. Elzevir has one text per level for the library, with item 36 placeholders.
- Koha stores rendered text in `message_queue` when queueing. Elzevir renders text on delivery from the stored queue data.
- The overdue notices by SMS: their levels go by e-mail and on paper. The other messages reach the phone by [message preferences](message-preferences.md), items 13 to 21.

## 6. Deviations

None.
