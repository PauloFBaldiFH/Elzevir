// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_online`: the electronic resources of Koha
//! (docs/specs/acquisitions/electronic-resources.md, section 11). Agreements, packages, and
//! platforms keep the numbers of Koha: the switch starts from an empty directory.

use elzevir_app::commands::WriteOutput;
use elzevir_app::koha_migration::{
    KohaAgreement, KohaOnlineBatch, KohaOnlineMigrated, KohaPackage, KohaPlatform, KohaRelation,
    KohaTitleTie,
};
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::online_collection::packages::PackageId;
use elzevir_app::online_collection::titles::Tie;
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{Failed, agreements, packages, storage};
use crate::WriteTx;
use crate::cached::CachedStatements as _;
use crate::koha_circulation::instance;
use crate::koha_vendors::VENDOR_KEY;

/// Applies one write.
pub(crate) fn bring(tx: &WriteTx<'_>, batch: &KohaOnlineBatch) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let mut done = KohaOnlineMigrated::default();
    match batch {
        KohaOnlineBatch::Agreements(all) => {
            for one in all {
                agreement(connection, one, &mut done)?;
            }
        }
        KohaOnlineBatch::Relations(all) => {
            for one in all {
                relation(connection, *one)?;
                done.relations += 1;
            }
        }
        KohaOnlineBatch::Platforms(all) => {
            for one in all {
                platform(connection, one)?;
                done.platforms += 1;
            }
        }
        KohaOnlineBatch::Packages(all) => {
            for one in all {
                package(connection, one, &mut done)?;
            }
        }
        KohaOnlineBatch::Ties(all) => {
            for one in all {
                tie(connection, one, &mut done)?;
            }
        }
    }
    Ok(WriteOutput::KohaOnlineBrought(done))
}

/// The vendor that came with the number of Koha; one that did not is counted.
fn vendor(
    connection: &Connection,
    koha: Option<u64>,
    done: &mut KohaOnlineMigrated,
) -> Result<Option<VendorId>, Failed> {
    let Some(koha) = koha else {
        return Ok(None);
    };
    let found = connection
        .query_row_cached(
            "SELECT v.id FROM koha_keys k JOIN vendors v ON v.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![VENDOR_KEY, koha.to_string()],
            |row| row.get(0).map(VendorId),
        )
        .optional()
        .map_err(storage)?;
    done.without_vendor += usize::from(found.is_none());
    Ok(found)
}

/// Writes an agreement as it is in Koha: its periods may share a day, which the page asks
/// to correct at the next change (item 7).
fn agreement(
    connection: &Connection,
    koha: &KohaAgreement,
    done: &mut KohaOnlineMigrated,
) -> Result<(), Failed> {
    let mut details = koha.details.clone();
    details.vendor = vendor(connection, koha.vendor, done)?;
    for (login, role) in &koha.people {
        let person = connection
            .query_row_cached(
                "SELECT id FROM staff_accounts WHERE login = ?1",
                [login],
                |row| row.get(0).map(StaffId),
            )
            .optional()
            .map_err(storage)?;
        details.people.extend(person.map(|person| (person, *role)));
    }
    agreements::write(connection, Some(AgreementId(koha.number)), &details)?;
    done.agreements += 1;
    Ok(())
}

fn relation(connection: &Connection, koha: KohaRelation) -> Result<(), Failed> {
    connection
        .execute_cached(
            "INSERT INTO online_agreement_relations (agreement_id, related_id, kind)
             VALUES (?1, ?2, ?3)",
            params![koha.of, koha.to, koha.kind.name()],
        )
        .map_err(storage)?;
    Ok(())
}

fn platform(connection: &Connection, koha: &KohaPlatform) -> Result<(), Failed> {
    let details = &koha.details;
    connection
        .execute_cached(
            "INSERT INTO online_platforms
                 (id, name, public_name, address, needs_proxy, note, in_use)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                koha.number,
                details.name,
                details.public_name,
                details.address,
                details.needs_proxy,
                details.note,
                details.in_use
            ],
        )
        .map_err(storage)?;
    Ok(())
}

fn package(
    connection: &Connection,
    koha: &KohaPackage,
    done: &mut KohaOnlineMigrated,
) -> Result<(), Failed> {
    let mut details = koha.details.clone();
    details.vendor = vendor(connection, koha.vendor, done)?;
    packages::write(connection, Some(PackageId(koha.number)), &details)?;
    done.packages += 1;
    Ok(())
}

/// Ties a title to the record Koha says, as somebody chose it there: a later list does not
/// change it (item 31).
fn tie(
    connection: &Connection,
    koha: &KohaTitleTie,
    done: &mut KohaOnlineMigrated,
) -> Result<(), Failed> {
    let Ok(instance) = instance(connection, koha.biblionumber)? else {
        done.without_record += 1;
        return Ok(());
    };
    done.tied += connection
        .execute_cached(
            "UPDATE online_titles SET tie = ?4, instance_id = ?5
             WHERE package_id = ?1 AND key = ?2 AND place = ?3",
            params![
                koha.package,
                koha.key,
                koha.place,
                Tie::Chosen.name(),
                instance
            ],
        )
        .map_err(storage)?;
    Ok(())
}
