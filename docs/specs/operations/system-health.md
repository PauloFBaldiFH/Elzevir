# The health of the system, on a staff page (v0)

> Status: v0, item `W4-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in three parts: the reading and the page (items 1 to 13; item 12a from the audit of rules, CFG-6), the changes refused because the write queue was full and the desk without the search index, and the counts in Administration with the restore rehearsal. Based on: [the tasks the system runs by itself](tasks.md), [local health](local-health.md), [diagnostics](diagnostics.md), [notices](../circulation/notices.md) (items 41 to 48).

The server's panel tells whoever looks after the computer how it is. The person who answers for the library has no access to it, and still has to know whether the notices go out, whether there is a backup, and whether the search is complete.

## 1. Behavior

### The page

1. **System health** (`/equipe/admin/saude`, in Administration, Operation). One row per part of the system: what it is for, how it is now, and, only when something is wrong, what is wrong and what to do. At the top, how many parts need attention, or that none does.
2. **It only reads.** The page measures nothing twice: each row reads what the system already records, at the moment the page opens. It has no button and keeps nothing.
3. **What it never shows:** a folder, an address, an account, a patron, a record (only the number of one that cannot be read, item 8a), or the text of an error. The details are in the server's log and panel.
4. **A part that cannot be read** says so and needs attention. The other rows still show.
5. **Who may.** The permission **automatic tasks** ([staff profiles](staff-profiles.md), item 43k), because it is the same subject: what the server does by itself. No new permission.

### The parts

6. **Automatic tasks:** how many there are, and how many need attention by the rule of the tasks (tasks, items 19 and 21, without the two copies, the rehearsal and the check of the database, which have their rows below). It links to their page.
7. **Backup:** when the last backup with all the data was made, and when the last copy left the computer. It needs attention when the tasks say so for either (tasks, item 21), when no backup was ever made, and when no copy leaves the computer, because a computer that breaks takes the backup with it. It also shows the last restore rehearsal (tasks, item 24), and needs attention when that failed, is late, or was never made though there is a backup. Once there is a backup, it says that the files are not encrypted and hold the name, the ID number and the debts of every patron (audit of rules, question 18): the archive is plain Zstandard ([backup](backup.md)), and no screen of the staff said so.
7a. **The backup on the staff home.** The Administration card of the home says **Last backup N days ago** when the last backup with all the data is more than two days old, and **No backup was ever made** when there is none. It shows for whoever may open this page, and leads to it. A library that chose the days of its backup sees it only once one of those days failed or was missed, so a weekly backup does not become a daily reminder; the days are of the copy on the computer, since the copy that leaves it has its own row here.
7b. **Database:** whether the daily check found it whole, and when (tasks, item 24a). It needs attention when damage was found, and when the check is late or did not get to its end.
8. **Changes on their way to the search:** how many changes the search does not have yet, and since when the oldest waits. It needs attention when the last try failed, or when the oldest waits for more than ten minutes.
8a. **Records that cannot be read** ([search](../catalog/search.md), item 11c): how many, and the numbers of the first ten. It needs attention while there is any, and says that the others are not affected.
8b. **Records the harvest leaves out** ([OAI-PMH](../opac/oai-pmh.md), item 18): how many, and the numbers of the first ten, in a row of its own that shows only while there is any. It says that nobody is told they were deleted. The server keeps up to 1,000 in memory as harvests meet them, and tries each again when the page opens: one that can be written now, was hidden or was deleted leaves the row. Started again, it learns them at the next harvest; the log has them all.
9. **What the search holds:** for each index (records, Works with no Instance, authorities, subscriptions, acquisitions, and pages of the portal), how many documents it holds against how many the database has. They are counted, not read. While changes are on their way the two may differ, and the row says that it is being brought up to date. What the search leaves out on purpose is not counted in the database either, such as an uncontrolled term (MARC 653), which is no authority. With nothing on its way, a difference needs attention, and the row says how the index is made again: stop the server, delete only the folder `index` of the data folder, and start it. A difference that is only the records of item 8a is told there.
9a. **An index made again** when this server started ([search](../catalog/search.md), items 11a and 11b): which one and why. It needs no attention, because it is done; after a power cut it asks to see whether what was recorded in the last seconds is there. The line is gone at the next start.
10. **Notices**, one row per channel: e-mail, phone, and paper. How many went out, failed, and wait, over the last seven days.
    - A channel the library did not set up says so, and is no failure.
    - E-mail and phone need attention when a notice has waited for more than two hours, which leaves room for several tries, or when the last three they tried all failed for a reason that is not the patron's own address. One wrong number is not a broken channel. A notice its mailbox refuses for now ([notices](../circulation/notices.md), item 21b) is not counted as late once another went out after that refusal.
    - Paper never needs attention: it waits for a person to print it.
    - It links to the notice center for whoever may open it.
10a. **A channel without its secret** ([notices](../circulation/notices.md), item 18f) needs attention at once, before any notice waits. The row says that the channel is stopped, that no notice is lost, and which key of `elzevir.toml` names the variable to set. It never shows what is written in that key.
10b. **A password or a key that is not accepted any more** needs attention as soon as the sender finds it, while it says so. The row says that the notices wait and none is lost, and to change the password or the key. The server keeps it in memory: started again, it learns it at the first delivery.
11. **Disk:** the free space where the data is, and the size of the database. It needs attention with less than 1 GB free, or less than twice the size of the database, which is what a backup may need while it is made. It also says while what was deleted by an older version is still in the file of the database ([deleted data](deleted-data.md), item 5), which is no failure.
12. **The computer's clock:** what it says and the time zone the library's days follow. It needs attention when the last change recorded is more than five minutes ahead of now, when its date is in doubt, and when nobody chose a zone on a computer in UTC ([the date and the time zone](clock.md), items 6, 7 and 12). Due dates, fines and notices follow this clock. While the date is in doubt the page has, below the table, what to look at and the button that confirms it.
12a. **Names in the server's file.** Three keys of `elzevir.toml` write a name that the library changes on a screen: `self_registration_category` and `self_registration_branches` of `[opac]`, and `excluded_categories` of `[suggestions]`. When no category or branch has the name, only what that key does stops, never the server, and this row says which name, what stopped, and where to choose it instead. The row shows only then, and only while the library uses what the key is for; the names of self-registration do not count while a category is marked for it, because the mark stands over the file. It is read each time the page opens, so a change of name shows before the next start. The screens of patron categories and of branches say, beside the row, that the file has its name. Koha keeps codes in these preferences, which a change of name does not touch. An `[opac] address` that no link can use shows in the same row (CFG-9): the server goes on, and what needs the address is not offered.
12b. **Keys of other systems** ([staff API](staff-api.md), item 6): how many keys of enabled accounts end within a month, so that the other system does not stop by surprise. It links to the accounts for whoever may open them. The row shows only then.
12c. **Certificates.** A small Linux can come without the package of certificates that says which secure sites to trust. The server starts all the same and the library works; only what uses a site with `https` stops: the copy in the cloud, covers, sources of records, notices by Telegram or WhatsApp and AI. This row says so and which package to install (`ca-certificates`). It shows only then, as it was when the server started. The terminal and the log (`connections.no_certificates`) say it too.
12d. **The History.** Its lines have numbers in sequence and nothing in Elzevir deletes one, so a number that is missing below the last means a change made to the database from outside. The row says how many are missing. It shows only then, and counts once an hour. It does not see a line that was changed, nor the last ones deleted.
13. **Version:** the version that runs, and since when this server has been on, and whether the data folder has no `elzevir.toml`, which is no failure but is how a file that was renamed or deleted is noticed. Whether there is a newer one is asked in the server's panel, because the server contacts nobody by itself.

### When the system cannot keep up

14. **What was refused is counted.** Every change waits its turn in one queue. When it is full, the next change is refused at once, instead of leaving the operator waiting or being lost in silence. Each refusal is counted by day, for 90 days, without saying who or what. The count is written with the next changes, and until then the page adds what is still in memory.
15. **Recording what is done**, a row of the page: how many changes were refused in the last seven days, when the last one was, and the most that waited at once since the server started. It needs attention for a day after a refusal.
16. **Whoever was refused is told.** A request that the system did not finish answers 503 with a page, or a line on the screen that was open, in the staff interface and in the OPAC: it is busy, see whether it was recorded, try again. When the cause that was noted is one that trying again does not solve, it says that something went wrong inside the system instead of saying that it is busy. When that cause is a full disk, the staff reads that the disk of the server is full and that nothing can be recorded until someone frees space; a visitor of the OPAC is not told about the server. In both cases it says the code of that failure in the server log ([operational logs](operational-logs.md), items 9 and 10), for whoever looks after the server. It does not claim that nothing was recorded, because the same answer covers a change whose end nobody saw. The answer has `Retry-After`. A program, which does not ask for HTML, keeps getting the bare status.
17. **The desk without the search.** Lending, returning and renewing by barcode read the database alone. With the index gone, the desk goes on as before.

### In Administration

18. **Pending.** Administration counts the parts that need attention, without the automatic tasks, which have a line of their own. It opens the page. The line goes away when nothing needs attention.

## 2. Origin in Koha

- `about.pl`: versions, modules and a list of configuration problems, for whoever installed it. It says nothing of the notices, the copies, the disk, or how far behind the index is.
- `misc/maintenance/search_for_data_inconsistencies.pl` and `koha-elasticsearch`: run on the server, by hand.

Nothing comes in the switch.

## 3. Parity

Not a parity area. Evidence: `crates/elzevir-app/src/system_health.rs` (the rule of each part, with the clock as a parameter), `crates/elzevir-store/tests/system_health.rs` (the counts against the database, and a queue filled on purpose: what it shows as refused is exactly what was not recorded), `crates/elzevir/tests/health_page.rs` (the page of a running server, and the desk with the index deleted).

## 4. Edge cases

1. A new installation: no backup yet, and no copy leaves the computer. Both need attention, and each says where to turn it on.
2. The index was deleted, is damaged, or is of an older version: it is filled again from the changes recorded, and the page shows it going down. The desk goes on working by barcode.
3. The disk is full in the middle of the day: the free space is zero, and the row says so.
4. The server was off yesterday: the tasks have an hour to catch up (tasks, item 19).
5. A record in the bin is in no index and in no count.
6. A channel was turned off with notices waiting: it is not set up, and says how many wait.
7. The size of the disk cannot be read: that row says so.
7a. A backup restored on another computer, without the password of the mail server: the server starts, the row of the notices says that e-mail is stopped, and with the variable set the next start sends what waited.

8. The server stops with refusals not yet written down: a full queue still has changes to record, and the count goes with them.

## 5. Open questions

None.
