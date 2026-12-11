// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors written by the switch (docs/specs/acquisitions/vendors.md, item 13).
//! Koha's `aqbooksellers.id` stays in `koha_keys`, kind 15, never in the rows.
//!
//! The plan already fitted each vendor to the registry's rules; the writer still checks
//! them, so a vendor the switch brings is one staff could have saved.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::KohaVendor;
use elzevir_app::vendors::{VendorId, VendorOutput};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a vendor.
pub(crate) const VENDOR_KEY: i64 = 15;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The vendor an earlier switch brought, if it is still there.
fn earlier(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT v.id FROM koha_keys k JOIN vendors v ON v.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![VENDOR_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// Writes one Koha vendor with its contacts, unless an earlier switch brought it.
pub(crate) fn migrate(connection: &Connection, koha: &KohaVendor) -> Written<VendorOutput> {
    if let Some(id) = earlier(connection, koha.koha_id)? {
        return Ok(VendorOutput::Switched {
            id: VendorId(id),
            again: true,
        });
    }
    let id = crate::vendors::insert(connection, &koha.vendor)?;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![VENDOR_KEY, koha.koha_id.to_string(), id.0],
        )
        .map_err(storage)?;
    Ok(VendorOutput::Switched { id, again: false })
}
