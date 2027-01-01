// SPDX-License-Identifier: GPL-3.0-or-later
//! What a run does with a record it cannot read: it leaves that one, says which, and goes on
//! with the others (docs/specs/operations/tasks.md, item 6a).

use std::collections::BTreeSet;

use elzevir_app::failures::FailureCause;
use elzevir_app::tasks::Unread;
use rusqlite::Connection;

use crate::cached::CachedStatements as _;
use crate::error::HasCause as _;

/// Most records a run leaves behind. More than these are no damaged record but a database this
/// version does not understand, as the search index has it (docs/specs/catalog/search.md,
/// item 11c).
const MOST: usize = 100;

/// The records a run could not read so far.
#[derive(Debug, Default)]
pub(crate) struct LeftUnread(BTreeSet<Unread>);

impl LeftUnread {
    /// What was `read` of `record`; `None` when it cannot be read, and the record is left. Any
    /// other failure, as a full disk, is of the whole run.
    pub(crate) fn skip<T>(
        &mut self,
        record: Unread,
        read: rusqlite::Result<T>,
    ) -> rusqlite::Result<Option<T>> {
        match read {
            Ok(read) => Ok(Some(read)),
            Err(error) if error.cause() == Some(FailureCause::UnreadableValue) => {
                self.0.insert(record);
                if self.0.len() > MOST {
                    return Err(error);
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Does the `work` on `record` apart from the others: when something of it cannot be read,
    /// what it had written is undone and the record is left.
    pub(crate) fn alone<T>(
        &mut self,
        connection: &Connection,
        record: Unread,
        work: impl FnOnce() -> rusqlite::Result<T>,
    ) -> rusqlite::Result<Option<T>> {
        connection.execute_cached("SAVEPOINT one_record", [])?;
        // After another failure the writer undoes the whole command, this included.
        let done = self.skip(record, work())?;
        if done.is_none() {
            connection.execute_cached("ROLLBACK TO one_record", [])?;
        }
        connection.execute_cached("RELEASE one_record", [])?;
        Ok(done)
    }

    /// The records left, in order.
    pub(crate) fn into_vec(self) -> Vec<Unread> {
        self.0.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::types::Type;

    use super::*;

    fn unreadable() -> rusqlite::Error {
        rusqlite::Error::InvalidColumnType(0, "due".to_owned(), Type::Blob)
    }

    #[test]
    fn what_an_unreadable_record_had_written_is_undone_and_the_others_stay() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE done (number INTEGER) STRICT")
            .unwrap();
        let mut left = LeftUnread::default();
        for number in 1..=3 {
            let done = left
                .alone(&connection, Unread::Loan(number), || {
                    connection.execute("INSERT INTO done VALUES (?1)", [number])?;
                    if number == 2 {
                        return Err(unreadable());
                    }
                    Ok(number)
                })
                .unwrap();
            assert_eq!(done, (number != 2).then_some(number));
        }
        let kept: String = connection
            .query_row("SELECT group_concat(number) FROM done", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(kept, "1,3");
        assert_eq!(left.into_vec(), [Unread::Loan(2)]);
    }

    #[test]
    fn another_failure_is_of_the_whole_run() {
        let connection = Connection::open_in_memory().unwrap();
        let mut left = LeftUnread::default();
        let done = left.alone(&connection, Unread::Loan(1), || {
            connection.execute("INSERT INTO nowhere VALUES (1)", [])
        });
        assert!(done.is_err(), "{done:?}");
        assert!(left.into_vec().is_empty());
    }

    #[test]
    fn a_database_full_of_unreadable_records_stops_the_run() {
        let mut left = LeftUnread::default();
        for number in 0..100 {
            let left_out = left.skip::<()>(Unread::Hold(number), Err(unreadable()));
            assert!(matches!(left_out, Ok(None)));
        }
        // The same record again is not one more.
        assert!(left.skip::<()>(Unread::Hold(7), Err(unreadable())).is_ok());
        assert!(
            left.skip::<()>(Unread::Hold(100), Err(unreadable()))
                .is_err()
        );
    }
}
