# Notices

> Status: task 3.9, parts a (overdue notice rules and notice queue), b (suspension by notice), c (email delivery), d (hold ready notice), e (notice rules screen), f (printed notices), g (editable text), and h (checkout receipt). Items 41 to 50, the notice center, come from evolution roadmap item W2-25. Based on Koha 26.05.05.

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
17. It ends only when staff lift it (item 12 of [suspension](suspension.md)). Checking items in does not lift it (`AutoRemoveOverduesRestrictions` = `no`, the default). Since the run happens once per day, a suspension lifted that day does not return the same day.

### Email delivery

18. The email server is configured in `[notices.email]` in `elzevir.toml`: sender (`from`), server (`host`), port (default 465 with `tls`, 587 with `starttls`, 25 with `none`), protection (`security`, default `starttls`), and, if the server requires it, username (`user`) and the name of the environment variable holding the password (`password_env`). The password is not in the file and never in the log. Without the section, nothing is sent and notices stay pending.
18a. **Where answers go.** Answers to a notice go to its branch's e-mail (item 20). When the branch has none, or what it has does not read as an address, answers go to `email_reply_to` in `[notices]`, and without it to the sender (Koha: `ReplytoDefault`, `Koha::Email::create`). The same address answers for the mail that goes at once: password recovery, self-registration, and claims and orders to vendors when `[serials] claims_reply_to` or `[acquisitions] orders_reply_to` is not set. It may carry a name, such as `Atendimento <atendimento@example.org>`.
18b. **Where undelivered mail returns.** The servers on the way return a message they could not deliver to `email_return_path` in `[notices]`, and without it to the sender (Koha: `ReturnpathDefault`, `Koha::Email::send_or_die`). It goes only to the mail server, as the envelope's sender (`MAIL FROM`): the patron does not see it. Elzevir does not read that mailbox, so a message returned later does not change the notice in the center (item 44); a person looks after it.
18c. **Beside the server, not with it.** Both keys stand in `[notices]`, because `[notices.email]` needs the server's name and Koha does not keep it among its preferences: the switch writes the two addresses, and they take effect when the library fills in its server ([preferences](../migration/koha-preferences.md), item 4). A value that is not one e-mail address stops the server from starting, with the name of the key. Koha's reply and return address of each branch (`branchreplyto`, `branchreturnpath`) has no field here: a branch has one e-mail.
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
33a. **A limit of lines, for a preprinted form.** The choice "How many items does a printed overdue notice list at most?" (`circulation.printed_notices.print_notices_max_lines`, Koha: `PrintNoticesMaxLines`) cuts the list of a printed overdue notice to that many items, the longest overdue first. Zero, the default as in Koha, lists them all. It counts when the notice is printed, so it also holds for notices queued before the choice, and the queue keeps every item: raising the limit brings them back until the notice is marked as sent.
33b. **The rest is said, not dropped.** Under the last item, a line says how many more there are and to ask the library for the full list. It is part of `{items}`, so it shows with the library's own text too. Koha adds a sentence at the end of the letter, and only when the patron has no e-mail address: with an e-mail address and a level that also prints, it cuts the printed letter without saying so. E-mail and the other printed notices are never cut.
33c. **Before saving,** the choice says how many overdue notices wait to be printed now, and how many of them would be cut.

### Notice text

