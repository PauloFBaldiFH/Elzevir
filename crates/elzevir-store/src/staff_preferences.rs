// SPDX-License-Identifier: GPL-3.0-or-later
//! Each staff account's interface preferences on SQLite
//! (docs/specs/interface/account-preferences.md, items 2, 3 and 20).

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::search_combination::{CombinationUsed, SearchCombination};
use elzevir_app::staff::{StaffDirectoryError, StaffId};
use elzevir_app::staff_preferences::{
    Density, ListView, ListViewSaved, ListViews, OpeningView, Preferences, PreferencesError,
    PreferencesSaved, Sound, StaffPreferences, StoredPreferences,
};
use elzevir_domain::language::Language;
use elzevir_domain::staff_policy::FirstWeekday;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// Adds the columns of the language and the sound, each when the table lacks it, so that a
/// step run again changes nothing. The column takes silence too, for an account that wants it in a
/// library whose accounts start with sounds.
pub(crate) fn add_language_and_sound(connection: &Connection) -> rusqlite::Result<()> {
    for (column, sql) in [
        (
            "language",
            "ALTER TABLE staff_preferences ADD COLUMN language TEXT",
        ),
        (
            "sound",
            "ALTER TABLE staff_preferences ADD COLUMN sound TEXT
                 CHECK (sound IN ('silence', 'attention', 'every'))",
        ),
    ] {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_preferences') WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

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
                 (staff_id, revision, first_screen, density, opening_view, language, sound,
                  first_weekday, own_branch_items)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (staff_id) DO UPDATE SET
                 revision = excluded.revision,
                 first_screen = excluded.first_screen,
                 density = excluded.density,
                 opening_view = excluded.opening_view,
                 language = excluded.language,
                 sound = excluded.sound,
                 first_weekday = excluded.first_weekday,
                 own_branch_items = excluded.own_branch_items",
            params![
                saved.staff.0,
                stored.revision + 1,
                chosen.first_screen,
                chosen.density.map(Density::as_str),
                chosen.opening_view.map(OpeningView::as_str),
                chosen.language.map(Language::tag),
                chosen.sound.map(Sound::as_str),
                chosen.first_weekday.map(FirstWeekday::koha_name),
                chosen.own_branch_items,
            ],
        )
        .map_err(StoreError::from)?;
    // "Back to the standard" forgets the fields of the last search too.
    if *chosen == Preferences::default() {
        connection
            .execute(
                "DELETE FROM staff_search_combinations WHERE staff_id = ?1",
                [saved.staff.0],
            )
            .map_err(StoreError::from)?;
    }
    Ok(WriteOutput::PreferencesSaved)
}

/// Replaces how the account sees one list; a list seen as everyone sees it keeps no row.
pub(crate) fn save_list(
    tx: &WriteTx<'_>,
    saved: &ListViewSaved,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    replace_list(tx.connection(), saved).map_err(StoreError::from)?;
    Ok(WriteOutput::PreferencesSaved)
}

fn replace_list(connection: &Connection, saved: &ListViewSaved) -> Result<(), rusqlite::Error> {
    let of_list = params![saved.staff.0, saved.list];
    // Its columns go with it.
    connection.execute(
        "DELETE FROM staff_list_views WHERE staff_id = ?1 AND list = ?2",
        of_list,
    )?;
    if saved.view == ListView::default() {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO staff_list_views (staff_id, list, opens_in) VALUES (?1, ?2, ?3)",
        params![saved.staff.0, saved.list, saved.view.order],
    )?;
    let mut hide = connection.prepare_cached(
        "INSERT INTO staff_list_hidden_columns (staff_id, list, column_key) VALUES (?1, ?2, ?3)",
    )?;
    for column in &saved.view.hidden {
        hide.execute(params![saved.staff.0, saved.list, column])?;
    }
    Ok(())
}

/// Every list the account changed.
fn lists(connection: &Connection, staff: i64) -> Result<ListViews, rusqlite::Error> {
    let mut views = ListViews::new();
    let mut read = connection.prepare_cached(
        "SELECT view.list, view.opens_in, hidden.column_key
         FROM staff_list_views AS view
         LEFT JOIN staff_list_hidden_columns AS hidden
             ON hidden.staff_id = view.staff_id AND hidden.list = view.list
         WHERE view.staff_id = ?1",
    )?;
    let mut rows = read.query([staff])?;
    while let Some(row) = rows.next()? {
        let view = views.entry(row.get(0)?).or_default();
        view.order = row.get(1)?;
        view.hidden.extend(row.get::<_, Option<String>>(2)?);
    }
    Ok(views)
}

/// Stores the combination of fields the account last searched by.
pub(crate) fn keep_combination(
    tx: &WriteTx<'_>,
    used: &CombinationUsed,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    tx.connection()
        .execute(
            "INSERT INTO staff_search_combinations (staff_id, combination) VALUES (?1, ?2)
             ON CONFLICT (staff_id) DO UPDATE SET combination = excluded.combination",
            params![used.staff.0, used.combination.written()],
        )
        .map_err(StoreError::from)?;
    Ok(WriteOutput::SearchCombinationKept)
}

/// The account's row; the default when it never saved one.
fn stored(connection: &Connection, staff: i64) -> Result<StoredPreferences, rusqlite::Error> {
    connection
        .query_row_cached(
            "SELECT revision, first_screen, density, opening_view, language, sound,
                    first_weekday, own_branch_items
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
                        // A language that a later version no longer has is the library's.
                        language: named(4)?.as_deref().and_then(Language::from_tag),
                        sound: named(5)?.as_deref().and_then(Sound::parse),
                        first_weekday: named(6)?.as_deref().and_then(FirstWeekday::from_koha),
                        own_branch_items: row.get(7)?,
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
    fn list_views(&self, staff: StaffId) -> Result<ListViews, StaffDirectoryError> {
        self.readers()
            .read(|connection| lists(connection, staff.0).map_err(StoreError::from))
            .map_err(|error| StaffDirectoryError(error.to_string()))
    }

    fn save_list_view(&self, saved: ListViewSaved) -> Result<(), StaffDirectoryError> {
        let failed = |error: String| StaffDirectoryError(error);
        self.submit_as(
            saved.staff.0,
            WriteCommand::Staff(StaffCommand::ListView(saved)),
        )
        .map_err(|error| failed(error.to_string()))?
        .wait()
        .map(|_recorded| ())
        .map_err(|error| failed(error.to_string()))
    }

    fn last_combination(
        &self,
        staff: StaffId,
    ) -> Result<Option<SearchCombination>, StaffDirectoryError> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row_cached(
                        "SELECT combination FROM staff_search_combinations WHERE staff_id = ?1",
                        [staff.0],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(StoreError::from)
            })
            // One that a later version wrote is as good as none.
            .map(|written| written.and_then(|written| SearchCombination::parse(&written).ok()))
            .map_err(|error| StaffDirectoryError(error.to_string()))
    }

    fn keep_combination(&self, used: CombinationUsed) -> Result<(), StaffDirectoryError> {
        self.submit_as(
            used.staff.0,
            WriteCommand::Staff(StaffCommand::SearchCombination(used)),
        )
        .map_err(|error| StaffDirectoryError(error.to_string()))?
        .wait()
        .map(drop)
        .map_err(|error| StaffDirectoryError(error.to_string()))
    }
}
