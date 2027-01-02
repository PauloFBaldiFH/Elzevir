# Explicit store shutdown — foundation for A7

## Behavior

`Store::shutdown(self)` consumes the store, closes the read pool, shuts
down the writer queue, and waits for accepted commands to finish. It runs
`PRAGMA optimize` and `wal_checkpoint(TRUNCATE)` on the writer's
own connection. It opens no other write connection and preserves replies to
accepted commands.

Shutdown returns an SQLite error, writer panic, or
`StoreError::CheckpointBusy` if an external reader prevents the checkpoint.
The server can then distinguish clean shutdown from incomplete maintenance.
`Drop` retains best-effort cleanup when it cannot return an error.

## Command failures

When a command handler panics and unwinds, the writer reports a storage failure for
that command. It rolls back the command, its audit entry and its pending effects.
Other commands in the batch and later requests still run. The writer never retries
the failed command.

The same holds when the disk fills in the middle of a batch, or the disk fails. There SQLite
may undo the whole transaction by itself, with the commands before it that had gone well.
Only the command that failed answers so. The commands the failure undid, and those still to
come in the batch, had no answer yet: each one is applied again from the start, in a
transaction of its own, and answers what became of it. So an answer of failure means that
nothing of that command was kept, and nobody repeats a payment that was written.

## Durability of a commit

A command is answered only after its transaction is on the disk. `Store::open` sets
`synchronous = FULL` on the writer's connection, so SQLite asks the disk to store the
write-ahead log at every commit, before the reply. A power cut or a crash of the operating
system then loses nothing that a screen, a terminal or the API had confirmed. It may only
lose a command that was still waiting for its answer.

`fullfsync = ON` asks the same of macOS, where the common request may leave the changes in
the memory of the disk itself. The other systems ignore it.

The writer groups the commands that arrive together into one transaction, so a busy desk
or an import pays for one wait of the disk per group, not per command.

## Statistics on opening

`Store::open` runs `PRAGMA optimize = 0x10012` on the writer's connection before the
writer thread and the read pool start (T-MED-03 of the evolution roadmap). It analyzes
again every table whose row count changed tenfold since its statistics were gathered,
sampling a bounded number of rows per index, and skips the rest.

The `PRAGMA optimize` at shutdown only looks at tables that the writer's own connection
planned with statistics. Rows written while the store was closed (a bulk load, a restored
copy) or tables that only the read pool queries are not seen there, and statistics
gathered while a table held one row make the planner scan the whole table even on
`id = ?`. With 100,000 patrons the patron record took 5 ms instead of under 1 ms
([T-MED-03](../../performance/t-med-03-patron-record.md)).

Out of scope: rows loaded while the store is open keep the statistics of the opening
until the next one.

## Origin and parity

This implements the checkpoint shutdown in A7 of the operational roadmap
and retains the single writer from doc 04. There is no Koha behavior to
port. This PR provides the storage foundation, with service registration
and process signals outside its scope.

## Verification

- A queued command is acknowledged before return and the WAL is absent or empty.
- The database can be reopened with the committed data.
- An external reader with an active snapshot causes an explicit checkpoint error.
- The writer's connection asks for a full synchronization, in a new database and in one
  that already existed (`a_commit_reaches_the_disk_before_the_screen_says_it_is_done`).
- A disk that fills at each position of a batch fails only the command that filled it; the
  others are kept once, with their audit entry and effects
  (`a_disk_full_in_a_batch_fails_only_the_command_that_filled_it`).
- Statistics gathered with one patron, then 2,000 patrons loaded while the store was
  closed: after opening, the record's reads look the patron up by id
  (`opening_the_store_refreshes_statistics_left_by_a_tiny_library`).
