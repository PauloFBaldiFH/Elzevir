# The tasks the system runs by itself (v0)

> Status: v0, item `W4-06` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in three parts: the registry and the history of the runs (items 1 to 13), the screen with "Run now" (items 14 to 20), and the operation tasks (backups, covers and index) on the same screen (items 21 to 23). Based on: [notices](../circulation/notices.md) (item 48), [scheduling and history](scheduler.md), [account](../circulation/account.md) (items 14 and 20), [LGPD](../circulation/lgpd.md) (item 15). Based on Koha 26.05.06.

Fines, notices, automatic renewals, retention and other work run while nobody asks for them. The library has to be able to say what ran, when, and with what result, without opening the server.

## 1. Behavior

### The registry

1. **One registry.** `elzevir_app::tasks::Task` names every task the server runs by itself on the library's data. The run modules, the notice center and the task screen read it. A new task is added there and nowhere else.
2. **The tasks.** Each has a stable name, which the history stores, and a cadence.

   | Name | What it does | Cadence | Off when |
   |---|---|---|---|
   | `fines` | Fines of overdue loans ([account](../circulation/account.md), item 14) | hourly | never |
   | `expired_holds` | Cancels holds past their last day in the queue and, when the library chose it, past their last day to pick up ([holds](../circulation/holds.md), item 18) | hourly | never |
   | `suspended_holds` | Resumes suspended holds whose day came (holds) | hourly | never |
   | `any_edition_requests` | Brings the requests for [any edition](../circulation/any-edition.md) to the editions their Works have now (item 10 there) | hourly | never |
   | `auto_renewals` | [Automatic renewals](../circulation/automatic-renewal.md) | daily | never |
   | `overdue_notices` | Overdue notices ([notices](../circulation/notices.md), item 5) | daily | never |
   | `due_notices` | Notices before and on the due date ([due notices](../circulation/due-notices.md), item 6) | daily | never |
   | `expiry_notices` | [Enrolments about to end](../circulation/expiry-notices.md) | daily | its number of days is zero |
   | `hold_reminders` | [Holds still waiting](../circulation/hold-reminder.md) | daily | its number of days is zero |
   | `long_overdue` | Long overdue Items become lost (account, item 20) | hourly | not configured |
   | `return_claims` | Claims past the library's term, whose Item is given up, and settled claims past the days they are kept ([return claims](../circulation/return-claims.md), items 12 and 16) | hourly | the library chose neither number |
   | `account_closing` | Accounts closed after a refusal of the [privacy policy](../opac/privacy-policy-consent.md) | hourly | never |
   | `age_moves` | The category of who grew past its ages ([ages of a category](../circulation/category-ages.md), item 17) | hourly, and a patron at most once a day | the library did not choose it |
   | `patrons.retention` | Retention periods ([LGPD](../circulation/lgpd.md), item 15) | daily | never |
   | `serials.late` | [Late serial issues](../serials/late-issues.md) | daily | never |
   | `serials.batches` | [Batches of subscriptions](../serials/subscription-batches.md) left for a day that came (item 18 there) | hourly | never |
   | `temporary_places` | Items whose [temporary place](../catalog/temporary-places.md) began or ended, for the search by location (item 14 there) | hourly | never |
   | `embargoes` | Works of the repository whose [embargo](../repository/academic-output.md) is over open to the public (item 4 there) | hourly, and when the server starts | never |
   | `unused_images` | Images no text mentions ([news and pages](../interface/news-and-pages.md), item 19) | hourly | never |
   | `bin_purge` | The bin past its period ([record bin](../catalog/record-bin.md), item 56) | daily | the library did not choose it |
   | `import_batches` | Staged import batches past their retention ([import recipe](../catalog/import-recipe.md)) | daily | never |
   | `harvests` | Repositories [harvested by OAI-PMH](../catalog/oai-harvesting.md) every day (item 19 there) | daily | no repository in use is marked |
   | `edi_files` | Files of vendors in their folders, and messages applied by themselves ([EDIFACT](../acquisitions/edifact.md), items 78 to 90) | hourly | the module is off, or no connection has a folder or applies anything |
   | `covers` | Covers looked up in the outside sources ([covers](../catalog/covers.md), item 21) | hourly | the library chose no source |
   | `database_check` | The database read whole, to find damage (item 24a) | daily | never |
   | `backup` | The backup on the server ([scheduling and history](scheduler.md)) | on the chosen days | only when asked, if no day was chosen |
   | `remote_copy` | The copy of the backup that leaves the computer (scheduler) | after the backup, or by its own plan | the library chose no place |
   | `restore_rehearsal` | The last backup opened aside, to prove that it can be restored (item 24) | every 30 days | no backup was made on this server yet |
   | `scheduled_reports` | The [reports on a schedule](reports.md) whose day and time came | looked at every minute | never |

