// SPDX-License-Identifier: GPL-3.0-or-later
//! The profiles of a kind of library applied to this one, on `SQLite`
//! (docs/specs/operations/library-profiles.md, items 9 to 22).

use elzevir_app::circulation_settings::CirculationSettingsRefusal as Refusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::library_profiles::{
    Applied, OpenFines, ProfileApplication, ProfileChange, charges, undoable,
};
use elzevir_data::RuleKind;
use elzevir_domain::account::DebitType;
use elzevir_domain::circulation_rules::RuleScopeKey;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::circulation_settings::{refused, saved_value, stored, write};
use crate::{CommandFailed, StoreError};

type Written = Result<(), CommandFailed<WriteRefusal>>;

/// Applies `profile` over the values its changes say were there.
pub(crate) fn apply(
    connection: &Connection,
    (profile, origin): (Applied, bool),
    changes: &[ProfileChange],
    at: jiff::Timestamp,
) -> Written {
    change(connection, changes)?;
    let logged = serde_json::to_string(changes).map_err(StoreError::from)?;
    connection
        .execute(
            "INSERT INTO library_profile_applications (profile, origin, applied_at, changes)
             VALUES (?1, ?2, ?3, ?4)",
            params![profile.key(), origin, at.to_string(), logged],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Undoes the application `id`, the last one: each of `changes` gives back what it
/// replaced, and what it leaves out stays.
pub(crate) fn undo(
    connection: &Connection,
    (id, profile): (i64, Applied),
    changes: &[ProfileChange],
    at: jiff::Timestamp,
) -> Written {
    let applications = read(connection).map_err(StoreError::from)?;
    let last = undoable(&applications)
        .filter(|last| last.id == id && last.profile == profile)
        .filter(|last| {
            let own = |change: &ProfileChange| last.changes.contains(&change.reversed());
            changes.iter().all(own)
        });
    if last.is_none() {
        return Err(refused(Refusal::NotUndoable));
    }
    change(connection, changes)?;
    mark_undone(connection, id, at).map_err(StoreError::from)?;
    Ok(())
}

fn mark_undone(connection: &Connection, id: i64, at: jiff::Timestamp) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE library_profile_applications SET undone_at = ?2 WHERE id = ?1",
        params![id, at.to_string()],
    )
}

/// Writes every change, or none: each must find what the person read.
fn change(connection: &Connection, changes: &[ProfileChange]) -> Written {
    for change in changes {
        match change {
            ProfileChange::Choice {
                choice,
                before,
                after,
            } => {
                let now = saved_value(connection, *choice).map_err(StoreError::from)?;
                if now != stored(*choice, before.clone()) {
                    return Err(refused(Refusal::Stale));
                }
                write(connection, *choice, after.clone(), None)?;
            }
            ProfileChange::Rule {
                rule,
                scope,
                before,
                ..
            } => {
                if rule_at(connection, rule, *scope).map_err(StoreError::from)? != *before {
                    return Err(refused(Refusal::Stale));
                }
                write_rule(connection, rule, change)?;
            }
        }
    }
    Ok(())
}

/// Writes a rule through the checks every rule goes through.
fn write_rule(connection: &Connection, rule: &str, change: &ProfileChange) -> Written {
    let Some((kind, change)) = RuleKind::from_koha_name(rule).zip(change.as_rule()) else {
        return Err(refused(Refusal::Stale));
    };
    match crate::circulation_rules::set_rules(connection, &change) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(_)) => Err(refused(Refusal::ProfileRule(kind))),
        Err(failure) => Err(failure),
    }
}

/// The rule saved for exactly `scope`.
fn rule_at(
    connection: &Connection,
    rule: &str,
    scope: RuleScopeKey,
) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT value FROM circulation_rules
              WHERE kind = ?1 AND branch_id IS ?2 AND category_id IS ?3 AND policy_id IS ?4",
            params![
                rule,
                scope.branch.map(|branch| branch.0),
                scope.category.map(|category| category.0),
                scope.policy.map(|policy| policy.0),
            ],
            |row| row.get(0),
        )
        .optional()
}

/// The overdue fines still owed, by how many patrons, and whether a rule charges one
/// (item 31).
pub(crate) fn open_fines(connection: &Connection) -> rusqlite::Result<OpenFines> {
    let mut charged = false;
    let mut values = connection
        .prepare_cached("SELECT DISTINCT value FROM circulation_rules WHERE kind = ?1")?;
    for value in values.query_map([RuleKind::Fine.koha_name()], |row| row.get::<_, String>(0))? {
        charged |= charges(&value?);
    }
    connection.query_row(
        "SELECT count(*), count(DISTINCT patron_id) FROM account_lines
          WHERE debit_type = ?1 AND outstanding > 0",
        [DebitType::Overdue.code()],
        |row| {
            Ok(OpenFines {
                fines: row.get::<_, i64>(0)?.unsigned_abs(),
                patrons: row.get::<_, i64>(1)?.unsigned_abs(),
                charged,
            })
        },
    )
}

/// Takes out the choices of the profile the installation applied, which a library that
/// comes from Koha did not make (item 21). A choice with another value since is the
/// library's own and stays. Once done, there is nothing more to take out.
pub(crate) fn forget_origin(connection: &Connection) -> Result<(), StoreError> {
    for application in read(connection)? {
        if !application.origin || application.undone.is_some() {
            continue;
        }
        for change in &application.changes {
            if let ProfileChange::Choice { choice, after, .. } = change
                && saved_value(connection, *choice)? == stored(*choice, after.clone())
            {
                write(connection, *choice, None, None)?;
            }
        }
        // The switch has no time of its own to give; the log has when it ran.
        mark_undone(connection, application.id, application.at)?;
    }
    Ok(())
}

/// Every application, oldest first.
pub(crate) fn read(connection: &Connection) -> rusqlite::Result<Vec<ProfileApplication>> {
    let invalid = |column, error: Box<dyn std::error::Error + Send + Sync>| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error)
    };
    let mut statement = connection.prepare_cached(
        "SELECT id, profile, origin, applied_at, changes, undone_at
           FROM library_profile_applications ORDER BY id",
    )?;
    let rows = statement.query_map([], |row| {
        let time = |column: usize, text: String| {
            text.parse::<jiff::Timestamp>()
                .map_err(|error| invalid(column, error.into()))
        };
        let Some(profile) = Applied::from_key(&row.get::<_, String>(1)?) else {
            // A profile this program does not know came from a newer one.
            return Ok(None);
        };
        let changes: String = row.get(4)?;
        Ok(Some(ProfileApplication {
            id: row.get(0)?,
            profile,
            origin: row.get(2)?,
            at: time(3, row.get(3)?)?,
            changes: serde_json::from_str(&changes).map_err(|error| invalid(4, error.into()))?,
            undone: row
                .get::<_, Option<String>>(5)?
                .map(|text| time(5, text))
                .transpose()?,
        }))
    })?;
    rows.filter_map(Result::transpose).collect()
}
