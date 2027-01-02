# Structured operational logs — A3.3

## Behavior

1. `serve` starts logging after acquiring the lock and opening the data
   directory. It writes one JSON line per event to `logs/elzevir.DATA.jsonl`,
   with a UTC date, daily rotation, and retention of at most seven files under
   the appender's reserved naming pattern (prefix `elzevir`, suffix
   `jsonl`). Other file names are preserved. Retention runs at open and
   rotation.
2. The event API accepts only known events, all in
   `crates/elzevir/src/logging.rs`: the server and the indexer started,
   stopped or failed, an index made again (`index.remade`) or a record it
   could not read (`indexer.record_unread`), what each task did, that it
   failed, or which record it could not read (`task.record_unread`), the
   requests of the protocols, and what failed inside the system
   (items 7 to 11), what did not go out or was not copied (item 13), and a
   computer without certificates (`connections.no_certificates`).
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

### What failed inside the system

7. **A failure leaves a line.** Each read and each command that the database
   did not finish writes `store.failed` (ERROR), with `cause` and `operation`:
   the kind of the command, as the audit log names it, `read` for a read, or
   `batch` when the commit of several commands failed. A refusal, such as a
   loan over the limit, is an answer and writes nothing. A report that Elzevir
   interrupts at its time limit is not a failure either.
8. **The cause is a family, from a closed list:** `disk_full`, `disk_error`,
   `database_busy`, `database_rule` (a rule of the database refused the change
   and no check before it had), `database_damaged`, `unreadable_value`,
   `out_of_memory`, `program`, and `unknown` when what the read answered no
   longer says why. The message of the database never enters the log, because
   it can repeat what was being written. The list is
   `elzevir_app::failures::FailureCause`, and other parts that tell causes use
   it too.
9. **So does an answer that says the system did not finish.** Every answer
   with a status of the 500 family, for a person or a program, writes
   `page.failed` (ERROR), with `code`, `cause`, `method`, `route` and `status`.
   `route` is the pattern of the address, such as `/equipe/leitores/{id}`:
   the address itself can hold a card number or what was searched for. `cause`
   is the last one noted since the request came, or `not_storage` when there
   was none; with several people at work it can be of another request of the
   same moment. The page of an OPAC closed for maintenance also answers 503,
   on purpose, and writes nothing.
10. **The page says the code.** The six characters of `code` are on the page
    ([system health](system-health.md), item 16), so whoever looks after the
    server finds the line of that failure. They are the moment of the failure,
    which repeats after 12 days; the log keeps seven. Without letters that are
    mistaken for digits, they can be said on the telephone.
11. **A failure that repeats does not fill the disk.** Each of the two events
    has at most 60 lines a minute. The first line after the ones left out says
    how many they were, in `omitted`. A code that is not in the log was left
    out by this limit, and the lines of the same minute tell the same failure.

12. **The file of a day has a ceiling.** Past 16 MB, the lines of the requests
    of the protocols (`oai.`, `sru.` and `z3950.`) are left out, so that they
    take no room from what failed. Past 64 MB, every line is. The first line
    left out at each size is replaced by `log.full` (WARN), whose `lines` is
    `requests` or `all`. The next day starts again, and a server that restarts
    goes on from the size the file has. Seven days take less than 450 MB.
13. **What did not go out, or was not copied, says why** in `cause`, from a
    closed list. The words of a mail server or of a storage service never enter
    the log, because they can repeat an address.
    - `notices.send_failed`, and each mail that is sent at once (password
      recovery, self-registration, claims, orders, partners and reports):
      `key_refused` (the password or the key of the library), `no_connection`
      (nobody answered, or the secure connection failed), `unavailable` (it
      takes nothing now), `refused`, `not_written` (the message could not be
      made), and `database`.
    - `backup.failed`, and `copy.failed` for the other jobs of the copies, with
      their `kind`: `disk_full`, `database`, `folder_unwritable`,
      `copy_damaged`, `key_refused`, `key_expired`, `no_connection`,
      `remote_full`, `remote_denied`, `remote_missing`, `name_taken`,
      `upload_limit`, `folder_missing`, `publication_uncertain`, `no_copies`,
      and `other`.

Not in this list: the search index, whose failures keep the events of item 3,
and what the panel and the support file show of these lines, which is decided
with [diagnostics](diagnostics.md).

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
targets, the cause and the code of a failure, its limit of lines, requests with secret markers, startup failure, links, and shutdown
with final events flushed on Unix.
