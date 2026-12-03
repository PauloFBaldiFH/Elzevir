// SPDX-License-Identifier: GPL-3.0-or-later
//! Review scoped bibliographic identities and apply native units in the joint savepoint.
use crate::{CommandFailed, ReadPool, WriteTx, authority_matching::Usage, catalog};
use elzevir_app::{
    catalog::{CatalogCommand, NewRecord, RecordItems},
    commands::WriteRefusal,
    import::{
        independent::fingerprint,
        joint_catalog::{Command, Review, project_member},
    },
    matching::source_control_number,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::BTreeSet, num::NonZeroUsize, path::Path};
#[path = "joint_catalog_headings.rs"]
mod headings;
use elzevir_app::import::authority::Document;
const UNAVAILABLE: &str = "joint catalog observation unavailable";

/// Observe a bounded bibliographic member in a read-only snapshot.
/// # Errors
/// Rejects unauthorized actors, ambiguous identities and conflicting item claims.
pub fn review_joint_catalog(
    path: &Path,
    actor: i64,
    origin: &str,
    bytes: &[u8],
    authorities: Option<&Document>,
) -> Result<(Review, Command), String> {
    review_joint_catalog_member(path, actor, origin, bytes, None, authorities)
}

/// Observe a standalone record source or one MARCXML column of a staged dump.
/// # Errors
/// Refuses invalid projections and conflicting identities before any native write.
pub fn review_joint_catalog_member(
    path: &Path,
    actor: i64,
    origin: &str,
    bytes: &[u8],
    copy: Option<&elzevir_app::import::postgres::RecordColumn>,
    authorities: Option<&Document>,
) -> Result<(Review, Command), String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            if !crate::elzevir::mixed_permissions(&tx, actor).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            let translations = crate::koha_types::read(&tx).map_err(|_| UNAVAILABLE)?;
            let records = project_member(bytes, copy, origin, translations)?;
            let (stamp, create, pending) = observe(&tx, origin, &records, authorities)?;
            let count = create.iter().filter(|v| **v).count();
            let items = records
                .iter()
                .zip(create)
                .filter(|(_, new)| *new)
                .map(|(r, _)| r.items.len())
                .sum();
            Ok((
                Review {
                    pending_headings: pending,
                    create: count,
                    previously_imported: records.len() - count,
                    items,
                },
                Command { records, stamp },
            ))
        })
}

fn existing(
    c: &Connection,
    origin: &str,
    key: &(String, String),
    record: &NewRecord,
) -> Result<Option<(i64, i64)>, String> {
    let raw = record
        .instance
        .original
        .as_ref()
        .ok_or("missing original bibliographic evidence")?;
    let mut q=c.prepare_cached("SELECT i.id,i.row_version, coalesce(o.original=?4 AND o.origin=?1 AND o.serialization=?5,0)
        FROM import_identities k JOIN instances i ON i.id=k.instance_id LEFT JOIN original_records o ON o.instance_id=i.id
        WHERE k.entity='instance' AND k.origin=?1 AND k.system=?2 AND k.external_id=?3 LIMIT 2").map_err(|_|UNAVAILABLE)?;
    let mut rows = q
        .query(params![origin, key.0, key.1, raw.bytes, raw.serialization])
        .map_err(|_| UNAVAILABLE)?;
    let Some(row) = rows.next().map_err(|_| UNAVAILABLE)? else {
        return Ok(None);
    };
    if !row.get::<_, bool>(2).map_err(|_| UNAVAILABLE)? {
        return Err("bibliographic source identity has different original evidence".into());
    }
    let id = (
        row.get(0).map_err(|_| UNAVAILABLE)?,
        row.get(1).map_err(|_| UNAVAILABLE)?,
    );
    if rows.next().map_err(|_| UNAVAILABLE)?.is_some() {
        return Err("ambiguous bibliographic source identity".into());
    }
    Ok(Some(id))
}

fn observe(
    c: &Connection,
    origin: &str,
    records: &[NewRecord],
    authorities: Option<&Document>,
) -> Result<(String, Vec<bool>, usize), String> {
    let claims = headings::Claims::new(authorities)?;
    let mut pending = 0;
    let mut keys = BTreeSet::new();
    let mut barcodes = BTreeSet::new();
    let mut observations = Vec::new();
    let mut create = Vec::new();
    for record in records {
        if record.instance.origin.as_deref() != Some(origin) {
            return Err("invalid bibliographic origin".into());
        }
        let key = source_control_number(record).ok_or("missing bibliographic control number")?;
        let prior = existing(c, origin, &key, record)?;
        if !keys.insert(key) {
            return Err("duplicate bibliographic control number".into());
        }
        let RecordItems::Marc(items) = &record.items else {
            return Err("invalid bibliographic item mapping".into());
        };
        let mut destinations = Vec::new();
        for item in items {
            let barcode = item
                .barcode
                .as_deref()
                .filter(|b| !b.is_empty())
                .ok_or("missing item barcode")?;
            if !barcodes.insert(barcode) {
                return Err("duplicate item barcode".into());
            }
            let owner = c
                .query_row(
                    "SELECT id,instance_id,row_version FROM items WHERE barcode=?1",
                    [barcode],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(|_| UNAVAILABLE)?;
            if owner.map(|o| o.1) != prior.map(|p| p.0) {
                return Err("item ownership differs from catalog selection".into());
            }
            let codes =
                catalog::required_item_codes(c, item).map_err(|_| "unresolved item registry")?;
            destinations.push((owner, codes));
        }
        let mut headings = Vec::new();
        let occurrences = record
            .contributions
            .iter()
            .map(|a| (Usage::Contributor(a.kind), &a.identifiers))
            .chain(
                record
                    .subjects
                    .iter()
                    .map(|s| (Usage::Subject(s), &s.identifiers)),
            );
        for (usage, identifiers) in occurrences.filter(|(_, links)| !links.is_empty()) {
            let target = claims.resolve(c, origin, usage, identifiers)?;
            if target == (None, None) {
                pending += 1;
            }
            headings.push(target);
        }
        observations.push((prior, destinations, headings));
        create.push(prior.is_none());
    }
    let translations = crate::koha_types::read(c).map_err(|_| UNAVAILABLE)?;
    let stamp = fingerprint(&("catalog-v1", origin, records, translations, observations))
        .map_err(|_| UNAVAILABLE)?;
    Ok((stamp, create, pending))
}

pub(crate) fn revalidate(
    tx: &WriteTx<'_>,
    origin: &str,
    command: &Command,
    authorities: Option<&Document>,
) -> Result<Vec<bool>, CommandFailed<WriteRefusal>> {
    let refused = || {
        catalog::refused(elzevir_app::catalog::CatalogRefusal::ImportConflict(
            "joint catalog changed".into(),
        ))
    };
    let (stamp, selection, _) =
        observe(tx.connection(), origin, &command.records, authorities).map_err(|_| refused())?;
    if stamp != command.stamp {
        return Err(refused());
    }
    Ok(selection)
}
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &Command,
    create: Vec<bool>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    for (record, new) in command.records.iter().zip(create) {
        if new {
            catalog::apply(tx, &CatalogCommand::AddRecord(Box::new(record.clone())))?;
        }
    }
    Ok(())
}
