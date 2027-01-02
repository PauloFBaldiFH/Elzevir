// SPDX-License-Identifier: GPL-3.0-or-later
//! The single writer thread (docs/architecture/05-implementation-decisions.md, §1).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::JoinHandle;

use elzevir_app::failures::{FailureWatch, StoreFailure};
use elzevir_app::modules::ModuleSwitches;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::cached::CachedStatements;
use crate::window::{Place, Window};
use crate::{CommandFailed, HasCause, StoreConfig, StoreError, SubmitError};

/// Applies typed commands to the database. Implemented once per application, by the layer
/// that owns the command enum. The writer reuses the handler after a failed command,
/// including a panic. Keep mutable state in the transaction so rollback restores it.
pub trait CommandHandler: Send + 'static {
    /// The command applied by the writer.
    type Command: Send + 'static;
    /// What a successful command returns to its caller.
    type Output: Send + 'static;
    /// Why the handler may refuse a command (a business rule said no).
    type Rejection: Send + 'static;

    /// Short, stable name of the command, stored in `audit_log.kind`.
    fn kind(command: &Self::Command) -> &'static str;

    /// The safe payload to store with the actor and action in `audit_log`.
    fn audit_payload(command: &Self::Command) -> impl Serialize;

    /// Whether the command gets its line in `audit_log`. One that is a record itself, of
    /// something that changed nothing, does not: the log would keep it twice, and for ever.
    fn listed(_command: &Self::Command) -> bool {
        true
    }

    /// Whether the command writes so much that it gets a transaction of its own. Inside a
    /// savepoint, SQLite keeps a copy of every page the command changes and walks through
    /// those copies after each statement, so a page of an import would cost more the larger
    /// the catalog is (docs/evidence/import-v4/scale/README.md). The commands queued before
    /// it also get their answer without waiting for it.
    fn alone(_command: &Self::Command) -> bool {
        false
    }

    /// Applies one command. Everything it writes through `tx` is kept only if it returns
    /// `Ok`; on `Err` all of it is rolled back, the audit entry included.
    ///
    /// # Errors
    ///
    /// [`CommandFailed::Rejected`] for refusals, [`CommandFailed::Storage`] for SQL errors.
    fn apply(
        &mut self,
        tx: &WriteTx<'_>,
        command: &Self::Command,
    ) -> Result<Self::Output, CommandFailed<Self::Rejection>>;
}

/// What the writer knows of the library beside the database: the values of its file, and
/// which modules are on.
struct Library {
    circulation: CirculationFile,
    time_zone: TimeZone,
    modules: ModuleSwitches,
    failures: Arc<FailureWatch>,
}

impl Library {
    /// Tells of a command that failed; a refusal is not a failure.
    fn note(&self, operation: &'static str, error: &impl HasCause) {
        if let Some(cause) = error.cause() {
            self.failures
                .store_failed(StoreFailure { cause, operation });
        }
    }
}

/// The [`StoreFailure::operation`] of a batch: what failed is of no command in it.
const BATCH: &str = "batch";

/// The write side of one command: its connection (inside the command's savepoint, or its own
/// transaction) and the `audit_log` entry it belongs to.
pub struct WriteTx<'a> {
    connection: &'a Connection,
    library: &'a Library,
    audit_seq: i64,
    actor: Option<i64>,
}

