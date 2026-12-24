// SPDX-License-Identifier: GPL-3.0-or-later
//! Each staff account's interface preferences on SQLite
//! (docs/specs/interface/account-preferences.md, items 2 and 3).

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{StaffDirectoryError, StaffId};
use elzevir_app::staff_preferences::{
    Density, OpeningView, Preferences, PreferencesError, PreferencesSaved, StaffPreferences,
    StoredPreferences,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// Replaces the account's preferences, when the form was drawn from the ones stored now.
pub(crate) fn save(
    tx: &WriteTx<'_>,
    saved: &PreferencesSaved,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let stored = stored(connection, saved.staff.0).map_err(StoreError::from)?;
    if stored.revision != saved.replaces {
        return Err(CommandFailed::Rejected(WriteRefusal::PreferencesChanged));
    }
    let chosen = &saved.preferences;
    connection
        .execute(
            "INSERT INTO staff_preferences
                 (staff_id, revision, first_screen, density, opening_view)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (staff_id) DO UPDATE SET
                 revision = excluded.revision,
                 first_screen = excluded.first_screen,
                 density = excluded.density,
                 opening_view = excluded.opening_view",
            params![
                saved.staff.0,
                stored.revision + 1,
                chosen.first_screen,
                chosen.density.map(Density::as_str),
                chosen.opening_view.map(OpeningView::as_str),
            ],
        )
        .map_err(StoreError::from)?;
    Ok(WriteOutput::PreferencesSaved)
}

/// The account's row; the default when it never saved one.
fn stored(connection: &Connection, staff: i64) -> Result<StoredPreferences, rusqlite::Error> {
    connection
        .query_row_cached(
            "SELECT revision, first_screen, density, opening_view
             FROM staff_preferences WHERE staff_id = ?1",
            [staff],
            |row| {
                // The table's checks keep every other name out, so none is lost here.
                let named = |column| row.get::<_, Option<String>>(column);
                Ok(StoredPreferences {
                    revision: row.get(0)?,
                    preferences: Preferences {
                        first_screen: named(1)?,
                        density: named(2)?.as_deref().and_then(Density::parse),
                        opening_view: named(3)?.as_deref().and_then(OpeningView::parse),
                    },
                })
            },
        )
        .optional()
        .map(Option::unwrap_or_default)
}

impl StaffPreferences for ElzevirStore {
    fn preferences(&self, staff: StaffId) -> Result<StoredPreferences, StaffDirectoryError> {
        self.readers()
            .read(|connection| stored(connection, staff.0).map_err(StoreError::from))
            .map_err(|error| StaffDirectoryError(error.to_string()))
    }

    fn save_preferences(&self, saved: PreferencesSaved) -> Result<(), PreferencesError> {
        // The account sends its own choices, so the audit log names it as the actor.
        let pending = self
            .submit_as(
                saved.staff.0,
                WriteCommand::Staff(StaffCommand::Preferences(saved)),
            )
            .map_err(|error| StaffDirectoryError(error.to_string()))?;
        match pending.wait() {
            Ok(_recorded) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::PreferencesChanged)) => {
                Err(PreferencesError::Changed)
            }
            Err(failure) => Err(StaffDirectoryError(failure.to_string()).into()),
        }
    }
}
