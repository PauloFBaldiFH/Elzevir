// SPDX-License-Identifier: GPL-3.0-or-later
//! The packages of titles the library subscribes to
//! (docs/specs/acquisitions/electronic-resources.md, section 5).

use std::collections::HashMap;

use elzevir_app::authority_duplicates::folded;
use elzevir_app::online_collection::access::Audience;
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::online_collection::packages::{
    Package, PackageChoice, PackageCommand, PackageContent, PackageDetails, PackageId,
    PackageRefusal,
};
use elzevir_app::online_collection::platforms::PlatformId;
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, access, count, has_vendor, loose, platforms, refused, storage, word};
use crate::WriteTx;
use crate::cached::CachedStatements as _;

const PACKAGE: &str = "SELECT k.id, k.name, k.platform_id, p.name, k.vendor_id, v.name, k.content,
        k.choice, k.note, k.in_use, k.row_version
    FROM online_packages k
    LEFT JOIN online_platforms p ON p.id = k.platform_id
    LEFT JOIN vendors v ON v.id = k.vendor_id";

/// A package, with its agreements still to be read.
fn package_row(row: &Row<'_>) -> rusqlite::Result<Package> {
    Ok(Package {
        id: PackageId(row.get(0)?),
        details: PackageDetails {
            name: row.get(1)?,
            platform: row.get::<_, Option<i64>>(2)?.map(PlatformId),
            vendor: row.get::<_, Option<i64>>(4)?.map(VendorId),
            agreements: Some(Vec::new()),
            content: word(row, 6, PackageContent::named)?,
            choice: word(row, 7, PackageChoice::named)?,
            note: row.get(8)?,
            in_use: row.get(9)?,
            audience: Audience::Everybody,
            shows_loose: false,
        },
        platform_name: row.get(3)?,
        vendor_name: row.get(5)?,
        row_version: row.get(10)?,
    })
}

pub(super) fn all(connection: &Connection) -> rusqlite::Result<Vec<Package>> {
    let mut under: HashMap<i64, Vec<AgreementId>> = HashMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT package_id, agreement_id FROM online_package_agreements
         ORDER BY package_id, agreement_id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let agreement = AgreementId(row.get(1)?);
        under.entry(row.get(0)?).or_default().push(agreement);
    }
    connection
        .prepare_cached(PACKAGE)?
        .query_map([], package_row)?
        .map(|package| {
            let mut package = package?;
            package.details.agreements = Some(under.remove(&package.id.0).unwrap_or_default());
            package.details.audience = access::audience(connection, package.id)?;
            package.details.shows_loose = loose::is_shown(connection, package.id)?;
            Ok(package)
        })
        .collect()
}

