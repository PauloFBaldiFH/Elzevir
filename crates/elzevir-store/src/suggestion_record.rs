// SPDX-License-Identifier: GPL-3.0-or-later
//! One purchase suggestion as the staff open and save it, and the staff who may manage
//! it, on SQLite (docs/specs/acquisitions/suggestions.md, items 18 and 19).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::purchase_suggestions::{SuggestionId, SuggestionRefusal};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::suggestion_record::{
    ManagerChoice, StaffMark, SuggestionRecord, SuggestionUpdate,
};
use elzevir_app::suggestion_worklist::WorklistPatron;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::CommandFailed;
use crate::purchase_suggestions::{COLUMNS, refused, storage, suggestion_of};

/// The staff accounts that may manage suggestions: active, with the permission.
const MANAGERS: &str = "SELECT a.id, a.login FROM staff_accounts a
     JOIN staff_permissions p ON p.staff_id = a.id AND p.permission = ?1
     WHERE NOT EXISTS (SELECT 1 FROM disabled_staff d WHERE d.staff_id = a.id)";

/// Refuses a manager that is no active account with the purchase suggestions permission;
/// no manager is always accepted (item 19).
///
/// Koha: `suggestion/suggestion.pl`, `manager_not_enough_permissions`.
pub(crate) fn check_manager(
    connection: &Connection,
    manager: Option<StaffId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(manager) = manager else {
        return Ok(());
    };
    let found = connection
        .query_row(
            &format!("{MANAGERS} AND a.id = ?2"),
            params![Permission::PurchaseSuggestions.as_str(), manager.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    match found {
        Some(()) => Ok(()),
        None => Err(refused(SuggestionRefusal::UnknownManager)),
    }
}

/// Saves a suggestion from its page: every field of item 1, the staff note and the
/// manager, with the day and account of the change (item 18).
///
/// Koha: `suggestion/suggestion.pl` (`cud-save` of an existing suggestion), which sets
/// `lastmodificationdate` and `lastmodificationby`.
pub(crate) fn update(
    connection: &Connection,
    actor: Option<i64>,
    update: &SuggestionUpdate,
) -> Result<(), CommandFailed<WriteRefusal>> {
    crate::read_marks::unchanged(
        update.read.as_ref(),
        || record(connection, update.id).map(|stored| stored.as_ref().map(SuggestionRecord::mark)),
        SuggestionRefusal::Stale,
    )?;
    let fields = &update.fields;
    if let Some(branch) = fields.branch
        && connection
            .query_row("SELECT 1 FROM branches WHERE id = ?1", [branch.0], |_| {
                Ok(())
            })
            .optional()
            .map_err(storage)?
            .is_none()
    {
        return Err(refused(SuggestionRefusal::UnknownBranch));
    }
    check_manager(connection, update.manager)?;
    let changed = connection
        .execute(
            "UPDATE suggestions SET title = ?2, author = ?3, publisher = ?4, place = ?5,
                 series = ?6, isbn = ?7, year = ?8, quantity = ?9, format = ?10,
                 reader_reason = ?11, note = ?12, branch_id = ?13, staff_note = ?14,
                 manager_id = ?15, changed_on = ?16, changed_by = ?17
             WHERE id = ?1",
            params![
                update.id.0,
                fields.title,
                fields.author,
                fields.publisher,
                fields.place,
                fields.series,
                fields.isbn,
                fields.year,
                fields.quantity,
                fields.format,
                fields.reason,
                fields.note,
                fields.branch.map(|branch| branch.0),
                update.staff_note,
                update.manager.map(|manager| manager.0),
                update.today.to_string(),
                actor,
            ],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(refused(SuggestionRefusal::UnknownSuggestion));
    }
    match &update.cost {
        Some(cost) => {
            crate::suggestion_costs::write(connection, actor, update.id, cost, fields.quantity)
        }
        None => Ok(()),
    }
}

/// A day column and the login of its account column, when the day is set.
fn mark(row: &rusqlite::Row<'_>, day: usize) -> rusqlite::Result<Option<StaffMark>> {
    let Some(on) = row.get::<_, Option<String>>(day)? else {
        return Ok(None);
    };
    let on = on.parse::<Date>().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(day, Type::Text, Box::new(error))
    })?;
    Ok(Some(StaffMark {
        on,
        by: row.get(day + 1)?,
    }))
}

/// A suggestion with what only the staff see of it (item 18).
pub(crate) fn record(
    connection: &Connection,
    id: SuggestionId,
) -> rusqlite::Result<Option<SuggestionRecord>> {
    let Some(suggestion) = connection
        .query_row(
            &format!("SELECT {COLUMNS} WHERE id = ?1"),
            [id.0],
            suggestion_of,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let cost = crate::suggestion_costs::read(connection, id)?;
    connection
        .query_row(
            "SELECT p.id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber, created.login,
                    s.managed_on, managed.login, s.accepted_on, accepted.login,
                    s.rejected_on, rejected.login, s.changed_on, changed.login,
                    s.manager_id, s.staff_note
             FROM suggestions s
             LEFT JOIN patrons p ON p.id = s.patron_id
             LEFT JOIN staff_accounts created ON created.id = s.created_by
             LEFT JOIN staff_accounts managed ON managed.id = s.managed_by
             LEFT JOIN staff_accounts accepted ON accepted.id = s.accepted_by
             LEFT JOIN staff_accounts rejected ON rejected.id = s.rejected_by
             LEFT JOIN staff_accounts changed ON changed.id = s.changed_by
             WHERE s.id = ?1",
            [id.0],
            |row| {
                let patron = match row.get::<_, Option<i64>>(0)? {
                    Some(patron) => Some(WorklistPatron {
                        id: PatronId(patron),
                        surname: row.get(1)?,
                        first_name: row.get(2)?,
                        card: row.get(3)?,
                    }),
                    None => None,
                };
                Ok(SuggestionRecord {
                    suggestion,
                    patron,
                    created_by: row.get(4)?,
                    managed: mark(row, 5)?,
                    accepted: mark(row, 7)?,
                    rejected: mark(row, 9)?,
                    changed: mark(row, 11)?,
                    manager: row.get::<_, Option<i64>>(13)?.map(StaffId),
                    staff_note: row.get(14)?,
                    cost,
                })
            },
        )
        .optional()
}

/// The staff accounts that may manage suggestions, by login (item 19).
pub(crate) fn managers(connection: &Connection) -> rusqlite::Result<Vec<ManagerChoice>> {
    let mut statement = connection.prepare_cached(&format!("{MANAGERS} ORDER BY a.login"))?;
    statement
        .query_map([Permission::PurchaseSuggestions.as_str()], |row| {
            Ok(ManagerChoice {
                id: StaffId(row.get(0)?),
                login: row.get(1)?,
            })
        })?
        .collect()
}
