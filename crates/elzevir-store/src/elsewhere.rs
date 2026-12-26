// SPDX-License-Identifier: GPL-3.0-or-later
//! The other catalogs a record leads to, kept in the `appearance` row
//! (docs/specs/opac/title-elsewhere.md, item 5).

use elzevir_app::appearance::AppearanceRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::elsewhere::Place;
use rusqlite::{Connection, params};

use crate::appearance::{add_columns, refused};
use crate::{CommandFailed, StoreError};

const COLUMNS: [(&str, &str); 1] = [(
    "elsewhere",
    "ALTER TABLE appearance ADD COLUMN elsewhere TEXT NOT NULL
         DEFAULT 'worldcat google-scholar bookfinder open-library'",
)];

/// Adds the column when the row lacks it.
pub(crate) fn add_column(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &COLUMNS)
}

/// The places as kept.
pub(crate) fn read(kept: &str) -> Vec<Place> {
    kept.split(' ').filter_map(Place::from_value).collect()
}

/// Saves `places` over the version the person read.
pub(crate) fn save(
    connection: &Connection,
    places: &[Place],
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let values: Vec<&str> = (Place::ALL.into_iter())
        .filter(|place| places.contains(place))
        .map(Place::value)
        .collect();
    let changed = connection
        .execute(
            "UPDATE appearance SET elsewhere = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![values.join(" "), row_version],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}