impl WriteTx<'_> {
    /// The connection, positioned inside this command's savepoint or its own transaction.
    #[must_use]
    pub fn connection(&self) -> &Connection {
        self.connection
    }

    /// The circulation policy in force for this command, read in its transaction
    /// (ADR 0021, item 1).
    ///
    /// # Errors
    /// The institution row could not be read.
    pub fn circulation_policy(&self) -> Result<CirculationPolicy, StoreError> {
        Ok(crate::policy::circulation_policy(
            self.connection(),
            &self.library.circulation,
        )?)
    }

    /// When this command ran, as its line of the audit log has it, in the library's time
    /// zone.
    ///
    /// # Errors
    /// The line could not be read.
    pub fn at(&self) -> Result<Zoned, StoreError> {
        let at: String = self
            .connection
            .prepare_cached("SELECT at FROM audit_log WHERE seq = ?1")?
            .query_row([self.audit_seq], |row| row.get(0))?;
        let at: Timestamp = at
            .parse()
            .map_err(|_| StoreError::Sqlite(format!("the audit log has the time `{at}`")))?;
        Ok(at.to_zoned(self.library.time_zone.clone()))
    }

    /// Which modules are on.
    #[must_use]
    pub const fn modules(&self) -> &ModuleSwitches {
        &self.library.modules
    }

    /// The staff account the command comes from; `None` for the system (the command line,
    /// the nightly runs, the switch and the patron's own OPAC requests).
    #[must_use]
    pub const fn actor(&self) -> Option<i64> {
        self.actor
    }

    /// The `audit_log.seq` of the command being applied; zero when it has no line there.
    #[must_use]
    pub fn audit_seq(&self) -> i64 {
        self.audit_seq
    }

    /// Records an effect to run after commit (reindex, notice, ...). It is written in the
    /// same transaction as the change, so it exists if and only if the change does.
    ///
    /// # Errors
    ///
    /// Fails if `payload` cannot be serialized or the insert fails.
    pub fn emit_effect(&self, kind: &str, payload: &impl Serialize) -> Result<(), StoreError> {
        let payload = serde_json::to_string(payload)?;
        self.connection.execute_cached(
            "INSERT INTO effect_outbox (audit_seq, kind, payload) VALUES (?1, ?2, ?3)",
            params![self.audit_seq, kind, payload],
        )?;
        Ok(())
    }
}

type Outcome<H> =
    Result<<H as CommandHandler>::Output, CommandFailed<<H as CommandHandler>::Rejection>>;

/// A queued command waiting for its outcome.
pub struct Pending<H: CommandHandler> {
    reply: oneshot::Receiver<Outcome<H>>,
}

impl<H: CommandHandler> Pending<H> {
    /// Waits for the outcome from async code. The outcome arrives only after the commit.
    ///
    /// # Errors
    ///
    /// The command's failure, or [`CommandFailed::WriterGone`] if the writer stopped.
    pub async fn outcome(self) -> Outcome<H> {
        self.reply.await.unwrap_or(Err(CommandFailed::WriterGone))
    }

    /// Waits for the outcome from a plain thread. Must not be called inside an async
    /// runtime (use [`Pending::outcome`] there).
    ///
    /// # Errors
    ///
    /// The command's failure, or [`CommandFailed::WriterGone`] if the writer stopped.
    pub fn wait(self) -> Outcome<H> {
        self.reply
            .blocking_recv()
            .unwrap_or(Err(CommandFailed::WriterGone))
    }
}

/// How the queue has been: written by whoever submits and by the writer thread
/// (docs/specs/operations/system-health.md, items 14 and 15).
#[derive(Debug)]
pub(crate) struct QueueWatch {
    /// How many may wait.
    capacity: u64,
    /// The commands in the queue.
    waiting: AtomicU64,
    /// The most that waited at once since the store opened.
    peak: AtomicU64,
    /// The commands refused because the queue was full and not yet written down.
    refused: AtomicU64,
}

impl QueueWatch {
    fn of(capacity: usize) -> Self {
        Self {
            capacity: u64::try_from(capacity).unwrap_or(u64::MAX),
            waiting: AtomicU64::new(0),
            peak: AtomicU64::new(0),
            refused: AtomicU64::new(0),
        }
    }

    /// How many may wait.
    pub(crate) const fn capacity(&self) -> u64 {
        self.capacity
    }

    /// One more goes to the queue; what waits with it. Counted before it is sent, because
    /// the writer may take it at once.
    fn entering(&self) -> u64 {
        self.waiting.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// It entered, when `waiting` were there with it.
    fn entered(&self, waiting: u64) {
        self.peak.fetch_max(waiting, Ordering::Relaxed);
    }

    fn left(&self) {
        self.waiting.fetch_sub(1, Ordering::Relaxed);
    }

    /// The most that waited at once. Whoever is refused, or waits for a place, counts for a
    /// moment without being in the queue.
    pub(crate) fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed).min(self.capacity)
    }

    /// The refusals not yet written down.
    pub(crate) fn unwritten(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }
}

