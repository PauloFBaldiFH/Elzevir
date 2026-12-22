// SPDX-License-Identifier: GPL-3.0-or-later
//! Each staff account's own navigation on SQLite
//! (docs/specs/interface/personal-navigation.md, items 7 and 8).

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{StaffDirectoryError, StaffId};
use elzevir_app::staff_navigation::{
    Navigation, NavigationError, NavigationSaved, Pin, StaffNavigations, StoredNavigation,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// Replaces the account's choices, when the form was drawn from the ones stored now.
pub(crate) fn save(
    tx: &WriteTx<'_>,
    saved: &NavigationSaved,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let staff = saved.staff.0;
    let revision = revision(connection, staff).map_err(StoreError::from)?;
    if revision != saved.replaces {
        return Err(CommandFailed::Rejected(WriteRefusal::NavigationChanged));
    }
    replace(connection, staff, revision + 1, &saved.navigation).map_err(StoreError::from)?;
    Ok(WriteOutput::NavigationSaved)
}

fn replace(
    connection: &Connection,
    staff: i64,
    revision: i64,
    navigation: &Navigation,
) -> Result<(), rusqlite::Error> {
    connection.execute(
        "INSERT INTO staff_navigation (staff_id, revision) VALUES (?1, ?2)
         ON CONFLICT (staff_id) DO UPDATE SET revision = excluded.revision",
        [staff, revision],
    )?;
    connection.execute("DELETE FROM staff_pins WHERE staff_id = ?1", [staff])?;
    connection.execute("DELETE FROM staff_hub_order WHERE staff_id = ?1", [staff])?;
    for (position, pin) in (1_i64..).zip(navigation.pins()) {
        connection.execute(
            "INSERT INTO staff_pins (staff_id, position, screen, letter) VALUES (?1, ?2, ?3, ?4)",
            params![
                staff,
                position,
                pin.screen,
                pin.letter.map(|letter| letter.to_string())
            ],
        )?;
    }
    for (position, hub) in (1_i64..).zip(navigation.hubs()) {
        connection.execute(
            "INSERT INTO staff_hub_order (staff_id, position, hub) VALUES (?1, ?2, ?3)",
            params![staff, position, hub],
        )?;
    }
    Ok(())
}

/// How many times the account saved; 0 when it never did.
fn revision(connection: &Connection, staff: i64) -> Result<i64, rusqlite::Error> {
    connection
        .query_row_cached(
            "SELECT revision FROM staff_navigation WHERE staff_id = ?1",
            [staff],
            |row| row.get(0),
        )
        .optional()
        .map(Option::unwrap_or_default)
}

fn stored(connection: &Connection, staff: i64) -> Result<(i64, Vec<Pin>, Vec<String>), StoreError> {
    let revision = revision(connection, staff)?;
    if revision == 0 {
        return Ok((0, Vec::new(), Vec::new()));
    }
    let pins = connection
        .prepare_cached(
            "SELECT screen, letter FROM staff_pins WHERE staff_id = ?1 ORDER BY position",
        )?
        .query_map([staff], |row| {
            Ok(Pin {
                screen: row.get(0)?,
                letter: row
                    .get::<_, Option<String>>(1)?
                    .and_then(|letter| letter.chars().next()),
            })
        })?
        .collect::<Result<_, _>>()?;
    let hubs = connection
        .prepare_cached("SELECT hub FROM staff_hub_order WHERE staff_id = ?1 ORDER BY position")?
        .query_map([staff], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok((revision, pins, hubs))
}

impl StaffNavigations for ElzevirStore {
    fn navigation(&self, staff: StaffId) -> Result<StoredNavigation, StaffDirectoryError> {
        let unavailable = |error: String| StaffDirectoryError(error);
        let (revision, pins, hubs) = self
            .readers()
            .read(|connection| stored(connection, staff.0))
            .map_err(|error| unavailable(error.to_string()))?;
        let navigation =
            Navigation::new(pins, hubs).map_err(|problem| unavailable(problem.to_string()))?;
        Ok(StoredNavigation {
            revision,
            navigation,
        })
    }

    fn save_navigation(&self, saved: NavigationSaved) -> Result<(), NavigationError> {
        // The account sends its own choices, so the audit log names it as the actor.
        let pending = self
            .submit_as(
                saved.staff.0,
                WriteCommand::Staff(StaffCommand::Navigation(saved)),
            )
            .map_err(|error| StaffDirectoryError(error.to_string()))?;
        match pending.wait() {
            Ok(_recorded) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::NavigationChanged)) => {
                Err(NavigationError::Changed)
            }
            Err(failure) => Err(StaffDirectoryError(failure.to_string()).into()),
        }
    }
}
