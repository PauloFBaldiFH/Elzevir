// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of Instances on SQLite (docs/specs/opac/lists.md, items 1 to 5 and 8 to 13): the
//! library's lists, which staff fill and publish in the OPAC.
//!
//! A list's name is checked by [`ListName`]; this module checks it against the other lists
//! of its group and counts entries in the command's transaction, so two staff members
//! cannot pass a limit together.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::record_lists::{
    LibraryList, LibraryListChange, LibraryListCommand, LibraryListLine, LibraryListOutput,
    LibraryListRefusal, LibraryLists, LibraryListsError, ListEntry, ListId, list_mark,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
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
        LibraryListChange::Rename { list, name, read } => {
            known(connection, *list)?;
            as_read(connection, *list, read.as_ref())?;
            name_free(connection, name, Some(*list))?;
            touch(connection, *list, SET_NAME, name.as_str())?;
            LibraryListOutput::Saved(*list)
        }
        LibraryListChange::SetSort { list, sort, read } => {
            known(connection, *list)?;
            as_read(connection, *list, read.as_ref())?;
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
            remove_entries(connection, *list, instances, at).map_err(storage)?;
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

/// Refuses a change of the name or the sort of `list` when they are not what the form had
/// `read` any more.
fn as_read(connection: &Connection, list: ListId, read: Option<&ReadMark>) -> Result<(), Failed> {
    crate::read_marks::unchanged(
        read,
        || {
            let sql = "SELECT name, sort FROM record_lists WHERE id = ?1";
            connection.query_row(sql, [list.0], |row| {
                let (name, sort): (String, String) = (row.get(0)?, row.get(1)?);
                Ok(ListSort::from_code(&sort).map(|sort| list_mark(&name, sort)))
            })
        },
        LibraryListRefusal::Stale,
    )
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
pub(crate) fn touch(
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

pub(crate) const SET_NAME: &str =
    "UPDATE record_lists SET name = ?2, row_version = row_version + 1 WHERE id = ?1";
pub(crate) const SET_SORT: &str =
    "UPDATE record_lists SET sort = ?2, row_version = row_version + 1 WHERE id = ?1";
const SET_PUBLISHED: &str =
    "UPDATE record_lists SET published = ?2, row_version = row_version + 1 WHERE id = ?1";

/// The list's entries changed at `at`.
fn changed(connection: &Connection, list: ListId, at: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE record_lists SET changed_at = ?2, row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute(params![list.0, at])?;
    Ok(())
}

/// Why entries could not be added (item 1 and 4).
pub(crate) enum EntriesFailed {
    /// Storage failed.
    Storage(rusqlite::Error),
    /// No Instance that may be added has this number.
    UnknownInstance(InstanceId),
    /// The list would pass its limit.
    Full(ListRefusal),
}

impl From<rusqlite::Error> for EntriesFailed {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

/// Who adds entries to a list, and when.
pub(crate) struct Adding {
    /// The list.
    pub(crate) list: ListId,
    /// When.
    pub(crate) at: i64,
    /// The patron who adds them, on a patron list (item 1).
    pub(crate) added_by: Option<PatronId>,
    /// Whether only Instances the OPAC shows may be added, as for a patron (item 19).
    pub(crate) shown_only: bool,
}

/// `instances` added after what the list holds, each once, refused whole when one does
/// not exist (or, for a patron, is hidden from the OPAC) or the list would pass its limit
/// (items 1, 4 and 19).
pub(crate) fn add_entries(
    connection: &Connection,
    adding: &Adding,
    instances: &[InstanceId],
) -> Result<(), EntriesFailed> {
    let list = adding.list;
    let mut new: Vec<InstanceId> = Vec::new();
    for &instance in instances {
        let exists = connection
            .prepare_cached(
                "SELECT 1 FROM instances WHERE id = ?1 AND (?2 = 0
                    OR NOT EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = ?1))",
            )?
            .exists(params![instance.0, adding.shown_only])?;
        if !exists {
            return Err(EntriesFailed::UnknownInstance(instance));
        }
        let held = connection
            .prepare_cached(
                "SELECT 1 FROM record_list_entries WHERE list_id = ?1 AND instance_id = ?2",
            )?
            .exists(params![list.0, instance.0])?;
        if !new.contains(&instance) && !held {
            new.push(instance);
        }
    }
    if new.is_empty() {
        return Ok(());
    }
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM record_list_entries WHERE list_id = ?1",
        [list.0],
        |row| row.get(0),
    )?;
    entries_fit(usize::try_from(count).unwrap_or(usize::MAX), new.len())
        .map_err(EntriesFailed::Full)?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO record_list_entries (list_id, instance_id, added_at, added_by)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    let added_by = adding.added_by.map(|patron| patron.0);
    for instance in new {
        insert.execute(params![list.0, instance.0, adding.at, added_by])?;
    }
    Ok(changed(connection, list, adding.at)?)
}

fn add(
    connection: &Connection,
    list: ListId,
    instances: &[InstanceId],
    at: i64,
) -> Result<(), Failed> {
    let adding = Adding {
        list,
        at,
        added_by: None,
        shown_only: false,
    };
    add_entries(connection, &adding, instances).map_err(|failed| match failed {
        EntriesFailed::Storage(error) => storage(error),
        EntriesFailed::UnknownInstance(instance) => {
            refused(LibraryListRefusal::UnknownInstance(instance))
        }
        EntriesFailed::Full(refusal) => invalid(refusal),
    })
}

/// `instances` taken out of `list`; those it does not hold are passed over.
pub(crate) fn remove_entries(
    connection: &Connection,
    list: ListId,
    instances: &[InstanceId],
    at: i64,
) -> rusqlite::Result<()> {
    let mut removed = 0;
    let mut delete = connection.prepare_cached(
        "DELETE FROM record_list_entries WHERE list_id = ?1 AND instance_id = ?2",
    )?;
    for instance in instances {
        removed += delete.execute(params![list.0, instance.0])?;
    }
    if removed == 0 {
        return Ok(());
    }
    changed(connection, list, at)
}

pub(crate) fn moment(seconds: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_second(seconds).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    })
}

pub(crate) fn sort(code: &str) -> rusqlite::Result<ListSort> {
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
    let entries = entries(connection, id)?;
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

/// The entries of list `id`, the one added last first.
pub(crate) fn entries(connection: &Connection, id: ListId) -> rusqlite::Result<Vec<ListEntry>> {
    let mut statement = connection.prepare_cached(
        "SELECT instance_id, added_at FROM record_list_entries WHERE list_id = ?1
         ORDER BY added_at DESC, id DESC",
    )?;
    statement
        .query_map([id.0], |row| {
            Ok(ListEntry {
                instance: InstanceId(row.get(0)?),
                added_at: moment(row.get(1)?)?,
            })
        })?
        .collect()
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