struct Request<H: CommandHandler> {
    command: H::Command,
    /// The staff account the command comes from; `None` for imports and the command line.
    actor: Option<i64>,
    reply: oneshot::Sender<Outcome<H>>,
    /// The place of bulk work it holds while it waits; `None` for the desk and the forms.
    place: Option<Place>,
}

/// What waits for the writer thread.
enum Queued<H: CommandHandler> {
    Command(Request<H>),
    /// The rewrite of `deleted_data`, which no transaction can hold.
    Clean(oneshot::Sender<Result<(), StoreError>>),
}

/// Owns the queue sender and the writer thread.
pub(crate) struct WriterHandle<H: CommandHandler> {
    queue: Option<SyncSender<Queued<H>>>,
    thread: Option<JoinHandle<Result<(), StoreError>>>,
    watch: Arc<QueueWatch>,
    window: Arc<Window>,
}

impl<H: CommandHandler> WriterHandle<H> {
    pub(crate) fn shutdown(&mut self) -> Result<(), StoreError> {
        self.queue = None;
        match self.thread.take() {
            Some(thread) => thread
                .join()
                .map_err(|_| StoreError::Thread("writer panicked during shutdown".to_owned()))?,
            None => Ok(()),
        }
    }

    pub(crate) fn start(
        connection: Connection,
        config: &StoreConfig,
        handler: H,
    ) -> Result<Self, StoreError> {
        connection.set_prepared_statement_cache_capacity(crate::cached::WRITER_STATEMENTS);
        // Before the thread starts, so the read pool, opened after this returns, loads
        // the statistics this writes.
        refresh_statistics(&connection)?;
        let (queue, requests) = mpsc::sync_channel(config.queue_capacity.get());
        let max_batch = config.max_batch.get();
        let library = Library {
            circulation: config.circulation,
            time_zone: config.time_zone.clone(),
            modules: config.modules.clone(),
            failures: Arc::clone(&config.failures),
        };
        let watch = Arc::new(QueueWatch::of(config.queue_capacity.get()));
        let watched = Arc::clone(&watch);
        let thread = std::thread::Builder::new()
            .name("elzevir-writer".to_owned())
            .spawn(move || {
                let limits = (max_batch, &library);
                run(connection, handler, &requests, limits, &watched)
            })
            .map_err(|e| StoreError::Thread(e.to_string()))?;
        Ok(Self {
            queue: Some(queue),
            thread: Some(thread),
            watch,
            window: Window::of(config.bulk_window.get()),
        })
    }

    /// How the queue has been.
    pub(crate) fn watch(&self) -> &QueueWatch {
        &self.watch
    }

    pub(crate) fn submit(
        &self,
        actor: Option<i64>,
        command: H::Command,
    ) -> Result<Pending<H>, SubmitError> {
        let queue = self.queue.as_ref().ok_or(SubmitError::Closed)?;
        let (reply, receiver) = oneshot::channel();
        let waiting = self.watch.entering();
        let sent = queue.try_send(Queued::Command(Request {
            command,
            actor,
            reply,
            place: None,
        }));
        match sent {
            Ok(()) => {
                self.watch.entered(waiting);
                Ok(Pending { reply: receiver })
            }
            Err(refused) => {
                self.watch.left();
                Err(match refused {
                    TrySendError::Full(_) => {
                        self.watch.refused.fetch_add(1, Ordering::Relaxed);
                        SubmitError::Busy
                    }
                    TrySendError::Disconnected(_) => SubmitError::Closed,
                })
            }
        }
    }
}

