// SPDX-License-Identifier: GPL-3.0-or-later
//! The platforms where the titles are read
//! (docs/specs/acquisitions/electronic-resources.md, section 4).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::online_collection::platforms::{
    Platform, PlatformCommand, PlatformDetails, PlatformId, PlatformRefusal,
};
use elzevir_app::vendors::VendorId;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, count_at, has_vendor, refused, storage};
use crate::cached::CachedStatements as _;

const PLATFORM: &str = "SELECT id, name, public_name, address, vendor_id, needs_proxy, note,
        in_use, row_version,
        (SELECT count(*) FROM online_packages p WHERE p.platform_id = online_platforms.id)
    FROM online_platforms";

fn platform_row(row: &Row<'_>) -> rusqlite::Result<Platform> {
    Ok(Platform {
        id: PlatformId(row.get(0)?),
        details: PlatformDetails {
            name: row.get(1)?,
            public_name: row.get(2)?,
            address: row.get(3)?,
            vendor: row.get::<_, Option<i64>>(4)?.map(VendorId),
            needs_proxy: row.get(5)?,
            note: row.get(6)?,
            in_use: row.get(7)?,
        },
        row_version: row.get(8)?,
        packages: count_at(row, 9)?,
    })
}

pub(super) fn all(connection: &Connection) -> rusqlite::Result<Vec<Platform>> {
    connection
        .prepare_cached(PLATFORM)?
        .query_map([], platform_row)?
        .collect()
}

pub(super) fn one(connection: &Connection, id: PlatformId) -> rusqlite::Result<Option<Platform>> {
    connection
        .prepare_cached(&format!("{PLATFORM} WHERE id = ?1"))?
        .query_row([id.0], platform_row)
        .optional()
}

/// Applies one command inside the writer's transaction (item 17).
pub(super) fn apply(
    connection: &Connection,
    command: &PlatformCommand,
) -> Result<PlatformId, Failed> {
    match command {
        PlatformCommand::Add(details) => add(connection, details),
        PlatformCommand::Change {
            id,
            row_version,
            details,
        } => change(connection, (*id, *row_version), details),
        PlatformCommand::Delete { id, row_version } => delete(connection, (*id, *row_version)),
    }
}

/// The platform, as the person read it.
fn at(connection: &Connection, (id, version): (PlatformId, i64)) -> Result<Platform, Failed> {
    let kept = one(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(PlatformRefusal::Unknown))?;
    if kept.row_version == version {
        Ok(kept)
    } else {
        Err(refused(PlatformRefusal::Stale))
    }
}

/// The details as stored, when no other platform than `own` has the name.
fn taken(
    connection: &Connection,
    own: Option<PlatformId>,
    details: &PlatformDetails,
) -> Result<PlatformDetails, Failed> {
    let details = details.checked().map_err(refused)?;
    if !has_vendor(connection, details.vendor).map_err(storage)? {
        return Err(refused(PlatformRefusal::UnknownVendor));
    }
    let name = folded(&details.name);
    let other = all(connection)
        .map_err(storage)?
        .into_iter()
        .find(|one| Some(one.id) != own && folded(&one.details.name) == name);
    match other {
        Some(other) => Err(refused(PlatformRefusal::Repeated(other.details.name))),
        None => Ok(details),
    }
}

fn add(connection: &Connection, details: &PlatformDetails) -> Result<PlatformId, Failed> {
    let details = taken(connection, None, details)?;
    connection
        .execute_cached(
            "INSERT INTO online_platforms
                 (name, public_name, address, vendor_id, needs_proxy, note, in_use)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                details.name,
                details.public_name,
                details.address,
                details.vendor.map(|vendor| vendor.0),
                details.needs_proxy,
                details.note,
                details.in_use
            ],
        )
        .map_err(storage)?;
    Ok(PlatformId(connection.last_insert_rowid()))
}

fn change(
    connection: &Connection,
    read: (PlatformId, i64),
    details: &PlatformDetails,
) -> Result<PlatformId, Failed> {
    let id = at(connection, read)?.id;
    let details = taken(connection, Some(id), details)?;
    connection
        .execute_cached(
            "UPDATE online_platforms
             SET name = ?2, public_name = ?3, address = ?4, vendor_id = ?5, needs_proxy = ?6,
                 note = ?7, in_use = ?8, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                details.name,
                details.public_name,
                details.address,
                details.vendor.map(|vendor| vendor.0),
                details.needs_proxy,
                details.note,
                details.in_use
            ],
        )
        .map_err(storage)?;
    Ok(id)
}

fn delete(connection: &Connection, read: (PlatformId, i64)) -> Result<PlatformId, Failed> {
    let kept = at(connection, read)?;
    if kept.packages > 0 {
        return Err(refused(PlatformRefusal::HasPackages(kept.packages)));
    }
    let months = super::usage::months_in_use(connection, kept.id).map_err(storage)?;
    if months > 0 {
        return Err(refused(PlatformRefusal::HasUsage(months)));
    }
    connection
        .execute_cached("DELETE FROM online_platforms WHERE id = ?1", [kept.id.0])
        .map_err(storage)?;
    Ok(kept.id)
}