3. **The rules do not change.** A task runs the same command as before, in the same order, with the same clock and time zone as parameters. This item only records it.
4. **What is not here.** The sending of notices that already wait is continuous, and the [notice center](../circulation/notices.md) shows it. The counts of the [searches without a result](../opac/searches-without-result.md) are written every fifteen minutes while there is something to write, and as the server stops. The search index follows each change (item 22).

### The history

5. **One line per run.** `task_runs` keeps the task, the day in the library's time zone, the start, the end, the outcome (`done`, `failed` or `interrupted`), how many records it handled, how many it left out, and which staff account asked for it (none when the server did it by itself). It names no patron and no record.
6. **Handled and left out.** Handled counts what the task changed or queued: fines whose amount changed, loans renewed, notices queued, accounts closed. Left out counts what it looked at and had to leave: a loan it could not renew, a patron who still owes and cannot be anonymized, a subscription that could not be marked, an import batch in use. A run with nothing to do is done, with zero.
6a. **A record that cannot be read does not stop the others.** The fines, the automatic renewals, the overdue notices, the notices before and on the due date, the hold reminders and the long overdue Items look at each loan or hold by itself. When something stored in one cannot be read, such as a due date that is no date, the run undoes what it had written of that one, leaves it out, and goes on.
    - It is never silent: the run counts it as left out, the page asks for attention (item 19), and the log has one line for each, `task.record_unread`, with the task, whether it is a loan or a hold, and its number. It never has the patron.
    - Nothing is guessed: nobody is charged, renewed or told about a record that was not understood. An hourly task looks at it again the next hour, and a daily one the next day. A fine then counts all its days.
    - Only what cannot be read is left. A full disk, a busy database or a damaged file still stops the run, which fails and is tried again.
    - More than 100 such records are no damaged record but a database this version does not understand, and the run fails, as the [search](../catalog/search.md) does (item 11c there).
7. **Begin and finish.** A run is written when it begins (`tasks.begin`) and again when it ends (`tasks.finish`), so a run cut in the middle leaves a trace.
8. **Once a day.** A daily task that was already done on the day does not begin again (`TaskRefusal::DoneToday`), and the refusal writes nothing. "Done" is what the task itself recorded in `daily_runs`, in the transaction of its work, or a run of the day that ended well. `daily_runs` stays because it is what keeps a notice from going out twice even when the server stops between the work and the end of the run; the history alone could not promise it.
9. **Failure.** A failed run of a daily task does not count as done: the server tries again the next hour, and each try is a line.
9a. **Days off.** The automatic renewal makes up for the days on which the server ran no task at all, which the history shows as days with no line of any task ([automatic renewal](../circulation/automatic-renewal.md), item 3a). No other task does: the fines count the late days by themselves, and an old reminder helps nobody.
9b. **A date in doubt.** While the date of the computer is in doubt almost every task waits, leaves no line, and is refused when asked for ([the date of the computer](clock.md), items 4 and 5).
10. **Interruption.** When the server starts, and when a task begins, a run still open is one that a stopped server left: it becomes `interrupted`, with the moment it was found as its end. If the work had been committed, item 8 still holds.
11. **A task that is off** does not begin and leaves no line: it is not late. A choice that could not be read is not "off": the run is written, and it fails.
12. **How long.** When a run ends, the runs of the same task more than 90 days before its day are deleted. The latest run of a task is always kept. Koha: `cleanup_database.pl --jobs-days`, one day by default and only for the index jobs; a longer period lets the library see a month back.
13. **The notice center** ([notices](../circulation/notices.md), item 48) reads the day of the last run of the fines and of the expired holds from the history, not from the audit log.