impl<H: CommandHandler> WriterHandle<H> {
    /// Queues a command of bulk work when one of the window's places is free.
    pub(crate) fn submit_waiting(
        &self,
        actor: Option<i64>,
        command: H::Command,
    ) -> Result<Pending<H>, SubmitError> {
        let queue = self.queue.as_ref().ok_or(SubmitError::Closed)?;
        let place = self.window.enter();
        let (reply, receiver) = oneshot::channel();
        let waiting = self.watch.entering();
        let request = Request {
            command,
            actor,
            reply,
            place: Some(place),
        };
        if queue.send(Queued::Command(request)).is_err() {
            self.watch.left();
            return Err(SubmitError::Closed);
        }
        self.watch.entered(waiting);
        Ok(Pending { reply: receiver })
    }
}

impl<H: CommandHandler> WriterHandle<H> {
    /// Rewrites the database without what was deleted, between two commands, and waits for it.
    pub(crate) fn clean(&self) -> Result<(), StoreError> {
        let gone = || StoreError::Thread("the writer has stopped".to_owned());
        let queue = self.queue.as_ref().ok_or_else(gone)?;
        let (reply, receiver) = oneshot::channel();
        queue.send(Queued::Clean(reply)).map_err(|_| gone())?;
        receiver.blocking_recv().unwrap_or_else(|_| Err(gone()))
    }
}

impl<H: CommandHandler> Drop for WriterHandle<H> {
    fn drop(&mut self) {
        // Destructors cannot return maintenance errors. Explicit Store::shutdown does.
        drop(self.shutdown());
    }
}

/// Analyzes again every table whose size changed tenfold since its statistics were
/// gathered (docs/specs/operations/store-shutdown.md, "Statistics on opening").
///
/// `PRAGMA optimize` at shutdown only looks at tables the writer's own connection planned
/// with statistics, and rows written while the store was closed (a bulk load, a restored
/// copy) are seen by nobody. Statistics gathered while a table had one row then make the
/// planner scan it whole, even on `id = ?` (T-MED-03). In the mask, `0x10000` checks
/// every table, `0x02` analyzes the ones that need it and `0x10` samples a bounded number
/// of rows per index, so opening a large database stays quick.
fn refresh_statistics(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch("PRAGMA optimize = 0x10012;")?;
    Ok(())
}

/// The writer loop: wait for one command, take whatever else is already queued (up to
/// `max_batch`, or to a command that goes alone), commit them together, repeat until the
/// queue closes.
fn run<H: CommandHandler>(
    mut connection: Connection,
    mut handler: H,
    requests: &Receiver<Queued<H>>,
    (max_batch, library): (usize, &Library),
    watch: &QueueWatch,
) -> Result<(), StoreError> {
    // A command that goes alone, taken while a batch was being filled.
    let mut held = None;
    loop {
        let next = match held.take() {
            Some(next) => next,
            None => match requests.recv() {
                Ok(Queued::Command(request)) => match taken(request, watch, library) {
                    Some(next) => next,
                    None => continue,
                },
                Ok(Queued::Clean(reply)) => {
                    // Whoever asked may have gone; the database is clean all the same.
                    drop(reply.send(crate::deleted_data::clean(&connection)));
                    continue;
                }
                Err(_) => break,
            },
        };
        let (first, alone) = next;
        let mut cleaning = None;
        let mut batch = Vec::with_capacity(max_batch);
        batch.push(first);
        while !alone && batch.len() < max_batch {
            let next = match requests.try_recv() {
                Ok(Queued::Command(next)) => next,
                Ok(Queued::Clean(reply)) => {
                    cleaning = Some(reply);
                    break;
                }
                Err(_) => break,
            };
            match taken(next, watch, library) {
                Some((next, false)) => batch.push(next),
                Some(single) => {
                    held = Some(single);
                    break;
                }
                None => break,
            }
        }
        commit_batch(&mut connection, &mut handler, batch, library);
        write_refusals(&connection, watch);
        if let Some(reply) = cleaning {
            drop(reply.send(crate::deleted_data::clean(&connection)));
        }
    }
    connection.execute_batch("PRAGMA optimize;")?;
    let busy = connection.query_row_cached("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
        row.get::<_, i32>(0)
    })?;
    if busy == 0 {
        Ok(())
    } else {
        Err(StoreError::CheckpointBusy)
    }
}