34. Each notice has text (subject and body): first, second, and third overdue notices, hold ready, and the notices before and on the due date (Koha letters `ODUE`, `ODUE2`, `ODUE3`, `HOLD`, `PREDUE`, and `DUE`, [due notices](due-notices.md)), the reminder of a hold still waiting (`HOLD_REMINDER`, [hold reminder](hold-reminder.md)), and the four decisions on a purchase suggestion (Koha letters `ACCEPTED`, `REJECTED`, `ORDERED` and `AVAILABLE`, [suggestions](../acquisitions/suggestions.md), item 24). Without library text, the item 20 default is used in the server language. The claim of serial issues to a vendor (`CLAIM`, [late issues](../serials/late-issues.md), item 19) has text too, with `{vendor}`, `{contact}` and `{issues}`, and no short text for the phone. The basket's order to a vendor (`ORDER`, [orders](../acquisitions/orders.md), item 8) and the claim of late order lines to a vendor (`ORDER_CLAIM`, [late orders](../acquisitions/late-orders.md), item 12) have text with `{vendor}`, `{contact}` and `{lines}` (the order also `{basket}`), no short text for the phone, and are shown while the server can send them. The alert of a new serial issue (`SERIAL_ALERT`, [serial alerts](../serials/history-and-alerts.md), item 27) has text and a short text for the phone, shown while the server has serials. The notice of an enrolment that ends (`MEMBERSHIP_EXPIRY`, [expiry notices](expiry-notices.md), item 7) has both too. The notice of a hold the library cancelled (`HOLD_CANCELLATION`, [holds](holds.md), item 24) has text and no short text for the phone, and goes only once the library has saved its text. The messages about the account, the welcome (`WELCOME`), the password that changed (`PASSWORD_CHANGE`) and the receipts of a payment and of a write-off (`ACCOUNT_PAYMENT`, `ACCOUNT_WRITEOFF`), have text and no short text for the phone ([messages about the account](account-messages.md)). The notice of a renewal (`RENEWED`) has both, and the messages that a hold was placed, to its patron (`HOLDPLACED_PATRON`) and to the library (`HOLDPLACED`), have text and no short text ([notices of a renewal and of a hold placed](renewal-and-hold-placed-notices.md), item 7).
35. On the "Notices" screen, each notice shows library text or, if absent, the default with placeholders in place of data. Saving with the notices permission stores the library text (`circ.set_notice_text`). Saving text equal to the default or using "Restore default text" deletes the library text. For the notice of a cancelled hold, saving the text offered keeps it as library text, since that is what turns the notice on, and its button reads "Stop sending this notice".
36. Placeholders: `{name}` (patron), `{library}` (branch), and `{items}` (one line per item in the item 20 format) for all notices. `{date}` (pickup deadline) only in the hold notice and in the reminder of a hold still waiting. A decision on a purchase suggestion has no `{items}`: it has `{name}`, `{library}`, `{title}`, `{author}` and `{reason}`. The alert of a new serial issue has no `{items}` either: it has `{name}`, `{library}`, `{title}`, `{issue}`, `{published}` and `{branch}`. The notice of an enrolment that ends has `{name}`, `{library}` and `{date}`, the last day of the enrolment. The notice of a cancelled hold has `{name}`, `{library}`, `{title}` and `{reason}`. The messages about the account have `{name}` and `{library}`, and the welcome also `{card}`, the receipts also `{amount}` and `{lines}`. The messages that a hold was placed have `{name}`, `{library}` and `{title}`, and the one to the library also `{pickup}` and `{card}`. Subject is a single line up to 200 characters, and body up to 8,000. Empty text, a multiline subject, or a brace that does not open a placeholder for that notice is rejected without writes. The screen redisplays with the reason and entered values.
37. Text applies on delivery to email and print, including already queued notices. Data is inserted as is, and placeholders inside the data are not expanded again.

### Checkout receipt

38. The patron record has two links opening in a new tab, "Checkout receipt" and "Quick receipt" (`/equipe/leitores/{id}/recibo`, with `?rapido=1` for quick), with circulation permission. Opening a receipt goes into audit as opening the patron record.
39. The receipt shows patron name and card, date and time, and two parts: "Checked out," for loans due after now, and "Overdue," for those already due (Koha: `IssueSlip`, letter `ISSUESLIP`). Each line has title, barcode, and due date. A section without loans says "None."
40. The quick receipt shows only loans checked out or renewed today in the library time zone (Koha: `ISSUEQSLIP`). Browser printing removes header and back link from both. News from the Koha receipt is excluded.

### Notice center

