// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists of values of the record templates on SQLite
//! (docs/specs/catalog/record-templates.md, items 22 and 23).

use elzevir_app::form_templates::{FormTemplateCommand, FormTemplateRefusal, KeptList, MAX_LISTS};
use elzevir_domain::value_list::{ValueList, ValueListId};
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::form_templates::{Outcome, refused};

/// Applies a change to the lists; any other command changes nothing here.
pub(crate) fn apply(connection: &Connection, command: &FormTemplateCommand) -> Outcome<()> {
    match command {
        FormTemplateCommand::AddList(list) => add(connection, list),
        FormTemplateCommand::SaveList {
            id,
            list,
            row_version,
        } => {
            let list = checked(connection, list, Some(*id))?;
            one(connection.execute(
                "UPDATE value_lists SET name = ?3, row_version = row_version + 1
                 WHERE id = ?1 AND row_version = ?2",
                params![id.0, row_version, list.name],
            ))?;
            Ok(write(connection, *id, &list)?)
        }
        FormTemplateCommand::DeleteList {
            id, row_version, ..
        } => {
            let users = users(connection, *id)?;
            if !users.is_empty() {
                return Err(refused(FormTemplateRefusal::ListInUse(users)));
            }
            one(connection.execute(
                "DELETE FROM value_lists WHERE id = ?1 AND row_version = ?2",
                params![id.0, row_version],
            ))
        }
        _ => Ok(()),
    }
}

/// Refuses a change that found no row of the version read.
fn one(changed: rusqlite::Result<usize>) -> Outcome<()> {
    match changed.map_err(StoreError::from)? {
        0 => Err(refused(FormTemplateRefusal::StaleList)),
        _ => Ok(()),
    }
}

fn add(connection: &Connection, list: &ValueList) -> Outcome<()> {
    let list = checked(connection, list, None)?;
    connection
        .execute("INSERT INTO value_lists (name) VALUES (?1)", [&list.name])
        .map_err(StoreError::from)?;
    let id = ValueListId(connection.last_insert_rowid());
    Ok(write(connection, id, &list)?)
}

/// `list` as it is kept, when no other one but `own` has its name.
fn checked(
    connection: &Connection,
    list: &ValueList,
    own: Option<ValueListId>,
) -> Outcome<ValueList> {
    let list = list
        .clone()
        .checked()
        .map_err(|problem| refused(problem.into()))?;
    let names = names(connection)?;
    if own.is_none() && names.len() >= MAX_LISTS {
        return Err(refused(FormTemplateRefusal::ListsFull));
    }
    let stored = names.iter().find(|(id, _)| own == Some(*id));
    let others = names.iter().filter(|(id, _)| own != Some(*id));
    let taken = elzevir_domain::names::taken(
        &list.name,
        stored.map(|(_, name)| name.as_str()),
        others.map(|(_, name)| name),
    );
    if taken {
        return Err(refused(FormTemplateRefusal::ListNameTaken(list.name)));
    }
    Ok(list)
}

fn names(connection: &Connection) -> Result<Vec<(ValueListId, String)>, StoreError> {
    let names = connection
        .prepare_cached("SELECT id, name FROM value_lists")?
        .query_map([], |row| Ok((ValueListId(row.get(0)?), row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(names)
}

/// The templates with a field that takes its values from `id`, in the library's order.
fn users(connection: &Connection, id: ValueListId) -> Result<Vec<String>, StoreError> {
    let users = connection
        .prepare_cached(
            "SELECT name FROM form_templates
             WHERE id IN (SELECT template_id FROM form_template_fields WHERE list_id = ?1)
             ORDER BY position",
        )?
        .query_map([id.0], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(users)
}

/// Whether the library has the list `id`.
pub(crate) fn is_there(connection: &Connection, id: ValueListId) -> Result<bool, StoreError> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM value_lists WHERE id = ?1)",
        [id.0],
        |row| row.get(0),
    )?)
}

/// Writes the values of `list` over what `id` had.
fn write(connection: &Connection, id: ValueListId, list: &ValueList) -> Result<(), StoreError> {
    connection.execute("DELETE FROM value_list_values WHERE list_id = ?1", [id.0])?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO value_list_values (list_id, position, value) VALUES (?1, ?2, ?3)",
    )?;
    for (value, position) in list.values.iter().zip(1_i64..) {
        insert.execute(params![id.0, position, value])?;
    }
    Ok(())
}

/// Every list, by name.
pub(crate) fn read(connection: &Connection) -> Result<Vec<KeptList>, StoreError> {
    let mut lists = connection
        .prepare_cached("SELECT id, name, row_version FROM value_lists")?
        .query_map([], |row| {
            Ok(KeptList {
                id: ValueListId(row.get(0)?),
                list: ValueList {
                    name: row.get(1)?,
                    values: Vec::new(),
                },
                row_version: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut values = connection.prepare_cached(
        "SELECT value FROM value_list_values WHERE list_id = ?1 ORDER BY position",
    )?;
    for kept in &mut lists {
        kept.list.values = values
            .query_map([kept.id.0], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
    }
    lists.sort_by_cached_key(|kept| elzevir_app::listing::sort_key(&kept.list.name));
    Ok(lists)
}