pub(super) fn one(connection: &Connection, id: PackageId) -> rusqlite::Result<Option<Package>> {
    let found = connection
        .prepare_cached(&format!("{PACKAGE} WHERE k.id = ?1"))?
        .query_row([id.0], package_row)
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    let agreements = connection
        .prepare_cached(
            "SELECT agreement_id FROM online_package_agreements WHERE package_id = ?1
             ORDER BY agreement_id",
        )?
        .query_map([id.0], |row| Ok(AgreementId(row.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?;
    found.details.agreements = Some(agreements);
    found.details.audience = access::audience(connection, id)?;
    found.details.shows_loose = loose::is_shown(connection, id)?;
    Ok(Some(found))
}

/// Applies one command inside the writer's transaction (item 19).
pub(super) fn apply(tx: &WriteTx<'_>, command: &PackageCommand) -> Result<PackageId, Failed> {
    let connection = tx.connection();
    match command {
        PackageCommand::Add(details) => {
            may_say_agreements(tx, details)?;
            add(connection, details)
        }
        PackageCommand::Change {
            id,
            row_version,
            details,
        } => {
            may_say_agreements(tx, details)?;
            change(connection, (*id, *row_version), details)
        }
        PackageCommand::Delete { id, row_version } => {
            let kept = at(connection, (*id, *row_version))?;
            let titles = count(
                connection,
                "SELECT count(*) FROM online_titles WHERE package_id = ?1",
                kept.id.0,
            )
            .map_err(storage)?;
            if titles > 0 {
                return Err(refused(PackageRefusal::HasTitles(titles)));
            }
            connection
                .execute_cached("DELETE FROM online_packages WHERE id = ?1", [kept.id.0])
                .map_err(storage)?;
            Ok(kept.id)
        }
    }
}

/// Refuses the agreements of a package from who may not see them (item 19). The switch from
/// Koha and the command line have no account, and may.
fn may_say_agreements(tx: &WriteTx<'_>, details: &PackageDetails) -> Result<(), Failed> {
    let (Some(actor), Some(_)) = (tx.actor(), &details.agreements) else {
        return Ok(());
    };
    let may = tx
        .connection()
        .prepare_cached("SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2")
        .and_then(|mut held| held.exists((actor, Permission::OnlineAgreements.as_str())))
        .map_err(storage)?;
    if may {
        Ok(())
    } else {
        Err(refused(PackageRefusal::AgreementsDenied))
    }
}

/// The package, as the person read it.
fn at(connection: &Connection, (id, version): (PackageId, i64)) -> Result<Package, Failed> {
    let kept = one(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(PackageRefusal::Unknown))?;
    if kept.row_version == version {
        Ok(kept)
    } else {
        Err(refused(PackageRefusal::Stale))
    }
}

/// The details as stored, when everything they name is there and no other package of the
/// platform has the name.
fn taken(
    connection: &Connection,
    own: Option<&Package>,
    details: &PackageDetails,
) -> Result<PackageDetails, Failed> {
    let details = details.checked().map_err(refused)?;
    if !has_vendor(connection, details.vendor).map_err(storage)? {
        return Err(refused(PackageRefusal::UnknownVendor));
    }
    if let Some(platform) = details.platform {
        let found = platforms::one(connection, platform)
            .map_err(storage)?
            .ok_or_else(|| refused(PackageRefusal::UnknownPlatform))?;
        let was_there = own.is_some_and(|own| own.details.platform == Some(platform));
        if !found.details.in_use && !was_there {
            let name = found.details.name;
            return Err(refused(PackageRefusal::PlatformOutOfUse(name)));
        }
    }
    for agreement in details.agreements.iter().flatten() {
        let found = count(
            connection,
            "SELECT count(*) FROM online_agreements WHERE id = ?1",
            agreement.0,
        )
        .map_err(storage)?;
        if found == 0 {
            return Err(refused(PackageRefusal::UnknownAgreement));
        }
    }
    if let Audience::Some(list) = &details.audience {
        let categories = list.categories.iter().map(|one| one.0);
        let branches = list.branches.iter().map(|one| one.0);
        let named = categories
            .map(|id| ("SELECT count(*) FROM patron_categories WHERE id = ?1", id))
            .chain(branches.map(|id| ("SELECT count(*) FROM branches WHERE id = ?1", id)));
        for (sql, id) in named {
            if count(connection, sql, id).map_err(storage)? == 0 {
                return Err(refused(PackageRefusal::UnknownAudience));
            }
        }
    }
    let name = folded(&details.name);
    let other = all(connection).map_err(storage)?.into_iter().find(|one| {
        Some(one.id) != own.map(|own| own.id)
            && one.details.platform == details.platform
            && folded(&one.details.name) == name
    });
    match other {
        Some(other) => Err(refused(PackageRefusal::Repeated(other.details.name))),
        None => Ok(details),
    }
}

fn add(connection: &Connection, details: &PackageDetails) -> Result<PackageId, Failed> {
    write(connection, None, &taken(connection, None, details)?)
}

/// Writes a new package with the number of `id`, or with the next one.
pub(super) fn write(
    connection: &Connection,
    id: Option<PackageId>,
    details: &PackageDetails,
) -> Result<PackageId, Failed> {
    connection
        .execute_cached(
            "INSERT INTO online_packages
                 (id, name, platform_id, vendor_id, content, choice, note, in_use)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.map(|id| id.0),
                details.name,
                details.platform.map(|platform| platform.0),
                details.vendor.map(|vendor| vendor.0),
                details.content.name(),
                details.choice.name(),
                details.note,
                details.in_use
            ],
        )
        .map_err(storage)?;
    let id = PackageId(connection.last_insert_rowid());
    say_agreements(connection, id, details.agreements.as_deref()).map_err(storage)?;
    access::say_audience(connection, id, &details.audience).map_err(storage)?;
    loose::say_shown(connection, id, details.shows_loose).map_err(storage)?;
    Ok(id)
}

fn change(
    connection: &Connection,
    read: (PackageId, i64),
    details: &PackageDetails,
) -> Result<PackageId, Failed> {
    let kept = at(connection, read)?;
    let details = taken(connection, Some(&kept), details)?;
    connection
        .execute_cached(
            "UPDATE online_packages
             SET name = ?2, platform_id = ?3, vendor_id = ?4, content = ?5, choice = ?6,
                 note = ?7, in_use = ?8, row_version = row_version + 1
             WHERE id = ?1",
            params![
                kept.id.0,
                details.name,
                details.platform.map(|platform| platform.0),
                details.vendor.map(|vendor| vendor.0),
                details.content.name(),
                details.choice.name(),
                details.note,
                details.in_use
            ],
        )
        .map_err(storage)?;
    say_agreements(connection, kept.id, details.agreements.as_deref()).map_err(storage)?;
    access::say_audience(connection, kept.id, &details.audience).map_err(storage)?;
    loose::say_shown(connection, kept.id, details.shows_loose).map_err(storage)?;
    Ok(kept.id)
}

/// Puts the package under `agreements`, and under no other; `None` leaves them as they are.
fn say_agreements(
    connection: &Connection,
    id: PackageId,
    agreements: Option<&[AgreementId]>,
) -> rusqlite::Result<()> {
    let Some(agreements) = agreements else {
        return Ok(());
    };
    connection.execute_cached(
        "DELETE FROM online_package_agreements WHERE package_id = ?1",
        [id.0],
    )?;
    for agreement in agreements {
        connection.execute_cached(
            "INSERT INTO online_package_agreements (package_id, agreement_id) VALUES (?1, ?2)",
            [id.0, agreement.0],
        )?;
    }
    Ok(())
}
