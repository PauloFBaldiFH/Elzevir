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

## Origin and parity

This implements the checkpoint shutdown in A7 of the operational roadmap
and retains the single writer from doc 04. There is no Koha behavior to
port. This PR provides the storage foundation, with service registration
and process signals outside its scope.

## Verification

- A queued command is acknowledged before return and the WAL is absent or empty.
- The database can be reopened with the committed data.
- An external reader with an active snapshot causes an explicit checkpoint error.
