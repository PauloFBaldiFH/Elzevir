// SPDX-License-Identifier: GPL-3.0-or-later
//! Pool of read-only connections.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use elzevir_app::failures::{FailureCause, FailureWatch, READING, StoreFailure};
use rusqlite::Connection;

use crate::{HasCause, StoreError, schema};

/// A fixed set of read-only connections. A caller borrows one for the duration of a
/// closure; when all are busy, the caller waits for the next one to come back.
///
/// Blocking: call it from a blocking context (`spawn_blocking` in async code).
pub struct ReadPool {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
    returned: Condvar,
    /// A connection that only tells whether the database changed, for what is kept read
    /// (see [`ReadPool::data_version`]).
    watch: Mutex<Connection>,
    /// Told of each read that failed (docs/specs/operations/operational-logs.md, item 7).
    failures: Arc<FailureWatch>,
}

impl ReadPool {
    pub(crate) fn open(path: &Path, size: NonZeroUsize) -> Result<Self, StoreError> {
        let path = std::path::absolute(path).map_err(|err| StoreError::Sqlite(err.to_string()))?;
        let connections = (0..size.get())
            .map(|_| schema::open_reader(&path))
            .collect::<Result<Vec<_>, _>>()?;
        let watch = schema::open_reader(&path)?;
        Ok(Self {
            path,
            idle: Mutex::new(connections),
            returned: Condvar::new(),
            watch: Mutex::new(watch),
            failures: Arc::default(),
        })
    }

    /// The pool that tells `failures` of each read that failed, in place of telling no one.
    pub(crate) fn telling(mut self, failures: Arc<FailureWatch>) -> Self {
        self.failures = failures;
        self
    }

    /// A number that changes whenever any connection, of this process or another, commits
    /// to the database (SQLite's `PRAGMA data_version`), so that what was read at one
    /// number is still what the database holds while the number stays. It always comes
    /// from the same connection, which never writes: the numbers of two connections do
    /// not compare.
    ///
    /// Read the number before the data it stands for: a commit between the two then only
    /// makes the next reader read again.
    ///
    /// # Errors
    ///
    /// When SQLite cannot read the database.
    pub fn data_version(&self) -> Result<i64, rusqlite::Error> {
        // A poisoned lock only means another reader panicked while holding it; the
        // connection is still usable.
        let watch = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        watch
            .prepare_cached("PRAGMA data_version")?
            .query_row([], |row| row.get(0))
    }

    /// Opens a separate reader for a bounded export so ordinary reads retain pool capacity.
    pub(crate) fn export_reader(&self) -> Result<Connection, StoreError> {
        schema::open_reader(&self.path)
    }

    /// Runs `read` with a pooled read-only connection.
    ///
    /// # Errors
    ///
    /// Returns whatever `read` returns; the pool itself does not fail.
    pub fn read<T, E: HasCause>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        self.read_with_hooks(|connection| read(connection))
    }

    /// Borrows a read-only connection with mutable access to connection-local hooks.
    ///
    /// SQLite still refuses writes. Install and remove diagnostic progress
    /// handlers before returning the connection to the pool.
    ///
    /// # Errors
    /// Returns whatever `read` returns; the pool itself does not fail.
    pub fn read_with_hooks<T, E: HasCause>(
        &self,
        read: impl FnOnce(&mut Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut lease = Lease {
            pool: self,
            connection: Some(self.take()),
        };
        read(lease.connection()).inspect_err(|error| {
            if let Some(cause) = error.cause() {
                self.failed(cause);
            }
        })
    }

    /// Where the failed reads are told.
    pub(crate) fn failures(&self) -> Arc<FailureWatch> {
        Arc::clone(&self.failures)
    }

    fn failed(&self, cause: FailureCause) {
        self.failures.store_failed(StoreFailure {
            cause,
            operation: READING,
        });
    }

    fn take(&self) -> Connection {
        // A poisoned lock only means another reader panicked while holding it; the Vec of
        // connections is still consistent, so keep using it.
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(connection) = idle.pop() {
                return connection;
            }
            idle = self
                .returned
                .wait(idle)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Returns a connection to the pool and wakes one waiting reader.
    fn give_back(&self, connection: Connection) {
        self.idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(connection);
        self.returned.notify_one();
    }
}

/// Hands the connection back even if the reader closure panics, so the pool never shrinks.
struct Lease<'a> {
    pool: &'a ReadPool,
    connection: Option<Connection>,
}

impl Lease<'_> {
    #[expect(
        clippy::expect_used,
        reason = "`connection` is Some from construction until `drop`, the only place that takes it"
    )]
    fn connection(&mut self) -> &mut Connection {
        self.connection
            .as_mut()
            .expect("a lease holds its connection until dropped")
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            self.pool.give_back(connection);
        }
        if std::thread::panicking() {
            self.pool.failed(FailureCause::Program);
        }
    }
}