/// A command out of the queue, which frees its place in the window.
fn taken<H: CommandHandler>(
    mut request: Request<H>,
    watch: &QueueWatch,
    library: &Library,
) -> Option<(Request<H>, bool)> {
    watch.left();
    drop(request.place.take());
    match guard_command(|| H::alone(&request.command)) {
        Ok(alone) => Some((request, alone)),
        Err(error) => {
            library.note(BATCH, &error);
            send(request.reply, Err(CommandFailed::Storage(error)));
            None
        }
    }
}

/// Handler state lives in SQLite. The transaction or savepoint remains outside
/// this boundary so a panic follows the same rollback path as any other failure.
fn guard_command<T>(run: impl FnOnce() -> T) -> Result<T, StoreError> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|_| StoreError::CommandPanicked)
}

/// Writes down the commands refused since the last time. When it cannot, they stay to be
/// written after the next batch: the count never says less than what was refused.
fn write_refusals(connection: &Connection, watch: &QueueWatch) {
    let refused = watch.refused.swap(0, Ordering::Relaxed);
    if refused > 0 && crate::write_refusals::add(connection, refused).is_err() {
        watch.refused.fetch_add(refused, Ordering::Relaxed);
    }
}

/// Applies the commands of `batch` in one transaction and answers each. When a full disk or
/// another failure of storage made SQLite undo the whole transaction, each of the commands
/// it undid, and of those still to come, gets a transaction of its own.
fn commit_batch<H: CommandHandler>(
    connection: &mut Connection,
    handler: &mut H,
    batch: Vec<Request<H>>,
    library: &Library,
) {
    for request in commit_together(connection, handler, batch, library) {
        let none = commit_together(connection, handler, vec![request], library);
        debug_assert!(none.is_empty(), "a command alone is always answered");
    }
}

/// Applies the commands of `batch` in one transaction. Answers each, except those it returns:
/// SQLite undid the transaction because of another command, so nothing of them is kept.
fn commit_together<H: CommandHandler>(
    connection: &mut Connection,
    handler: &mut H,
    batch: Vec<Request<H>>,
    library: &Library,
) -> Vec<Request<H>> {
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(error) => {
            library.note(BATCH, &error);
            fail_all(batch, &StoreError::from(error));
            return Vec::new();
        }
    };
    let single = batch.len() == 1;
    let mut done = Vec::with_capacity(batch.len());
    let mut batch = batch.into_iter();
    while let Some(request) = batch.next() {
        let origin = (request.actor, library);
        // Alone in its transaction, the command needs no savepoint: what undoes it undoes
        // the transaction.
        let outcome = if single {
            apply_in(&tx, handler, origin, &request.command)
        } else {
            apply_one(&tx, handler, origin, &request.command)
        };
        let outcome = outcome.inspect_err(|error| library.note(H::kind(&request.command), error));
        // The connection is out of a transaction only when SQLite undid it by itself. To go
        // on would write each of the next commands for good, and then fail them all with
        // the commit.
        if outcome.is_err() && (single || tx.is_autocommit()) {
            // Dropping a transaction rolls it back.
            drop(tx);
            send(request.reply, outcome);
            return done
                .into_iter()
                .map(|(request, _)| request)
                .chain(batch)
                .collect();
        }
        done.push((request, outcome));
    }
    match tx.commit() {
        Ok(()) => {
            for (request, outcome) in done {
                send(request.reply, outcome);
            }
        }
        Err(error) => {
            library.note(BATCH, &error);
            let undone = done.into_iter().map(|(request, _)| request).collect();
            fail_all(undone, &StoreError::from(error));
        }
    }
    Vec::new()
}