41. **The page (evolution roadmap item `W2-25`).** `/equipe/circulacao/central-de-avisos`, in the Circulation hub with the desk permission ("Operate the desk", [staff profiles](../operations/staff-profiles.md), item 41), lists the notices of the patrons of record, the newest first, 50 a page. Each line has the day it was queued, the patron with a link to the record, the notice (the name of its text, item 34), the branch, the channel (e-mail, phone, or paper), and its state. An anonymized patron's notices are not listed.
42. **States.** "To send" is a pending e-mail or phone notice, "To print" a pending printed one, "Sent" and "Failed" as recorded. The page opens on every state. It filters by state and by channel, and each state's name carries its count under the channel chosen. The total and the page shown are always said.
43. **No title is listed.** The list says which notice went out, not which titles it was about, so that it is not a second reading history next to the one the patron consents to ([patrons](patrons.md)). The destination address or number shows only on a failed notice, where it is what has to be corrected.
44. **Why a notice failed.** The sender records the reason with the outcome (`circ.mark_notice`): the address cannot be read (`BadAddress`), the message could not be written (`NotWritten`), the mail server refused it, with its reply code (`Refused`), the library has no channel to the phone (`NoChannel`), or no channel took it (`NotTaken`). A notice queued without an address fails at once (Koha: `NO_EMAIL`, `MISSING_SMS`), and its reason is the missing address. A failure recorded before this item has no reason, and the page says that it was not recorded. Each reason comes with the next step. The reason stays in the audit log, where the outcome is already recorded; no column repeats it.
45. **Send again.** A failed or sent notice can be sent again (`circ.resend_notice`, desk permission): it goes back to pending, and the next delivery (item 19) or the print page (item 31) takes it. The address is read again from the patron's record, so correcting the record is enough (Koha: `C4::Letters::ResendMessage`, which clears the address of an e-mail; here the phone number is read again too). The text is written on delivery, from the notice's own data and the text in force then (item 37).
46. **Refusals to send again.** `StillPending`: the notice already waits, so nothing changes. `NoAddress`: the record has no e-mail address or mobile number for the notice's channel, and the page links to the record. `NoLongerWaiting`: a hold reminder whose hold was picked up, cancelled or has another last day ([hold reminder](hold-reminder.md), item 8). `Gone`: no such notice, or an anonymized patron's. `Forgotten`: the message about a hold cancelled or just placed already went out, and the title it named was deleted then ([holds](holds.md), item 24; [notices of a renewal and of a hold placed](renewal-and-hold-placed-notices.md), item 6). `NoBranchAddress`: the message to the library, whose branch has no e-mail address.
47. **A channel with no provider.** While the server has no `[notices.email]` section, e-mail notices wait and none is lost; the page says so above the list when any waits, naming the section. A phone notice without a channel fails with `NoChannel` (item 44), and is sent again after the channel exists.
48. **The runs of the day.** Above the list, the page says whether each daily run of circulation went through today, and when it last did: overdue notices, notices before and on the due date, automatic renewals, enrolments about to end, reminders of holds still waiting, fines, and expired holds. The first five also say how many notices they queued that day. A run that has not gone through today is marked, with what to do: the server tries every hour while it is on. A run that never went through says so. The expired holds run is a choice of the library, off by default (`expire_waiting`, [holds](holds.md), item 18): while it is off, the page says it is off and where to turn it on, and does not mark it as missed. The same goes for the enrolments about to end and the hold reminders while their number of days is zero. The full screen of the background tasks is a later item (`W4-06`).
49. **On the patron record,** "Notices sent", in the section Notices, has the patron's five latest notices, with the day, the channel, the state, and the reason of a failure, and a link to the center with only that patron's notices (`?leitor=<id>`), where they are sent again.
50. **Log and History.** The page names patrons, so opening it is logged before it leaves the server, as one `patrons.view_notices` entry with the patrons on the page, as for the waiting holds ([holds](holds.md), item 30). A notice that failed and one sent again show in the History of the patron. A delivery that went well does not: the center has it.

### Preview of a text