### The screen

14. **Automatic tasks** (`/equipe/admin/tarefas`, in Administration, Operation). One row per task: what it does; its last run, with how it ended, what it did and who asked for it; when it runs next; and how often. A task that is off says so in place of the next time, with who turns it on and where. Before the history has a run, the row shows the day the task claimed (item 8). The page names no patron, no record but the Items of item 19a, no path of the disk and no address: what went wrong in detail is in the server log.
15. **When it runs next** is the next try of the server's own loop, which begins when the server starts and goes on every hour; a daily task already done today shows the first try of tomorrow. It is not a promise: a server that is off runs nothing, and item 19 is how the library learns it.
16. **The runs of a task** (`/equipe/admin/tarefas/{number}`): the newest first, 50 a page, with the total, and a filter that leaves out the runs that found nothing to do. Each line says when it began and ended, the result, what it did, and who asked: the server, or a staff account.
17. **Run now** runs the task at once, by the same door as the server's own loop, so it is the same work under the same rules. It answers on the same page. A run that takes longer than five seconds goes on by itself, and the page says so.
18. **Running again repeats nothing.** Nobody is charged or notified twice:
    - A daily task already done today is refused, and the page shows "Done today" in place of the button. A form sent anyway gets the refusal with the reason and the next time.
    - An hourly task looks at what is there now: a fine is the amount owed today, not one more charge, and a hold that ended does not end again.
    - Two people who ask at the same moment, or one who asks while the server runs the same task: the second is refused, because it is running.
    - A task that is off does not run, and the refusal says who turns it on.
19. **What needs attention.** A task whose last run failed, that could not read a record (item 6a), or that has not been done since before yesterday, is marked on the page and counted in Administration, Pending. One that began and never came to its end counts from the day of its first try, the oldest run the history has. A task that is off never is, nor one the history knows nothing of. The automatic renewals also leave out the loans the rules refuse, so their number alone asks for nothing: a loan they cannot read is in the log. In the first hour after the server starts only a failure counts, because the server is still catching up. A run that ends well clears it.
19a. **A loan whose due date cannot be read** stops more than the runs: the Item can be neither returned nor renewed, and the record of its patron does not open. Elzevir never writes such a date; another program that changed the database, or a damaged file, leaves one. While there is any, the page has a section above the tasks with these loans: the title, the barcode and the day it was lent, when that can be read. It never has the patron. It shows the first 100 and says how many there are. It counts as one thing that needs attention, here and in Administration, Pending, whether or not a run has met the loan.
    - **A new due date.** Each of them has a day and a button, `circ.give_due_date`. The loan is then due at 23:59 of that day, as with the date chosen at the desk ([checkout](../circulation/checkout.md), item 33), and from there on everything reads it again: the return, the renewal, the patron record, the notices and the fines. It is no renewal: it spends none, charges nothing and changes nothing else of the loan.
    - **No day is suggested.** The page says where to find it: on the receipt, in the notices the patron got, or with the patron.
    - **A day before today**, or more than a year from today, is asked about before anything is written. The first makes the loan late at once, and its fine is charged for all the days since. The answer says which day is in doubt, puts that loan first, and its button sends the day again. Another day asks anew.
    - **Only what cannot be read.** A loan that has a due date, or is over, is refused with nothing written. So the same form sent twice, or two people at once, change it once.
    - **Who may.** The permission to choose the due date ([staff profiles](staff-profiles.md), item 41), checked by the page and by the writer. An account that only has the automatic tasks sees the loans and who gives them a date.
    - The History of the Item has who did it, when, and the day. The patron is not named there, as with the dates postponed on a closed day.
