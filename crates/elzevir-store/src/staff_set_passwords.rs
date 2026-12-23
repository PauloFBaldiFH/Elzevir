// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose OPAC password the staff set and the patron has not changed yet, on `SQLite`
//! (docs/specs/opac/patron-account.md, items 84 to 90).

use elzevir_app::circulation_settings::Impact;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, params};

/// Adds the mark of such a password and the choice about it, each column only when missing
/// (schema.rs, `STAFF_PASSWORDS_VERSION`). Nothing says who set the passwords already there,
/// so none of them gets the mark.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_settings::add_staff_password_column(connection)?;
    let has: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patrons')
                         WHERE name = 'password_set_by_staff')",
        [],
        |row| row.get(0),
    )?;
    if !has {
        connection.execute_batch(
            "ALTER TABLE patrons ADD COLUMN password_set_by_staff INTEGER NOT NULL DEFAULT 0
             CHECK (password_set_by_staff IN (0, 1))",
        )?;
    }
    Ok(())
}

/// Says whether the staff set the password the patron has now.
pub(crate) fn mark(
    connection: &Connection,
    patron: PatronId,
    by_staff: bool,
) -> rusqlite::Result<()> {
    connection
        .execute(
            "UPDATE patrons SET password_set_by_staff = ?2 WHERE id = ?1",
            params![patron.0, by_staff],
        )
        .map(drop)
}

/// The preview of the choice: the patrons who still use a password the staff set.
pub(crate) fn impact(connection: &Connection) -> rusqlite::Result<Impact> {
    connection
        .query_row(
            "SELECT count(*) FROM patrons
              WHERE password_set_by_staff = 1 AND password_hash IS NOT NULL
                AND anonymized_at IS NULL",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map(|patrons| Impact::StaffPasswords {
            patrons: u64::try_from(patrons).unwrap_or(0),
        })
}
