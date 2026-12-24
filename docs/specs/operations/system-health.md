# The health of the system, on a staff page (v0)

> Status: v0, item `W4-05` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in three parts: the reading and the page (items 1 to 13), the changes refused because the write queue was full and the desk without the search index, and the counts in Administration with the restore rehearsal. Based on: [the tasks the system runs by itself](tasks.md), [local health](local-health.md), [diagnostics](diagnostics.md), [notices](../circulation/notices.md) (items 41 to 48).

The server's panel tells whoever looks after the computer how it is. The person who answers for the library has no access to it, and still has to know whether the notices go out, whether there is a backup, and whether the search is complete.

## 1. Behavior

### The page

1. **System health** (`/equipe/admin/saude`, in Administration, Operation). One row per part of the system: what it is for, how it is now, and, only when something is wrong, what is wrong and what to do. At the top, how many parts need attention, or that none does.
2. **It only reads.** The page measures nothing twice: each row reads what the system already records, at the moment the page opens. It has no button and keeps nothing.
3. **What it never shows:** a folder, an address, an account, a patron, a record, or the text of an error. The details are in the server's log and panel.
4. **A part that cannot be read** says so and needs attention. The other rows still show.
5. **Who may.** The permission **automatic tasks** ([staff profiles](staff-profiles.md), item 43k), because it is the same subject: what the server does by itself. No new permission.

### The parts

6. **Automatic tasks:** how many there are, and how many need attention by the rule of the tasks (tasks, items 19 and 21, without the two copies). It links to their page.
7. **Backup:** when the last backup with all the data was made, and when the last copy left the computer. It needs attention when the tasks say so for either (tasks, item 21), when no backup was ever made, and when no copy leaves the computer, because a computer that breaks takes the backup with it.
8. **Changes on their way to the search:** how many changes the search does not have yet, and since when the oldest waits. It needs attention when the last try failed, or when the oldest waits for more than ten minutes.
9. **What the search holds:** for each index (records, Works with no Instance, authorities, subscriptions, acquisitions, and pages of the portal), how many documents it holds against how many the database has. They are counted, not read. While changes are on their way the two may differ, and the row says that it is being brought up to date. With nothing on its way, a difference needs attention: the index has to be made again, by whoever looks after the server.
10. **Notices**, one row per channel: e-mail, phone, and paper. How many went out, failed, and wait, over the last seven days.
    - A channel the library did not set up says so, and is no failure.
    - E-mail and phone need attention when a notice has waited for more than two hours, which leaves room for several tries, or when the last three they tried all failed for a reason that is not the patron's own address. One wrong number is not a broken channel.
    - Paper never needs attention: it waits for a person to print it.
    - It links to the notice center for whoever may open it.
11. **Disk:** the free space where the data is, and the size of the database. It needs attention with less than 1 GB free, or less than twice the size of the database, which is what a backup may need while it is made.
12. **The computer's clock:** it needs attention when the last change recorded is more than five minutes ahead of now. Due dates, fines and notices follow this clock. The row shows only then.
13. **Version:** the version that runs, and since when this server has been on. Whether there is a newer one is asked in the server's panel, because the server contacts nobody by itself.

## 2. Origin in Koha

- `about.pl`: versions, modules and a list of configuration problems, for whoever installed it. It says nothing of the notices, the copies, the disk, or how far behind the index is.
- `misc/maintenance/search_for_data_inconsistencies.pl` and `koha-elasticsearch`: run on the server, by hand.

Nothing comes in the switch.

## 3. Parity

Not a parity area. Evidence: `crates/elzevir-app/src/system_health.rs` (the rule of each part, with the clock as a parameter), `crates/elzevir-store/tests/system_health.rs` (the counts against the database), `crates/elzevir/tests/health_page.rs` (the page of a running server).

## 4. Edge cases

1. A new installation: no backup yet, and no copy leaves the computer. Both need attention, and each says where to turn it on.
2. The index was deleted, or is of an older version: it is filled again from the changes recorded, and the page shows it going down. The desk goes on working by barcode.
3. The disk is full in the middle of the day: the free space is zero, and the row says so.
4. The server was off yesterday: the tasks have an hour to catch up (tasks, item 19).
5. A record in the bin is in no index and in no count.
6. A channel was turned off with notices waiting: it is not set up, and says how many wait.
7. The size of the disk cannot be read: that row says so.

## 5. Open questions

None.
