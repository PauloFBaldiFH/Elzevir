// SPDX-License-Identifier: GPL-3.0-or-later
//! Store errors.

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::failures::FailureCause;
use elzevir_app::import::preview::PreviewError;
use elzevir_app::label_reading::LabelReadError;
use elzevir_app::repository::RepositoryError;
use rusqlite::ErrorCode;

use crate::catalog::ReadFailure;

/// A storage failure. Cloneable so one failed commit can be reported to every command in
/// the batch.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// Snapshot or verification failed without changing the active database.
    #[error("snapshot: {0}")]
    Backup(String),
    /// An external reader prevented the final truncate checkpoint.
    #[error("database checkpoint is busy")]
    CheckpointBusy,
    /// A command handler failed before the command could be committed.
    #[error("the writer could not complete the command")]
    CommandPanicked,
    /// SQLite returned an error, and the family of its cause.
    #[error("sqlite: {1}")]
    Database(FailureCause, String),
    /// The database holds a value the program cannot read, or lacks one it needs.
    #[error("sqlite: {0}")]
    Sqlite(String),
    /// A command or effect payload could not be serialized.
    #[error("serialization: {0}")]
    Serialize(String),
    /// The database was written by a newer Elzevir than this one.
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew {
        /// Version found in `PRAGMA user_version`.
        found: i64,
        /// Newest version this build knows.
        supported: i64,
    },
    /// The writer thread could not be started.
    #[error("cannot start the writer thread: {0}")]
    Thread(String),
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(cause_of(&error), error.to_string())
    }
}

/// The family of what SQLite, or its library, says.
fn cause_of(error: &rusqlite::Error) -> FailureCause {
    match error {
        rusqlite::Error::SqliteFailure(failure, _) => match failure.code {
            ErrorCode::DiskFull => FailureCause::DiskFull,
            ErrorCode::SystemIoFailure
            | ErrorCode::CannotOpen
            | ErrorCode::PermissionDenied
            | ErrorCode::ReadOnly
            | ErrorCode::FileLockingProtocolFailed => FailureCause::DiskError,
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => FailureCause::DatabaseBusy,
            ErrorCode::ConstraintViolation => FailureCause::DatabaseRule,
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => FailureCause::DatabaseDamaged,
            ErrorCode::OutOfMemory => FailureCause::OutOfMemory,
            _ => FailureCause::Program,
        },
        rusqlite::Error::FromSqlConversionFailure(..)
        | rusqlite::Error::IntegralValueOutOfRange(..)
        | rusqlite::Error::InvalidColumnType(..)
        | rusqlite::Error::QueryReturnedNoRows => FailureCause::UnreadableValue,
        _ => FailureCause::Program,
    }
}

/// Why the store did not finish, when what a read returned as its error says so. A refusal
/// is an answer and has no cause.
pub trait HasCause {
    /// The family of the cause; `None` when nothing failed.
    fn cause(&self) -> Option<FailureCause>;
}

impl HasCause for rusqlite::Error {
    fn cause(&self) -> Option<FailureCause> {
        // Elzevir itself interrupts a report that takes too long, and says so on its page.
        let interrupted = self.sqlite_error_code() == Some(ErrorCode::OperationInterrupted);
        (!interrupted).then(|| cause_of(self))
    }
}

impl HasCause for std::convert::Infallible {
    fn cause(&self) -> Option<FailureCause> {
        match *self {}
    }
}

impl HasCause for StoreError {
    fn cause(&self) -> Option<FailureCause> {
        Some(match self {
            Self::Database(cause, _) => *cause,
            Self::Sqlite(_) | Self::Serialize(_) => FailureCause::UnreadableValue,
            Self::Backup(_) => FailureCause::DiskError,
            Self::CheckpointBusy => FailureCause::DatabaseBusy,
            Self::CommandPanicked | Self::SchemaTooNew { .. } | Self::Thread(_) => {
                FailureCause::Program
            }
        })
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error.to_string())
    }
}

impl From<ReadFailure> for StoreError {
    fn from(failure: ReadFailure) -> Self {
        match failure {
            ReadFailure::Sql(error) => error.into(),
            ReadFailure::Store(error) => error,
            ReadFailure::UnknownCode { .. } => Self::Sqlite(failure.to_string()),
        }
    }
}

impl HasCause for ReadFailure {
    fn cause(&self) -> Option<FailureCause> {
        match self {
            Self::Sql(error) => error.cause(),
            Self::Store(error) => error.cause(),
            Self::UnknownCode { .. } => Some(FailureCause::UnreadableValue),
        }
    }
}

impl<E> HasCause for CommandFailed<E> {
    fn cause(&self) -> Option<FailureCause> {
        match self {
            Self::Rejected(_) => None,
            Self::Storage(error) => error.cause(),
            Self::WriterGone => Some(FailureCause::Program),
        }
    }
}

impl HasCause for RepositoryError {
    fn cause(&self) -> Option<FailureCause> {
        // The others are refusals, which the page explains.
        (*self == Self::Unavailable).then_some(FailureCause::Unknown)
    }
}

impl HasCause for PreviewError {
    fn cause(&self) -> Option<FailureCause> {
        // The others are about the file that was sent.
        matches!(self, Self::Catalog(_)).then_some(FailureCause::Unknown)
    }
}

/// Errors that were already turned into text when they leave the pool.
macro_rules! told_as_text {
    ($($error:ty),+) => {
        $(impl HasCause for $error {
            fn cause(&self) -> Option<FailureCause> {
                Some(FailureCause::Unknown)
            }
        })+
    };
}

told_as_text!(CatalogReadError, LabelReadError);

impl HasCause for String {
    fn cause(&self) -> Option<FailureCause> {
        // The import tools, run on the command line, say refusals and failures alike.
        None
    }
}

/// Why a command could not be queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SubmitError {
    /// The queue is full. Callers answer 503 with `Retry-After`; nothing was queued.
    #[error("the writer queue is full")]
    Busy,
    /// The writer has stopped (the store is closing).
    #[error("the writer has stopped")]
    Closed,
}

/// Why a queued command did not take effect. In every case nothing it wrote was kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandFailed<E> {
    /// The handler refused the command (a business rule said no).
    #[error("command rejected: {0}")]
    Rejected(E),
    /// Storage failed while applying or committing the command.
    #[error(transparent)]
    Storage(#[from] StoreError),
    /// The writer stopped before answering.
    #[error("the writer stopped before answering")]
    WriterGone,
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{FailureCause, StoreError};

    #[test]
    fn a_write_without_room_is_noted_as_a_full_disk() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE t (x BLOB); PRAGMA max_page_count = 4;")
            .unwrap();
        let error = connection
            .execute("INSERT INTO t VALUES (zeroblob(100000))", [])
            .unwrap_err();
        assert!(matches!(
            StoreError::from(error),
            StoreError::Database(FailureCause::DiskFull, _)
        ));
    }
}
