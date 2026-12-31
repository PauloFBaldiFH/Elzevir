# Structured operational logs — A3.3

## Behavior

1. `serve` starts logging after acquiring the lock and opening the data
   directory. It writes one JSON line per event to `logs/elzevir.DATA.jsonl`,
   with a UTC date, daily rotation, and retention of at most seven files under
   the appender's reserved naming pattern (prefix `elzevir`, suffix
   `jsonl`). Other file names are preserved. Retention runs at open and
   rotation.
2. The event API accepts only known events: `server.started`,
   `server.stopped`, `server.failed`, `indexer.committed`,
   `indexer.failed`, `indexer.panicked`, `index.remade`,
   `indexer.record_unread`, and `runtime.cleanup_failed`.
   The context is `institution = local` (one institution per process)
   and the random run identity. Startup includes the PID. Commits include
   only the numeric effect count.
3. Empty cycles generate no events. Indexing failures record a static code and
   message and retry on the next cycle. They omit the raw dependency error.
   `indexer.failed` says which index and one of three causes: `disk_full`,
   `database`, or `search`. `index.remade` says which index and whether it was
   `damaged` or `ahead` of the database. `indexer.record_unread` has the number
   of the record.
   Failures after the run is configured produce `server.failed`. Errors
   before the context is created still go to the terminal.
4. Only the exact `elzevir::ops` target and INFO/WARN/ERROR levels are
   enabled. Spans and environment filter configuration are excluded. Events
   omit URLs, queries, headers, bodies, credentials, patrons, data paths, and
   raw dependency messages.
5. The queue holds 1,024 lines and applies backpressure to the producer when
   full. Saturation does not drop events. Normal shutdown stops and waits for
   the indexer before the final event and queue flush. `server.stopped`
   describes shutdown of the listeners and indexer. Explicit checkpoint
   confirmation in `serve` and service timeouts come in A7.
6. `logs` must be a regular directory and cannot be a symlink. Links in
   the appender's file namespace are rejected before open. Logging setup
   failure prevents startup. Logs inherit the directory permissions.
   `init` already creates a private data directory on Unix.

## Origin and scope

An operational improvement without Koha parity, based on A3 of the panel
assessment provided by Paulo. `tracing`, `tracing-subscriber`, and
`tracing-appender` provide events, JSON formatting, and rotation. They
pass the project license checks. The `status` query still creates no
logs and does not open SQLite. This delivery completes the health, status,
and logging slices of A3. Administrative IPC and the panel follow.

An abrupt exit, a full disk, write errors, or an expired flush deadline can
prevent persistence and retention. This log has no transactional audit
guarantee. Viewing and exporting, metrics, and configurable levels are
separate stages.

## Verification

Tests cover JSON, context, retention, unrelated files, isolation of spans and
targets, requests with secret markers, startup failure, links, and shutdown
with final events flushed on Unix.
