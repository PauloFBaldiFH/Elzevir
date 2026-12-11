# Late issues and claims

> Status: task 10.4 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536). Part b, the late run, is specified here; part c, the claims, adds its own section when it starts. The vendor registry of part a is in [vendors](../acquisitions/vendors.md). Koha 26.05.05: `misc/cronjobs/serialsUpdate.pl` (run with `-c` by the package's `cron.daily`), `C4::Serials::ModSerialStatus`, `debian/koha-common.cron.daily`.
>
> Delivered in parts: 10.4b1 the run in the writer and the server (items 1 to 8), 10.4b2 the proof on the oracle (item 9).

An expected issue that has not come by its date, plus the subscription's grace period, is **late**. Koha's packaged server runs `serialsUpdate.pl -c` every day, which marks such issues late; staff then claim them from the vendor (part c). Elzevir's server runs the same rule once a day, with no system scheduler to set up.

## 1. The late run (10.4b)

1. **Which issues.** The run marks late every expected issue ([receiving](receiving.md), item 2) that:
   1. belongs to a subscription that is not closed (task 10.6);
   2. whose frequency predicts dates, so an irregular frequency is never run;
   3. has a published date;
   4. has a planned date that, plus the subscription's grace period in days ([subscriptions](subscriptions.md), item 1.8), is today or earlier, in the library's time zone.

   Koha's query asks the same (`status = 1`, the frequency's `unit` not empty, `closed = 0`, `publisheddate` not empty), and compares the planned date plus the grace period with `NOW()`. MySQL turns that date into its midnight, so the day itself counts once it has begun. A subscription past its end date is still run, as in Koha, which does not look at the end date.
2. **What marking does.** Marking an issue late is the change of [receiving](receiving.md), items 7 to 9, with the state late and everything else kept: the number, the dates, the "published on" text and the note. The issue's number leaves the missing list (item 9.2). Since the issue was the expected one, the next expected issue is created as item 8 there says: dated after the late issue's published date, numbered one step on from where the counters stand, with the late issue's note when the library carries notes over (`[serials] carry_notes`, item 20 there).
3. **Once a day.** The server tries the run ten minutes after it starts and then every hour. Only the first run of a day, in the library's time zone, marks issues, and later runs that day do nothing, as Koha runs its job once a day. The wait at the start, as for the lookup of covers, keeps a server opened for a moment, such as in a test, from changing issues. The run reads the issues to mark once, at its start. So an issue that it creates and that is already late, as when a subscription has been left alone for weeks, is marked by the next day's run, as Koha's job, which also reads its list once, would do. A subscription moves on at most one issue a day.
4. **Each subscription on its own.** The writer checks each issue again when it marks it. An issue that staff received or changed since the run read it is left alone. If marking one subscription's issue fails, that subscription is left as it was and counted as failed, and the others are still marked. A failed subscription is tried again the next day.
5. **No setting.** The run is always on, as Koha's package runs its job every day. Koha's `--note` and `--no-note` options have no counterpart (item 6).
6. **Differences from Koha**, chosen so that the run never loses what staff wrote:
   1. Koha writes "Automatically set to late" over the issue's note, and with `PreserveSerialNotes` on also copies that text into the next issue. Elzevir keeps the issue's note and writes no fixed text into the data; the log and the audit entry say that the run marked the issue (item 7).
   2. Koha's script hands `ModSerialStatus` no "published on" text, which erases the issue's text. Elzevir keeps it.
   3. Koha compares dates on the database server's clock, Elzevir in the library's time zone, as every date of its circulation.
7. **What it leaves behind.** Each run writes one entry in the audit log with its day (`serial_issues.mark_late`), without the language packs of item 8 and without patron data; the issues it marked show their new state in the list of issues. The server log records each day how many issues were marked and which subscriptions failed, by number, and that the run failed when the writer could not run it, in which case the next hourly run tries again.

## 2. In the server (10.4b1) and on the oracle (10.4b2)

8. **The server.** The run gives the writer what it needs to read the numbers of issues whose number staff never typed: the day, month and season names and the factory patterns' formulas in each language of the subscriptions, from the language packs. The writer has none, as for "generate next" ([receiving](receiving.md), item 16).
9. **The proof.** A script in `tools/koha-parity/` creates fictional subscriptions on the oracle with Koha's own code, inside a transaction that it rolls back at the end. It runs Koha's `serialsUpdate.pl -c` inside the same transaction and records every issue before and after. The scenarios are: an issue on its last day of grace, an issue one day past it, an issue within its grace, an irregular frequency, a closed subscription, an issue without a published date, an ended subscription, and a late issue whose next issue is late too. For the same day, Elzevir's run marks the same issues and creates the same next issues, apart from the notes and texts of item 6. The recording is `crates/elzevir-store/tests/data/koha-late-issues-oracle.tsv` (made on 2026-12-11 with `tools/koha-parity/serials_late.pl`, `PreserveSerialNotes` on), replayed by `serial_late_oracle.rs`. Koha marked the two issues on or past their last day of grace, the ended subscription's and the oldest one's, and made each a next issue one month on; it left the issue within its grace, the irregular, closed and unpublished ones alone, and did not mark in the same run the next issue that was already late.

## 3. Out of scope

- Claims, the late and missing list by vendor and the claiming permission (part c).
- The issues of a subscription shown with their lateness in the OPAC (task 10.5).

## 4. Tests

1. An expected issue whose planned date plus grace is today is marked late; one day before, it is not; an issue without a published date, an irregular frequency and a closed subscription are never marked; an ended subscription is.
2. Marking keeps the number, dates, "published on" text and note; the next expected issue comes after the published date, takes the note only when notes are carried, and the number leaves the missing list.
3. A second run the same day marks nothing, even when the first created a next issue that is already late; the next day's run marks it.
4. An issue changed since the run read it is left alone; a subscription whose marking fails is counted and the others are marked.
5. The audit entry keeps the day and not the language packs.
6. On the oracle (10.4b2): the issues Koha's job marks are the ones Elzevir marks, with the same next issues.
