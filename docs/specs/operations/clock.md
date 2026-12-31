# The date of the computer and the time zone of the library (v0)

> Status: v0, from the operation audit of 2026-12 (findings O-4 and O-5). Based on: [the tasks the system runs by itself](tasks.md), [the health of the system](system-health.md), [account](../circulation/account.md), [notices](../circulation/notices.md), [LGPD](../circulation/lgpd.md). Based on Koha 26.05.06, which has no such rule: `misc/cronjobs/fines.pl` and the other cron jobs follow the server's clock, whatever it says.

Due dates, fines, notices and deletions follow the clock of the computer. An old computer whose battery ran out starts in 2009, and a slip of the hand sets 2036. In the audit, a server that spent a few seconds in 2036 charged six loans R$ 19,698.00 and erased the names of 34 patrons, and setting the date right undid nothing.

## 1. The date in doubt

1. **What it is compared with.** The last moment a server was seen working: the start of its last task, or the last time the date was settled. The tasks leave a line in the audit log every hour. In a library whose server never ran a task it is the last change recorded. A library with nothing recorded has nothing to compare, and its date is trusted.
2. **When it is in doubt.** The clock is more than 24 hours before that moment, or more than 90 days after it. A correction of minutes or hours is no doubt, nor are a school's long holidays with the server off.
3. **When it is looked at.** When the server starts, before any task; every minute; and before each task and each round of the sender. The first look that finds it in doubt holds the date, with a line of its own in the audit log (`tasks.clock_held`) and in the server's log.
4. **What waits.** Every automatic task of [tasks](tasks.md) but the covers, the backup, the copy that leaves the computer and the restore rehearsal; and the sending of the notices already in the queue. The wait of a notice for a refusal of the mail server does not run out meanwhile, because nobody looks at it. "Run now" is refused, and says why.
5. **The desk works.** Checkouts, check-ins, renewals and holds go on, with the date the computer says. No fine is charged or grows, and nobody is suspended, at a check-in or a renewal too. Whoever has to charge does it by hand.
6. **Who is told.** Every staff page shows, under the header, what the computer says, the last moment recorded, and what waits. Who has the permission **automatic tasks** gets the way to confirm; the others are told to tell whoever looks after the system.
7. **Confirming.** The page of the [system's health](system-health.md) shows the same, and the open loans made or renewed since the date was held (the first 50, by due date, with the total), because they are due by the wrong clock. The button "The date is right" lets everything go on at once. It needs the permission **automatic tasks**.
8. **It came right by itself.** A computer that starts in 2009 gets the right time from the network a minute later. If nobody worked meanwhile (nothing written by an account but signing in, nothing of circulation by a terminal or the OPAC), the date is trusted again without a question. If somebody did, it goes on held, and the page says that the date was set right: the loans of item 7 have to be looked at first.
9. **Kept in the audit log.** There is no table and no migration. The last of `tasks.clock_held`, `tasks.clock_came_right` and `tasks.clock_confirmed` says how it is, so a server started again in the same wrong date goes on held. An older version ignores the three.
10. **History.** Who confirmed the date, and when, is in the History of the task of the fines.

## 2. The time zone

11. **The installation asks.** `elzevir init` on a terminal asks the time zone beside the password, offers the computer's, and writes the answer in `[library] time_zone`. `--time-zone` answers beforehand, and `install.sh` takes it too. After three answers that name no zone the library is created without one. The setup screens go to the panel, whose next step is the time zone when the computer has none.
12. **A computer with no place.** A rented server is almost always in UTC: in Brasília the library's day ends at nine in the evening, and who returns at half past nine, on the due date, pays a day of fine. When nobody chose a zone and the computer is in UTC, `init` says so at its end when it did not ask, and the health of the system needs attention until the zone is chosen in the panel and the server starts again.
13. **Always shown.** The row of the computer's clock, in the health of the system, always says what the clock says and which zone the library's days follow, chosen or the computer's.

## 3. Out of scope

- Correcting the due dates by itself: only a person knows on which day the loan was made. Checking in and lending again, before confirming, charges nothing (item 5).
- What was charged before this rule: it is corrected in each account.
- Commands of the console that write (`elzevir import`) do not look at the clock; the server does when it starts.

## 4. Edge cases

1. **A backup more than 90 days old, restored.** The date is held, and one press goes on. The library sees it before the overdue notices of all those days leave.
2. **The clock jumps while the server runs.** Found within a minute, or before the next task.
3. **The hold cannot be recorded** (a full disk): it holds in memory, and the next look records it.
4. **Two people confirm at once.** The second finds nothing held, and sees the page as the first.

## 5. Evidence

Not a parity area: DEV-0102. `crates/elzevir-domain/src/clock.rs` (the limits), `crates/elzevir/src/clock_watch.rs` (held, came right, confirmed), `crates/elzevir-store/tests/backdated_returns.rs` (the desk charges and suspends nobody meanwhile, and charges as before afterwards), `crates/elzevir/tests/wrong_date.rs` (a running server in the past and in the future, started twice; and after 80 days off), `crates/elzevir/src/init.rs` (the question).
