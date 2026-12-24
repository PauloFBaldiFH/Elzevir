// SPDX-License-Identifier: GPL-3.0-or-later
//! Review scoped bibliographic identities and apply native units in the joint savepoint.
use crate::{
    CommandFailed, ReadPool, WriteTx, authority_matching::Usage, catalog, import_register,
};
use elzevir_app::{
    catalog::{CatalogCommand, NewRecord, RecordItems},
    commands::{WriteOutput, WriteRefusal},
    import::{
        independent::fingerprint,
        joint_catalog::{
            Binding, Checkpoint, Command, PageRows, Review, Unit, project_page, project_units,
        },
        register::{ImportSource, ImportWay},
    },
    matching::source_control_number,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    num::NonZeroUsize,
    path::Path,
};
#[path = "joint_catalog_headings.rs"]
mod headings;
use elzevir_app::import::authority::Document;
const DESCRIPTION_SYSTEM: &str = "relational.description";
const ITEM_SYSTEM: &str = "relational.item";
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
    review_joint_catalog_selection(
        path,
        actor,
        origin,
        bytes,
        copy.map_or(Binding::Direct, Binding::Copy),
        authorities,
    )
}

/// Observe all selected records, external identities and native destinations together.
/// # Errors
/// Refuses an incomplete selection, a changed source or a conflicting identity.
pub fn review_joint_catalog_selection(
    path: &Path,
    actor: i64,
    origin: &str,
    bytes: &[u8],
    binding: Binding<'_>,
    authorities: Option<&Document>,
) -> Result<(Review, Command), String> {
    review_selection(path, actor, origin, authorities, None, |translations| {
        project_units(bytes, binding, origin, translations)
    })
}

/// Read the committed catalog cursor for an operator's staged selection.
/// # Errors
/// Rejects inaccessible institutions and a mapping that differs from the committed selection.
pub fn catalog_cursor(
    path: &Path,
    actor: i64,
    batch: &str,
    selection: &str,
) -> Result<usize, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            if !crate::elzevir::mixed_permissions(c, actor).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            cursor(c, batch, selection)
        })
}

pub(crate) fn cursor(c: &Connection, batch: &str, selection: &str) -> Result<usize, String> {
    let prior = c
        .query_row(
            "SELECT selection,committed FROM import_catalog_cursors WHERE batch=?1",
            [batch],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    match prior {
        Some((digest, n)) if digest == selection => {
            usize::try_from(n).map_err(|_| UNAVAILABLE.to_owned())
        }
        Some(_) => Err("catalog mapping changed after a committed page".into()),
        None => Ok(0),
    }
}

/// Observe one complete family window in a single read snapshot.
/// # Errors
/// Refuses stale cursors, projections or native destinations.
pub fn review_catalog_page(
    path: &Path,
    actor: i64,
    origin: &str,
    rows: PageRows,
    checkpoint: Checkpoint,
) -> Result<(Review, Command), String> {
    review_selection(path, actor, origin, None, Some(checkpoint), |t| {
        project_page(rows, origin, t)
    })
}

fn review_selection(
    path: &Path,
    actor: i64,
    origin: &str,
    authorities: Option<&Document>,
    checkpoint: Option<Checkpoint>,
    project: impl FnOnce(elzevir_app::koha_types::TypeTranslations) -> Result<Vec<Unit>, String>,
) -> Result<(Review, Command), String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            if !crate::elzevir::mixed_permissions(&tx, actor).map_err(|_| UNAVAILABLE)? {
                return Err("inaccessible batch".into());
            }
            let translations = crate::koha_types::read(&tx).map_err(|_| UNAVAILABLE)?;
            let records = project(translations)?;
            verify_window(&tx, checkpoint.as_ref(), records.len())?;
            let (stamp, create, pending, shared_control_numbers) =
                observe(&tx, origin, &records, authorities)?;
            let count = create.iter().filter(|v| **v).count();
            let items = records
                .iter()
                .zip(create)
                .filter(|(_, new)| *new)
                .map(|(r, _)| r.record.items.len())
                .sum();
            Ok((
                Review {
                    page: checkpoint.as_ref().map(|c| c.page),
                    pending_headings: pending,
                    shared_control_numbers,
                    create: count,
                    previously_imported: records.len() - count,
                    items,
                    without_barcode: records
                        .iter()
                        .flat_map(|u| u.record.items.marc())
                        .filter(|item| item.barcode.is_none())
                        .count(),
                },
                Command {
                    records,
                    stamp: window_stamp(stamp, checkpoint.as_ref())?,
                    checkpoint,
                },
            ))
        })
}

