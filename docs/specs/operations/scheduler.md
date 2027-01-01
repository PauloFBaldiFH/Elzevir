# Scheduling and history — A6/P10

The server keeps one operations worker per institution, separate from the UI.
An accepted request gets an identifier before disk work and only one job can
be active. History holds up to 64 results without private messages. Process
interruptions are recorded as failures and never as successes. On server
shutdown, the worker finishes the current safe point before releasing the
lock and the database. Closing the UI leaves the work running.

`operations.toml` is a typed file limited to 64 KiB and written atomically.
Without the file nothing is scheduled. Local policy sets retention from 1 to 365
copies and a daily time in an explicit IANA time zone (UTC when the file
names none; the panel's form starts with the library's zone).
Due-time calculation takes the clock and time zone as inputs. There is one
run per calendar date, including after a restart. Daylight saving changes
do not duplicate a run. The UI lists the policy, jobs, artifacts, and
results of the same server.

**A new library.** A library made by `elzevir init`, by the setup screens or
from a backup of the database alone starts with a daily backup at 20:00, in the
time zone chosen when it was created or else the computer's, and seven copies.
It asks nothing: a small library without a technician is the one that most needs
it and the one that would not look for it (Paulo, 2026-12-31). One made after 20:00 starts on the next day. A
library that already exists is never changed by an update, and a full backup
brings its own schedule. `elzevir operations policy --disable-daily` and the panel
turn it off or change it, as any other schedule.

**Days of the week.** `days` in `[daily]` names the days of the run, from
`monday` to `sunday`, in any order. Without it the schedule runs every day,
and the file is then written without the key, so an earlier version still
reads it. An empty list, a repeated day and an unknown word are refused and
the previous file stays. Pausing is the absence of `[daily]`, never a list
without days. Cloud plans have the same field.

**Missed runs.** Small libraries turn the computer off when they close, often
before the time of the backup. The latest scheduled date without a claim is
therefore due as soon as the server runs again, even on a later day. Only one
run is made, however many were missed, and it takes the date of the latest
one. The run of the current day keeps its own time. A new, changed or resumed
schedule starts on the current day and makes up for nothing earlier. A
schedule written by hand, or by a version without this rule, records its start
the first time the worker reads it. Cloud plans follow the same rule.

**Failed runs.** A local backup that failed or was interrupted is tried again 10
minutes, 1 hour and 4 hours after the attempt before it. After the fourth
failure the server waits for the next scheduled date. Any copy with all the
data made since the scheduled time ends the attempts, also one that a person
asked for, and a later scheduled time starts over. The attempts are read from
the job history, so they survive a restart and the file keeps its format.

The daily copy to the authorized folder follows the same waits, for the latest
backup only and while its local file and the folder's authorization remain. A
refused account, a different file under the same name, damaged contents and the
size limit are not tried again: they need a person. An upload in parts goes on
from the parts already there. Cloud plans that use rclone are not tried again.

While the backup has not succeeded, Home and the backup center say so, and Home
adds the reason when the disk lacks room for the copy and the time of the next
attempt. Without further attempts it asks for a backup now.

**A worker that goes on.** A full disk that refuses the history file, or an
`operations.toml` damaged while the server runs, no longer ends the worker. It
logs `operations.round_failed` once, keeps the results in memory and writes them
when it can. While the policy cannot be read nothing is scheduled and no old
copy is removed. A server still refuses to start with a damaged policy.

**A clock that was wrong.** A date claimed more than two days ahead of the
present comes from a wrong clock. The schedule then starts again on the current
day instead of waiting for that date.

There is no hourly schedule. The retention limit counts copies, so a schedule
with fewer days keeps a longer period with the same number. While the library
has no record and no patron, the local retention removes nothing: an empty
library next to older backups is a sign that its database was lost
([startup](startup.md), "A folder that lost its database").

Schedules shows the chosen days and the next eligible local time in the
configured zone, and Home shows that next time. If a run is due but unclaimed,
the panel says it is overdue and starts now. A recorded date counts even after failure, interruption, restart or
a small clock reversal. A skipped wall time becomes eligible at the first valid
minute after the gap. The estimate does not promise an exact start time.
Missing or inconsistent evidence suppresses the estimate.

The last local request is the most recently accepted local backup in the
worker history, including manual requests. Display its time and actual
state independently of later verification, cloud or WebDAV jobs. When the
service observation expires, hide both the estimate and the last request.

Retention considers only names generated by Elzevir for completed, regular
backup files without links. It never removes unknown files or the newest
copy. A cleanup failure leaves the published artifact valid.

Shutdown allows twenty seconds to complete the current job. After that,
SQLite copying, verification, packaging, and cloud processes cooperate with
cancellation. A partial artifact is never published as complete. Subprocesses
are stopped and reaped before the database is released. An interrupted job
is distinct from a configuration failure and from a completed copy.

For a failed or interrupted cloud plan, the latest attempt also indicates when
the local archive for that exact request is still present. This observation
uses the managed file listing and makes no claim about remote delivery.

An institution may opt in to sending its daily local backup to its authorized
WebDAV folder with `storage configure --copy-daily-backups`. Configuring the
folder without this option authorizes manual copies only. A due local schedule
records a separate upload request for the exact archive and destination. The
worker rechecks authorization and uses the manual OpenDAL size limit and digest
receipt. A failed upload leaves the local backup result intact.

In the form each day is a mark. It answers to a click and to the keys 1
(Monday) to 7 (Sunday), and the last marked day cannot be cleared. On the
command line, `operations policy` and `cloud plan` accept
`--days monday,wednesday,friday`.

Schedules and the [Cloud page](cloud.md#the-cloud-page) let an operator enable or pause the daily copy for an
already authorized folder. Confirmation shows the account and folder. Changes
to the destination or its daily setting invalidate an open review. Pausing
leaves local scheduling and manual copies available.

**On the staff's page.** Automatic tasks ([tasks](tasks.md), item 21) shows the
last and the next backup to whoever has the permission, from this same history,
and may ask for one. It names no folder, address or file.
