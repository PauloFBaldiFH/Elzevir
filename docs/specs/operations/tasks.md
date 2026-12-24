# The tasks the system runs by itself (v0)

> Status: v0, item `W4-06` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in three parts: the registry and the history of the runs (this part, items 1 to 13), the screen with "Run now", and the operation tasks (backups, covers and index) on the same screen. Based on: [notices](../circulation/notices.md) (item 48), [scheduling and history](scheduler.md), [account](../circulation/account.md) (items 14 and 20), [LGPD](../circulation/lgpd.md) (item 15). Based on Koha 26.05.06.

Fines, notices, automatic renewals, retention and other work run while nobody asks for them. The library has to be able to say what ran, when, and with what result, without opening the server.

## 1. Behavior

### The registry

1. **One registry.** `elzevir_app::tasks::Task` names every task the server runs by itself on the library's data. The run modules, the notice center and the task screen read it. A new task is added there and nowhere else.
2. **The tasks.** Each has a stable name, which the history stores, and a cadence.

   | Name | What it does | Cadence | Off when |
   |---|---|---|---|
   | `fines` | Fines of overdue loans ([account](../circulation/account.md), item 14) | hourly | never |
   | `expired_holds` | Cancels holds past their last day to pick up ([holds](../circulation/holds.md), item 18) | hourly | the library did not choose it |
   | `suspended_holds` | Resumes suspended holds whose day came (holds) | hourly | never |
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
   | `unused_images` | Images no text mentions ([news and pages](../interface/news-and-pages.md), item 19) | hourly | never |
   | `bin_purge` | The bin past its period ([record bin](../catalog/record-bin.md), item 56) | daily | the library did not choose it |
   | `import_batches` | Staged import batches past their retention ([import recipe](../catalog/import-recipe.md)) | daily | never |

3. **The rules do not change.** A task runs the same command as before, in the same order, with the same clock and time zone as parameters. This item only records it.
4. **What is not here.** The sending of notices that already wait is continuous, and the [notice center](../circulation/notices.md) shows it. Backups, covers and the index come in the third part.

### The history

5. **One line per run.** `task_runs` keeps the task, the day in the library's time zone, the start, the end, the outcome (`done`, `failed` or `interrupted`), how many records it handled, how many it left out, and which staff account asked for it (none when the server did it by itself). It names no patron and no record.
6. **Handled and left out.** Handled counts what the task changed or queued: fines whose amount changed, loans renewed, notices queued, accounts closed. Left out counts what it looked at and had to leave: a loan it could not renew, a patron who still owes and cannot be anonymized, a subscription that could not be marked, an import batch in use. A run with nothing to do is done, with zero.
7. **Begin and finish.** A run is written when it begins (`tasks.begin`) and again when it ends (`tasks.finish`), so a run cut in the middle leaves a trace.
8. **Once a day.** A daily task that was already done on the day does not begin again (`TaskRefusal::DoneToday`), and the refusal writes nothing. "Done" is what the task itself recorded in `daily_runs`, in the transaction of its work, or a run of the day that ended well. `daily_runs` stays because it is what keeps a notice from going out twice even when the server stops between the work and the end of the run; the history alone could not promise it.
9. **Failure.** A failed run of a daily task does not count as done: the server tries again the next hour, and each try is a line.
10. **Interruption.** When the server starts, and when a task begins, a run still open is one that a stopped server left: it becomes `interrupted`, with the moment it was found as its end. If the work had been committed, item 8 still holds.
11. **A task that is off** does not begin and leaves no line: it is not late.
12. **How long.** When a run ends, the runs of the same task more than 90 days before its day are deleted. The latest run of a task is always kept. Koha: `cleanup_database.pl --jobs-days`, one day by default and only for the index jobs; a longer period lets the library see a month back.
13. **The notice center** ([notices](../circulation/notices.md), item 48) reads the day of the last run of the fines and of the expired holds from the history, not from the audit log.

## 2. Origin in Koha

- `debian/koha-common.cron.daily` and `misc/cronjobs/`: each task is a script the system runs. Koha keeps no record of whether they ran; the administrator reads the cron mail on the server.
- `admin/background_jobs.pl` and `Koha::BackgroundJob`: the list of the jobs a screen asked for, with status, progress, who asked and when. It does not list the scripts above.
- `misc/cronjobs/cleanup_database.pl` (`--jobs-days`, `--jobs-type`): how long finished jobs stay.

Elzevir shows both kinds in one place. Nothing comes in the switch: Koha's jobs are about Koha's index and batches.

## 3. Parity

Not a parity area: each task keeps the rule of its own specification, and its parity is proven there. Evidence for this item: `crates/elzevir-store/tests/task_runs.rs` (begin and finish, once a day, failure and retry, interruption, the claim of the day without a line, deletion after 90 days, two runs of the same task), `crates/elzevir/src/task_runs.rs` (a task that is already done today does not run its work), and `crates/elzevir/tests/notice_center.rs` (a started server records each task, closes the run a stopped server left, and a restart repeats none of the day).

## 4. Edge cases

1. The server is on for three days without a stop: each daily task has one line a day, and each hourly task one line an hour.
2. The server stops after the overdue notices were queued and before the end was recorded: the run is `interrupted`, and the day's notices are not queued again.
3. The server stops before the work was committed: the run is `interrupted`, and the task runs again as soon as the server is back.
4. The computer's clock was a day ahead and was corrected: a day is compared by equality, as before.
5. The first start after the update: the history is empty. A daily task already done on that day does not run again, and the notice center still says the day.
6. The disk is full and the end cannot be written: the log says so, and the open run becomes `interrupted` the next time the task begins.