fn existing(
    c: &Connection,
    origin: &str,
    key: &(String, String),
    record: &NewRecord,
    check_holdings: bool,
) -> Result<Option<(i64, i64)>, String> {
    let raw = record
        .instance
        .original
        .as_ref()
        .ok_or("missing original bibliographic evidence")?;
    let mut q=c.prepare_cached("SELECT i.id,i.row_version, coalesce(o.original=?4 AND o.origin=?1 AND o.serialization=?5
            AND (NOT ?6 OR s.record=?7),0)
        FROM import_identities k JOIN instances i ON i.id=k.instance_id LEFT JOIN original_records o ON o.instance_id=i.id
        LEFT JOIN source_records s ON s.instance_id=i.id
        WHERE k.entity='instance' AND k.origin=?1 AND k.system=?2 AND k.external_id=?3 LIMIT 2").map_err(|_|UNAVAILABLE)?;
    let mut rows = q
        .query(params![
            origin,
            key.0,
            key.1,
            raw.bytes,
            raw.serialization,
            check_holdings,
            record.source
        ])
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

// Each entry counts the stored claims and the new claims on this page.
// A replay contributes only its stored claim.
#[derive(Default)]
struct Identities {
    unique: BTreeSet<(String, String)>,
    controls: BTreeMap<(String, String), usize>,
}

impl Identities {
    fn shared_control(
        &mut self,
        c: &Connection,
        origin: &str,
        key: (String, String),
        prior: Option<(i64, i64)>,
    ) -> Result<(), String> {
        if let Some((instance, _)) = prior {
            let present: bool = c.prepare_cached("SELECT EXISTS(SELECT 1 FROM import_identities
                WHERE origin=?1 AND entity='instance' AND system=?2 AND external_id=?3 AND instance_id=?4)")
                .and_then(|mut q| q.query_row(params![origin,key.0,key.1,instance], |r| r.get(0)))
                .map_err(|_| UNAVAILABLE)?;
            if !present {
                return Err("relational and MARC identities disagree".into());
            }
        }
        let count = match self.controls.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let (system, value) = e.key();
                let stored: i64 = c
                    .prepare_cached(
                        "SELECT count(*) FROM import_identities
                    WHERE origin=?1 AND entity='instance' AND system=?2 AND external_id=?3",
                    )
                    .and_then(|mut q| q.query_row(params![origin, system, value], |r| r.get(0)))
                    .map_err(|_| UNAVAILABLE)?;
                if stored > 1 || (stored == 1 && prior.is_none()) {
                    // A legacy MARC-only claim must still be reconciled explicitly.
                    let unbound: bool = c
                        .prepare_cached(
                            "SELECT EXISTS(
                        SELECT instance_id FROM import_identities
                        WHERE origin=?1 AND entity='instance' AND system=?2 AND external_id=?3
                        EXCEPT SELECT instance_id FROM import_identities
                        WHERE origin=?1 AND entity='instance' AND system=?4)",
                        )
                        .and_then(|mut q| {
                            q.query_row(params![origin, system, value, DESCRIPTION_SYSTEM], |r| {
                                r.get(0)
                            })
                        })
                        .map_err(|_| UNAVAILABLE)?;
                    if unbound {
                        return Err("control number claimed without a relational key".into());
                    }
                }
                e.insert(usize::try_from(stored).map_err(|_| UNAVAILABLE)?)
            }
        };
        *count += usize::from(prior.is_none());
        Ok(())
    }
}

