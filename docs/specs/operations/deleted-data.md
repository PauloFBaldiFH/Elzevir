# What is deleted leaves the file (v0)

> Status: v0, from the audit of data safety (S2). Based on: the [privacy notice](../../../PRIVACY.md), [patron accounts](../opac/patron-account.md) (erasure on request), [backup](backup.md), and [system health](system-health.md).

A library that erases a patron's data answers for it. SQLite, on its own, only marks the space of a deleted row as free, and the text stays in the file until something else is written there.

## 1. Behavior

1. **Deleting erases.** The connection that writes overwrites with zeros what it deletes or replaces, in the tables and in the index of the patrons' names. A backup made after a deletion does not have the deleted text.
2. **A library from an older version is cleaned once.** Its database is rewritten without its free space. Nothing changes for whoever uses the library, and the database may get smaller. A rewrite that fails, or that a power cut interrupts, leaves the database as it was, and it stays due.
3. **Up to 512 MB, while it opens.** It takes a few seconds, once, in the first start after the update. If it does not fit in the disk, the library opens all the same.
4. **Larger than that, in a quiet time.** The server does it when nothing has been recorded for 15 minutes, no backup is running, and the disk is not low by the rule of [system health](system-health.md) (item 11). What is recorded during the rewrite waits until it ends; reading goes on. After a failure it tries again six hours later.
5. **While it waits, it is told.** The **Disk** row of system health says that what was deleted before is still in the file, and what the cleaning waits for. It is not a failure.
6. **An older backup that is restored** is due again, by itself, because the mark of a clean database is in the header of the file (`application_id`).

## 2. Origin in Koha

Koha leaves it to the database server. Nothing comes in the switch.

## 3. Parity

Not a parity area. Evidence: `crates/elzevir-store/tests/deleted_data.rs` (a patron is anonymized, and no byte of the database nor of a new copy has the name; a database from before is cleaned as it opens; cleaning among commands loses none), `crates/elzevir/src/deleted_data.rs` (when the large one is cleaned).

## 4. Edge cases

1. **While the server runs,** the text may stay for a while in the journal (`elzevir.db-wal`), until SQLite writes over it. A normal stop empties it. A backup never carries the journal.
2. **A backup made before the deletion** still has the data, as the privacy notice says.
3. **The disk itself** may keep older versions of a block, as solid-state disks do. No program can prevent that; encrypting the disk does.
4. **Going back to an older version.** It opens the cleaned database, but does not erase what it deletes, and the mark stays. What is deleted there leaves the file only as the space is used again.

## 5. Out of scope

- Old backups, which the library deletes by its own retention.
- Files of the digital repository and documents of purchases, which leave the disk in the repository maintenance.
