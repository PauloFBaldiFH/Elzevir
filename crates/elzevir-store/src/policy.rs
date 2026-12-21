// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow};
use rusqlite::{Connection, OptionalExtension};

use crate::ElzevirStore;

/// The circulation policy in force: the institution row, then the file's values, given when
/// the store opened, then Koha's defaults.
pub(crate) fn circulation_policy(
    connection: &Connection,
    file: &CirculationFile,
) -> rusqlite::Result<CirculationPolicy> {
    Ok(CirculationPolicy::resolve(
        file,
        &circulation_row(connection)?,
    ))
}

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
pub(crate) fn circulation_row(connection: &Connection) -> rusqlite::Result<CirculationRow> {
    Ok(connection
        .query_row(
            "SELECT return_before_expiry, row_version FROM circulation_settings WHERE id = 1",
            [],
            |row| {
                Ok(CirculationRow {
                    return_before_expiry: row.get::<_, Option<i64>>(0)?.map(|saved| saved != 0),
                    row_version: row.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or(CirculationRow::EMPTY))
}

impl CirculationPolicies for ElzevirStore {
    fn circulation_policy(&self) -> Result<CirculationPolicy, CirculationDeskError> {
        self.readers()
            .read(|connection| circulation_policy(connection, &self.circulation))
            .map_err(|e| CirculationDeskError::Unavailable(e.to_string()))
    }
}
