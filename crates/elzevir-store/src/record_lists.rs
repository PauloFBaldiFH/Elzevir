// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of Instances on SQLite (docs/specs/opac/lists.md, items 1 to 5 and 8 to 13): the
//! library's lists, which staff fill and publish in the OPAC.
//!
//! A list's name is checked by [`ListName`]; this module checks it against the other lists
//! of its group and counts entries in the command's transaction, so two staff members
//! cannot pass a limit together.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::record_lists::{
    LibraryList, LibraryListChange, LibraryListCommand, LibraryListLine, LibraryListOutput,
    LibraryListRefusal, LibraryLists, LibraryListsError, ListEntry, ListId,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListRefusal, ListSort, entries_fit};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: LibraryListRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::LibraryLists(refusal))
}

fn invalid(refusal: ListRefusal) -> Failed {
    refused(LibraryListRefusal::Invalid(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies `catalog.change_library_list` (item 13).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &LibraryListCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let at = command.at.as_second();
    let output = match &command.change {
        LibraryListChange::Create {
            name,
            sort,
            instances,
        } => {
            name_free(connection, name, None)?;
            connection
                .execute(
                    "INSERT INTO record_lists (patron_id, name, sort, created_at, changed_at)
                     VALUES (NULL, ?1, ?2, ?3, ?3)",
                    params![name.as_str(), sort.code(), at],
                )
                .map_err(storage)?;
            let list = ListId(connection.last_insert_rowid());
            add(connection, list, instances, at)?;
            LibraryListOutput::Saved(list)
        }
        LibraryListChange::Rename { list, name } => {
            known(connection, *list)?;
            name_free(connection, name, Some(*list))?;
            touch(connection, *list, SET_NAME, name.as_str())?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::SetSort { list, sort } => {
            known(connection, *list)?;
            touch(connection, *list, SET_SORT, sort.code())?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::Publish { list, published } => {
            known(connection, *list)?;
            touch(connection, *list, SET_PUBLISHED, published)?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::Add { list, instances } => {
            known(connection, *list)?;
            add(connection, *list, instances, at)?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::Remove { list, instances } => {
            known(connection, *list)?;
            remove(connection, *list, instances, at)?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::Delete { list } => {
            known(connection, *list)?;
            // The entries go with the list (`ON DELETE CASCADE`).
            connection
                .execute("DELETE FROM record_lists WHERE id = ?1", [list.0])
                .map_err(storage)?;
            LibraryListOutput::Deleted(*list)
        }
    };
    Ok(WriteOutput::LibraryLists(output))
}

/// Refuses `list` unless it is a library list.
fn known(connection: &Connection, list: ListId) -> Result<(), Failed> {
    let found = connection
        .prepare_cached("SELECT 1 FROM record_lists WHERE id = ?1 AND patron_id IS NULL")
        .and_then(|mut statement| statement.exists([list.0]))
        .map_err(storage)?;
    if found {
        Ok(())
    } else {
        Err(refused(LibraryListRefusal::Unknown(list)))
    }
}

/// Refuses `name` when another library list has it, case aside (item 2).
fn name_free(
    connection: &Connection,
    name: &ListName,
    renamed: Option<ListId>,
) -> Result<(), Failed> {
    let mut statement = connection
        .prepare_cached("SELECT id, name FROM record_lists WHERE patron_id IS NULL")
        .map_err(storage)?;
    let lists = statement
        .query_map([], |row| {
            Ok((ListId(row.get(0)?), row.get::<_, String>(1)?))
        })
        .map_err(storage)?;
    for list in lists {
        let (id, stored) = list.map_err(storage)?;
        if Some(id) != renamed && name.same_as(&stored) {
            return Err(invalid(ListRefusal::NameTaken));
        }
    }
    Ok(())
}

/// Runs one of the `SET_*` updates on `list`, moving its version on.
fn touch(
    connection: &Connection,
    list: ListId,
    update: &'static str,
    value: impl rusqlite::ToSql,
) -> Result<(), Failed> {
    connection
        .prepare_cached(update)
        .and_then(|mut statement| statement.execute(params![list.0, value]))
        .map_err(storage)?;
    Ok(())
}

const SET_NAME: &str =
    "UPDATE record_lists SET name = ?2, row_version = row_version + 1 WHERE id = ?1";
const SET_SORT: &str =
    "UPDATE record_lists SET sort = ?2, row_version = row_version + 1 WHERE id = ?1";
const SET_PUBLISHED: &str =
    "UPDATE record_lists SET published = ?2, row_version = row_version + 1 WHERE id = ?1";

/// The list's entries changed at `at`.
fn changed(connection: &Connection, list: ListId, at: i64) -> Result<(), Failed> {
    connection
        .execute(
            "UPDATE record_lists SET changed_at = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![list.0, at],
        )
        .map_err(storage)?;
    Ok(())
}

/// `instances` added after what `list` holds, each once, refused whole when one does not
/// exist or the list would pass its limit (items 1 and 4).
fn add(
    connection: &Connection,
    list: ListId,
    instances: &[InstanceId],
    at: i64,
) -> Result<(), Failed> {
    let held = |instance: InstanceId| -> Result<bool, Failed> {
        connection
            .prepare_cached(
                "SELECT 1 FROM record_list_entries WHERE list_id = ?1 AND instance_id = ?2",
            )
            .and_then(|mut statement| statement.exists(params![list.0, instance.0]))
            .map_err(storage)
    };
    let mut new: Vec<InstanceId> = Vec::new();
    for &instance in instances {
        let exists = connection
            .prepare_cached("SELECT 1 FROM instances WHERE id = ?1")
            .and_then(|mut statement| statement.exists([instance.0]))
            .map_err(storage)?;
        if !exists {
            return Err(refused(LibraryListRefusal::UnknownInstance(instance)));
        }
        if !new.contains(&instance) && !held(instance)? {
            new.push(instance);
        }
    }
    if new.is_empty() {
        return Ok(());
    }
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM record_list_entries WHERE list_id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    entries_fit(usize::try_from(count).unwrap_or(usize::MAX), new.len()).map_err(invalid)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO record_list_entries (list_id, instance_id, added_at) VALUES (?1, ?2, ?3)",
        )
        .map_err(storage)?;
    for instance in new {
        insert
            .execute(params![list.0, instance.0, at])
            .map_err(storage)?;
    }
    changed(connection, list, at)
}

/// `instances` taken out of `list`; those it does not hold are passed over.
fn remove(
    connection: &Connection,
    list: ListId,
    instances: &[InstanceId],
    at: i64,
) -> Result<(), Failed> {
    let mut removed = 0;
    let mut delete = connection
        .prepare_cached("DELETE FROM record_list_entries WHERE list_id = ?1 AND instance_id = ?2")
        .map_err(storage)?;
    for instance in instances {
        removed += delete
            .execute(params![list.0, instance.0])
            .map_err(storage)?;
    }
    if removed == 0 {
        return Ok(());
    }
    changed(connection, list, at)
}

fn moment(seconds: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_second(seconds).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    })
}

fn sort(code: &str) -> rusqlite::Result<ListSort> {
    // The column's CHECK keeps the five codes; anything else is a damaged database.
    ListSort::from_code(code).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            format!("unknown list sort {code}").into(),
        )
    })
}

fn read_lists(connection: &Connection) -> rusqlite::Result<Vec<LibraryListLine>> {
    let mut statement = connection.prepare(
        "SELECT l.id, l.name, l.sort, l.published,
                (SELECT count(*) FROM record_list_entries e WHERE e.list_id = l.id)
         FROM record_lists l WHERE l.patron_id IS NULL
         ORDER BY l.name COLLATE NOCASE, l.id",
    )?;
    statement
        .query_map([], |row| {
            Ok(LibraryListLine {
                id: ListId(row.get(0)?),
                name: row.get(1)?,
                sort: sort(&row.get::<_, String>(2)?)?,
                published: row.get(3)?,
                entries: row.get(4)?,
            })
        })?
        .collect()
}

fn read_list(connection: &Connection, id: ListId) -> rusqlite::Result<Option<LibraryList>> {
    let Some((name, sort_code, published, created_at, changed_at)) = connection
        .query_row(
            "SELECT name, sort, published, created_at, changed_at FROM record_lists
             WHERE id = ?1 AND patron_id IS NULL",
            [id.0],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut statement = connection.prepare(
        "SELECT instance_id, added_at FROM record_list_entries WHERE list_id = ?1
         ORDER BY added_at DESC, id DESC",
    )?;
    let entries = statement
        .query_map([id.0], |row| {
            Ok(ListEntry {
                instance: InstanceId(row.get(0)?),
                added_at: moment(row.get(1)?)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(LibraryList {
        id,
        name,
        sort: sort(&sort_code)?,
        published,
        created_at: moment(created_at)?,
        changed_at: moment(changed_at)?,
        entries,
    }))
}

fn unavailable(error: &impl std::fmt::Display) -> LibraryListsError {
    LibraryListsError::Unavailable(error.to_string())
}

impl LibraryLists for ElzevirStore {
    fn library_lists(&self) -> Result<Vec<LibraryListLine>, LibraryListsError> {
        self.readers()
            .read(read_lists)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn library_list(&self, id: ListId) -> Result<Option<LibraryList>, LibraryListsError> {
        self.readers()
            .read(|connection| read_list(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_library_list(
        &self,
        actor: StaffId,
        command: LibraryListCommand,
    ) -> Result<LibraryListOutput, LibraryListsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::LibraryLists(command))
            .map_err(|error| match error {
                SubmitError::Busy => LibraryListsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::LibraryLists(output)) => Ok(output),
            Ok(_) => Err(LibraryListsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::LibraryLists(refusal))) => {
                Err(LibraryListsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