51. **Seeing a text before it goes out (evolution roadmap item `W2-25`).** On the "Notices" screen each text has a "Preview" button beside "Save". It shows the text as it stands in the form, saved or not, filled in for a fictional reader, and stores nothing. The form keeps what was typed, and the preview opens under it, with the focus on its title. Leaving the page with a text typed or previewed and not saved asks first. It needs the permission of the screen.
52. **The channels.** The e-mail text shows its subject and its body once, for e-mail and, when the notice may also be printed (the overdue notices, the hold, the hold reminder and the enrolment that ends), for paper: both send the same text (item 37). The short text shows once per channel the library has, in the order they are tried ([message preferences](message-preferences.md), item 15): Telegram and WhatsApp take it whole; SMS shows it cut to `max_chars` as the sender cuts it (item 20 there), with how many characters the text has and how many the channel takes.
53. **The fictional reader.** The name, the titles, the barcodes and the vendor are invented and come with the language of the server. No patron, loan or vendor of the library is read. The branch is the first of the library, because its name counts in the length of a text. The dates are around today: due 5 days ago in an overdue notice, in 2 days in the notice before the due date, today on the due date, in 14 days in the checkout and the renewal, a hold that waits 7 more days (2 in its reminder), and an enrolment that ends in 30. The notice of the automatic renewal has a loan renewed and one refused. The notice of a cancelled hold has an invented reason.
54. **A field with no value.** Some placeholders may have no value: `{author}` and `{reason}` of a purchase suggestion, `{published}` of a serial issue, and `{contact}` of a vendor. When the text uses one of them, the preview shows the notice a second time without those values, and says of each what takes its place: the words the notice uses ("not given"), or nothing.
55. **Refusals.** The preview refuses what the save refuses (item 36), with the same words: an unknown placeholder, an empty text, a text too long, a subject or a short text of two lines. A short text has no preview while the library has no channel to the phone.

## 2. Origin in Koha

- `members/notices.pl` and `C4::Letters::ResendMessage` (the patron's notices, with resending); `message_queue.failure_code` (`_set_message_status`). Koha has no list of every patron's notices: the center is Elzevir's own.
- `misc/cronjobs/overdue_notices.pl` with `-t` (`debian/koha-common.cron.daily`), `C4::Overdues::GetBranchcodesWithOverdueRules`, `GetOverdueMessageTransportTypes`.
- `tools/overduerules.pl`: numeric days in increasing order. A level with days and neither notice nor suspension is rejected. Elzevir accepts such a level and does nothing (item 29 saves what the screen says).
- `overduerules` and `overduerules_transport_types` tables, `message_queue` (`C4::Letters::EnqueueLetter`).
- `C4::Reserves::ModReserveAffect` and `_koha_notify_reserve` (`Hold_Filled`, letter `HOLD`, printed when the email address is missing).
- `misc/cronjobs/gather_print_notices.pl` (print).
- `C4::Members::IssueSlip` (`ISSUESLIP` and `ISSUEQSLIP` receipts).
- `svc/letters/preview`, opened from `tools/letter.pl`: Koha renders the text of the form with a real loan or hold, whose barcode and patron number the staff member types. Elzevir uses invented data, so the screen of the texts never shows a patron (items 51 to 55).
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
6. E-mail refused by the server (550): the notice fails with that code, and shows it. The staff correct the address and send it again: it waits, with the new address.
7. The same notice sent again twice: the second time it already waits, and nothing changes.
8. A failed notice whose patron has no e-mail address any more: it is not sent again, and stays failed.

9. Preview of a decision on a suggestion whose text has `{author}`: shown with an author, and again with "not given". Without `{author}` and `{reason}` in the text, shown once.
10. Preview of an overdue text with `{date}`: refused as the save refuses it, and the form keeps the text.
11. Three items overdue and a limit of two: the printed notice lists the two due first and says "1 more item"; the same level by e-mail lists the three.
12. As many items as the limit: all listed, and no line about more.

## 5. Configuration

- Koha needs both `overduenoticerequired` on the category and a row in `overduerules`. In Elzevir the rule suffices. A category without notices is a category without rules. The switch from Koha brings the rows as rules and maps disabled `overduenoticerequired` to no rule ([switch](../migration/koha-cutover.md), item 7d).
- Koha picks a template (`letter1`..`letter3`) per level and allows letters by branch and language in Template Toolkit. Elzevir has one text per level for the library, with item 36 placeholders.
- Koha stores rendered text in `message_queue` when queueing. Elzevir renders text on delivery from the stored queue data.
- The overdue notices by SMS: their levels go by e-mail and on paper. The other messages reach the phone by [message preferences](message-preferences.md), items 13 to 21.

## 6. Deviations

None.