20. **Who may.** The pages and "Run now" need the permission **automatic tasks** ([staff profiles](staff-profiles.md), item 43k). Asking for a run is a command of its own (`tasks.run_now`), so the History of the task has who asked and when, and not what the server does every hour.

### The operation tasks

21. **The copies.** The operations worker makes the backup and the copy that leaves the computer, and keeps their history in the file that the server's panel shows ([scheduling and history](scheduler.md)). The page reads that same history, so the two never disagree, and `task_runs` has no line of them.
    - **Backup:** the last backup with all the data, whoever asked for it; the next one, which is the chosen time or the next try after a failure; and "Run now", which asks the same worker for the same backup. One job at a time: while the worker is busy the request is refused. Without chosen days the page says that a backup is made only when somebody asks, and the button stays.
    - **Copy outside the computer:** the last one sent, whatever the service. It has no button, because it follows the backup or its plan. When it is off, the page says what the library risks.
    - **What needs attention:** a last copy that failed; or a backup not done two hours after the last chosen time, which leaves room for the first retries. A copy being made is not late.
    - The worker keeps the latest 64 jobs, with no end time and no name. Who asked for a backup on this page is in the History of the task, as in item 20.
    - The page names no folder, address, account or file. The panel does, for whoever looks after the server.
21a. **Why the copy did not leave.** When the worker knows the cause, the page and the health of the system say it with the next step: the account or the password refused, the access refused (permissions, or a clock that is wrong), the account full, the connection, the folder not found, or a damaged part. Copies made by a plan of rclone give no cause, and keep the general text.
21b. **A backup made with the server off** (`elzevir backup now`) has no job. When the newest copy in the list of the installation is one of these, its day is the last backup.
22. **The search index** follows each change within seconds, so it has no runs and no button. The page says how many changes are still on their way, and it needs attention when the last try failed. The desk goes on working by barcode.
23. **Covers** is a task like the others. The covers found are what it handled, and the titles looked up without one are what it had to leave. A run fails when no source answered; one that stops at its number of requests is done, and the next goes on from there.
24. **The restore rehearsal.** A backup nobody ever opened is a hope. Once every 30 days, and whenever somebody asks, the server takes the last backup with all the data and does what a restore does up to the point of changing the library: it checks every file against its digest, checks the database whole, opens it with the version that runs, which brings an older one to this version, and counts its records, which are what it handled. Then it deletes what it opened.
    - It happens in a private folder beside the data, and the library's own data is never touched. The files of the repository are compared as they are read, and not written, so it takes the space of the database and not of everything.
    - It fails when the backup is damaged, is gone, does not open, or there is no room for it. The server tries again the next day, and not every hour, because it is long work. It is late two days after its 30.
    - It does not rebuild the search index, which a restore makes again, and it does not open the copy that left the computer.
24a. **The check of the database.** A damaged part of the database can stay unseen for months, until somebody needs the record that is there, and meanwhile every new backup has the damage in it. Once a day the server reads the database whole (`PRAGMA quick_check`), while the desk goes on working. It writes nothing and repairs nothing.
    - **Whole:** the run is done, and says so instead of counting records.
    - **Damaged:** the run is done and what it found needs attention until a later check finds the database whole, with what to do: delete no backup, and restore the last good one. The log has `database.damaged`.
    - **Not checked to its end**, because the server stopped or an hour was not enough: the run failed, which is not damage, and the next hour tries again.

### The reports on a schedule