/// Applies one command of several in the same transaction: on failure only what it wrote is
/// undone.
fn apply_one<H: CommandHandler>(
    tx: &Transaction<'_>,
    handler: &mut H,
    origin: (Option<i64>, &Library),
    command: &H::Command,
) -> Outcome<H> {
    let savepoint = CommandSavepoint::start(tx)?;
    let output = apply_in(tx, handler, origin, command)?;
    savepoint.release()?;
    Ok(output)
    // On any `?` above, dropping `savepoint` rolls it back.
}

/// Applies one command, with its entry in `audit_log` when it has one. The caller undoes a failed one.
fn apply_in<H: CommandHandler>(
    tx: &Transaction<'_>,
    handler: &mut H,
    (actor, library): (Option<i64>, &Library),
    command: &H::Command,
) -> Outcome<H> {
    guard_command(|| {
        let audit_seq = if H::listed(command) {
            log(tx, H::kind(command), &H::audit_payload(command), actor)?
        } else {
            0
        };
        let write = WriteTx {
            connection: tx,
            library,
            audit_seq,
            actor,
        };
        handler.apply(&write, command)
    })?
}

/// Writes the line of one command in `audit_log`, and says its number.
fn log(
    tx: &Transaction<'_>,
    kind: &str,
    payload: &impl Serialize,
    actor: Option<i64>,
) -> Result<i64, StoreError> {
    let json = serde_json::to_string(payload)?;
    tx.execute_cached(
        // The time is the database's, in UTC: the history shows when (migration 37).
        "INSERT INTO audit_log (kind, command, actor, at)
         VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
        params![kind, json, actor],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The savepoint around one command. Its statements come from the connection's statement
/// cache: rusqlite's `Savepoint` parses its `SAVEPOINT` and `RELEASE` again for every
/// command, which was a tenth of an import's time (task 9.9). Dropped without
/// [`CommandSavepoint::release`], it undoes the command, as rusqlite's does.
struct CommandSavepoint<'a> {
    connection: &'a Connection,
    released: bool,
}

impl<'a> CommandSavepoint<'a> {
    fn start(connection: &'a Connection) -> Result<Self, StoreError> {
        connection.execute_cached("SAVEPOINT elzevir_command", [])?;
        Ok(Self {
            connection,
            released: false,
        })
    }

    fn release(mut self) -> Result<(), StoreError> {
        self.released = true;
        self.connection
            .execute_cached("RELEASE elzevir_command", [])?;
        Ok(())
    }
}

impl Drop for CommandSavepoint<'_> {
    fn drop(&mut self) {
        if !self.released {
            // A drop cannot report an error. When this rollback fails, the batch's
            // commit fails too, and every command of the batch reports storage failure.
            #[expect(
                clippy::let_underscore_must_use,
                reason = "nowhere to report it; see comment"
            )]
            let _ = self
                .connection
                .execute_batch("ROLLBACK TO elzevir_command; RELEASE elzevir_command");
        }
    }
}

fn fail_all<H: CommandHandler>(batch: Vec<Request<H>>, error: &StoreError) {
    for request in batch {
        send(request.reply, Err(CommandFailed::Storage(error.clone())));
    }
}

fn send<T>(reply: oneshot::Sender<T>, outcome: T) {
    // The caller may have stopped waiting (request cancelled); the command's effect stands
    // regardless, so an undelivered reply is not an error.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "caller may have gone away; see comment"
    )]
    let _ = reply.send(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::commands::WriteCommand;

    #[test]
    fn bulk_work_does_not_wait_for_a_writer_that_is_gone() {
        // Closing a full queue releases its last bulk place and wakes the next sender.
        let (queue, requests) = mpsc::sync_channel(1);
        let writer = WriterHandle::<crate::ElzevirHandler> {
            queue: Some(queue),
            thread: None,
            watch: Arc::new(QueueWatch::of(1)),
            window: Window::of(1),
        };
        let submit = || writer.submit_waiting(None, WriteCommand::BringReportGroups(Vec::new()));
        let queued = submit().unwrap();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(submit);
            drop(requests);
            assert_eq!(waiting.join().unwrap().err(), Some(SubmitError::Closed));
        });
        assert!(matches!(queued.wait(), Err(CommandFailed::WriterGone)));
    }
}