fn prior_instance(
    c: &Connection,
    origin: &str,
    unit: &Unit,
    keys: &mut Identities,
) -> Result<Option<(i64, i64)>, String> {
    let record = &unit.record;
    let control = source_control_number(record);
    let external = unit
        .keys
        .as_ref()
        .map(|k| (DESCRIPTION_SYSTEM.to_owned(), k.description.clone()));
    let key = external
        .as_ref()
        .or(control.as_ref())
        .ok_or("missing bibliographic control number")?;
    let prior = existing(c, origin, key, record, external.is_some())?;
    if !keys.unique.insert(key.clone()) {
        return Err("duplicate bibliographic source identity".into());
    }
    if let (Some(binding), Some(control)) = (&unit.keys, control) {
        if binding.allow_shared_control_numbers {
            keys.shared_control(c, origin, control, prior)?;
        } else {
            if existing(c, origin, &control, record, true)? != prior {
                return Err("relational and MARC identities disagree".into());
            }
            if !keys.unique.insert(control) {
                return Err("duplicate bibliographic source identity".into());
            }
        }
    }
    Ok(prior)
}

fn item_owner(
    c: &Connection,
    origin: &str,
    external: Option<&str>,
    barcode: Option<&str>,
) -> Result<Option<(i64, i64, i64)>, String> {
    let by_key = if let Some(key) = external {
        c.query_row(
            "SELECT i.id, i.instance_id, i.row_version, i.barcode FROM item_origins k
             JOIN items i ON i.id=k.item_id
             WHERE k.origin=?1 AND k.system=?2 AND k.external_id=?3",
            params![origin, ITEM_SYSTEM, key],
            |r| {
                Ok((
                    (r.get(0)?, r.get(1)?, r.get(2)?),
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?
    } else {
        None
    };
    if let Some((owner, current)) = by_key {
        if current.as_deref() != barcode {
            return Err("external item identity differs from selected barcode".into());
        }
        return Ok(Some(owner));
    }
    let Some(barcode) = barcode else {
        return Ok(None);
    };
    let owner = c
        .query_row(
            "SELECT id, instance_id, row_version FROM items WHERE barcode=?1",
            [barcode],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    if external.is_some() && owner.is_some() {
        return Err("external item identity differs from selected barcode".into());
    }
    Ok(owner)
}

fn observe(
    c: &Connection,
    origin: &str,
    records: &[Unit],
    authorities: Option<&Document>,
) -> Result<(String, Vec<bool>, usize, usize), String> {
    if authorities.is_some_and(|a| a.local_reference_source().is_some()) {
        return Err("finish catalog import before reconciling local authority references".into());
    }
    let claims = headings::Claims::new(authorities)?;
    let mut pending = 0;
    let mut keys = Identities::default();
    let mut barcodes = BTreeSet::new();
    let mut observations = Vec::new();
    let mut create = Vec::new();
    let mut item_keys = BTreeSet::new();
    let mut native_items = BTreeSet::new();
    for unit in records {
        let record = &unit.record;
        if record.instance.origin.as_deref() != Some(origin) {
            return Err("invalid bibliographic origin".into());
        }
        let prior = prior_instance(c, origin, unit, &mut keys)?;
        let RecordItems::Marc(items) = &record.items else {
            return Err("invalid bibliographic item mapping".into());
        };
        let mut destinations = Vec::new();
        if unit
            .keys
            .as_ref()
            .is_some_and(|k| k.items.len() != items.len())
        {
            return Err("external item identities differ from projection".into());
        }
        for (position, item) in items.iter().enumerate() {
            let external = unit
                .keys
                .as_ref()
                .and_then(|k| k.items.get(position))
                .map(String::as_str);
            if external.is_some_and(|key| !item_keys.insert(key)) {
                return Err("duplicate external item identity".into());
            }
            let barcode = item.barcode.as_deref();
            if barcode.is_none() && !unit.keys.as_ref().is_some_and(|k| k.preserve_null_barcodes) {
                return Err("missing item barcode".into());
            }
            if barcode == Some("") {
                return Err("missing item barcode".into());
            }
            if barcode.is_some_and(|b| !barcodes.insert(b)) {
                return Err("duplicate item barcode".into());
            }
            let owner = item_owner(c, origin, external, barcode)?;
            if owner.is_some_and(|o| !native_items.insert(o.0)) {
                return Err("multiple source items resolve to one native item".into());
            }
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
    let shared = keys.controls.values().filter(|n| **n > 1).count();
    let stamp = if keys.controls.is_empty() {
        stamp
    } else {
        fingerprint(&(stamp, keys.controls.into_iter().collect::<Vec<_>>()))
            .map_err(|_| UNAVAILABLE)?
    };
    Ok((stamp, create, pending, shared))
}

pub(crate) fn verify_window(
    c: &Connection,
    checkpoint: Option<&Checkpoint>,
    count: usize,
) -> Result<(), String> {
    if let Some(checkpoint) = checkpoint {
        let p = checkpoint.page;
        if p.committed.checked_add(count) != Some(p.end)
            || p.end > p.total
            || (count == 0 && p.end != p.total)
            || cursor(c, &checkpoint.batch, &checkpoint.selection)? != p.committed
        {
            return Err("catalog page changed".into());
        }
    }
    Ok(())
}

fn window_stamp(stamp: String, checkpoint: Option<&Checkpoint>) -> Result<String, String> {
    match checkpoint {
        Some(c) => fingerprint(&("catalog-page-v1", stamp, c)).map_err(|_| UNAVAILABLE.into()),
        None => Ok(stamp),
    }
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
    if command.checkpoint.is_some() && command.records.is_empty() {
        return Err(refused());
    }
    let (stamp, selection, _, _) =
        observe(tx.connection(), origin, &command.records, authorities).map_err(|_| refused())?;
    verify_window(
        tx.connection(),
        command.checkpoint.as_ref(),
        command.records.len(),
    )
    .map_err(|_| refused())?;
    if window_stamp(stamp, command.checkpoint.as_ref()).map_err(|_| refused())? != command.stamp {
        return Err(refused());
    }
    Ok(selection)
}
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    origin: &str,
    command: &Command,
    create: Vec<bool>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let source = ImportSource::new(ImportWay::Mixed, None, Some(origin));
    let pages = command.checkpoint.as_ref();
    let batch = import_register::open_pages(tx, &source, pages, command.records.len())?;
    for (unit, new) in command.records.iter().zip(create) {
        if !new {
            continue;
        }
        let mut record = unit.record.clone();
        record.instance.import = Some(batch);
        let output = catalog::apply(tx, &CatalogCommand::AddRecord(Box::new(record)))?;
        if let Some(keys) = &unit.keys {
            let WriteOutput::Catalog(elzevir_app::catalog::CatalogOutput::Record {
                instance,
                items,
                ..
            }) = output
            else {
                return Err(catalog::refused(
                    elzevir_app::catalog::CatalogRefusal::ImportConflict(
                        "missing catalog receipt".into(),
                    ),
                ));
            };
            let origin = &unit.record.instance.origin;
            tx.connection().execute("INSERT INTO import_identities(origin,entity,system,external_id,instance_id) VALUES (?1,'instance',?2,?3,?4)",
                params![origin,DESCRIPTION_SYSTEM,keys.description,instance.0]).map_err(crate::StoreError::from)?;
            for (external, item) in keys.items.iter().zip(items) {
                tx.connection().execute("INSERT INTO item_origins(origin,system,external_id,item_id) VALUES (?1,?2,?3,?4)",
                    params![origin,ITEM_SYSTEM,external,item.0]).map_err(crate::StoreError::from)?;
            }
        }
    }
    if let Some(checkpoint) = &command.checkpoint {
        tx.connection()
            .execute(
                "INSERT INTO import_catalog_cursors (batch, selection, committed) VALUES (?1,?2,?3)
             ON CONFLICT(batch) DO UPDATE SET committed=excluded.committed",
                params![
                    checkpoint.batch,
                    checkpoint.selection,
                    i64::try_from(checkpoint.page.end).map_err(|_| catalog::refused(
                        elzevir_app::catalog::CatalogRefusal::ImportConflict(
                            "invalid catalog cursor".into()
                        )
                    ))?
                ],
            )
            .map_err(crate::StoreError::from)?;
    }
    import_register::close_pages(tx, batch, pages, command.records.len())?;
    Ok(())
}