25. **Looked at every minute.** `scheduled_reports` has its place in the list and its history like the others, with two differences. A look that finds no report whose time came leaves no line, so the history has the rounds that ran something. A quiet week is therefore no delay: only a failed round needs attention, and the first look that goes well after it is written and clears it. And there is no "Run now", since the last minute left nothing to run. Handled counts the reports that gave a result and the results that were delivered, and left out counts the reports that gave none and the results that did not go, each with its reason on the page of the report. A look also finds a result whose delivery is tried again.
26. **Each schedule.** Below the tasks, one row for each: the report, when it runs, its last run and how it ended, the next, and its account. The page of a report stays the only place where a schedule is made or changed, and its own maker gets there from here. The name of the report and of the schedule show only to an account that may open that report; another learns that the schedule exists, when it runs, and whose it is. No answer of a schedule is shown.

## 2. Origin in Koha

- `debian/koha-common.cron.daily` and `misc/cronjobs/`: each task is a script the system runs. Koha keeps no record of whether they ran; the administrator reads the cron mail on the server.
- `admin/background_jobs.pl` and `Koha::BackgroundJob`: the list of the jobs a screen asked for, with status, progress, who asked and when. It does not list the scripts above.
- `misc/cronjobs/cleanup_database.pl` (`--jobs-days`, `--jobs-type`): how long finished jobs stay.

Elzevir shows both kinds in one place. Nothing comes in the switch: Koha's jobs are about Koha's index and batches.

## 3. Parity

Not a parity area: each task keeps the rule of its own specification, and its parity is proven there. Evidence for this item: `crates/elzevir-store/tests/task_runs.rs` (begin and finish, once a day, failure and retry, interruption, the claim of the day without a line, deletion after 90 days, two runs of the same task), `crates/elzevir/src/task_runs.rs` (a task that is already done today does not run its work), and `crates/elzevir/tests/notice_center.rs` (a started server records each task, closes the run a stopped server left, and a restart repeats none of the day). For the screen: `crates/elzevir/tests/tasks_page.rs` runs the fines and the overdue notices of a late loan again, alone and from eight requests at once, and finds the same amount owed and the same notice; it also covers the refusals, the pending count, the History and the permission. The rule of what is late, and the next time, are unit tests of `elzevir_app::tasks`. Item 6a: one unreadable record among three, in the tests of each run (`checkout_unreadable`, `auto_renewal`, `notices`, `due_notices`, `hold_reminders`, in `crates/elzevir-store/tests/`), and on the page and in the log in `tasks_page.rs`. Item 19a: `checkout_unreadable/given.rs` in `crates/elzevir-store/tests/`, and through the running server in `tasks_page.rs`.

## 4. Edge cases

1. The server is on for three days without a stop: each daily task has one line a day, and each hourly task one line an hour.
2. The server stops after the overdue notices were queued and before the end was recorded: the run is `interrupted`, and the day's notices are not queued again.
3. The server stops before the work was committed: the run is `interrupted`, and the task runs again as soon as the server is back.
4. The computer's clock was a day ahead and was corrected: a day is compared by equality, as before.
5. The first start after the update: the history is empty. A daily task already done on that day does not run again, and the notice center still says the day.
6. The disk is full and the end cannot be written: the log says so, and the open run becomes `interrupted` the next time the task begins.
7. Somebody asks for a run and the server stops in the middle: the run is `interrupted`, with who asked, and the task runs again under item 8.
8. The server was off for a week: for an hour after it starts nothing is late, and by then each task was tried.
9. The panel starts a backup and, at the same moment, somebody uses "Run now": the second is refused, because the worker is busy.
10. A library whose server stops in the middle of every backup: from the day after the first chosen time that passed, the backup needs attention, although no backup was ever made.
11. One of 300 late loans has a due date that is no date: 299 are charged, and the page says that one was left. Once the date is given on the page (item 19a), the next hour charges it for all its days and the mark goes away.
12. The history of the copies cannot be read: the page answers that it is not available, and the tasks go on running.
