// SPDX-License-Identifier: GPL-3.0-or-later
//! Private registration identities and native validation on one SQLite snapshot.
use crate::{CommandFailed, ReadPool, StoreError, WriteTx, patron_fields, patrons};
use elzevir_app::{
    commands::{WriteOutput, WriteRefusal},
    import::patron::{Command, MAX_ROWS, Review, Row, fingerprint},
    patrons::PatronOutput,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{num::NonZeroUsize, path::Path};

type Failure = CommandFailed<WriteRefusal>;
fn conflict() -> Failure {
    CommandFailed::Rejected(WriteRefusal::PatronImport)
}

/// Read a stationary or live database without initializing a catalog.
/// # Errors
/// Refuses an unavailable catalog, missing permission or any conflicting registration.
pub fn review_patrons(
    path: &Path,
    actor: i64,
    origin: &str,
    agency: &str,
    rows: &[Row],
) -> Result<Review, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| "registration catalog unavailable")?
        .review_patrons(actor, origin, agency, rows)
}

impl ReadPool {
    /// Observe the full import against one read-only snapshot.
    /// # Errors
    /// The public diagnostic contains only the row number and a fixed reason.
    pub fn review_patrons(
        &self,
        actor: i64,
        origin: &str,
        agency: &str,
        rows: &[Row],
    ) -> Result<Review, String> {
        self.read(|c| {
            let tx = c
                .unchecked_transaction()
                .map_err(|_| "registration catalog unavailable")?;
            observe(&tx, actor, origin, agency, rows).map(|(review, _)| review)
        })
    }
}

struct Observed {
    existing: Option<i64>,
    projection: String,
}

fn observe(
    c: &Connection,
    actor: i64,
    origin: &str,
    agency: &str,
    rows: &[Row],
) -> Result<(Review, Vec<Observed>), String> {
    let allowed: bool = c.query_row(
        "SELECT count(*)=2 FROM staff_permissions WHERE staff_id=?1 AND permission IN ('edit_patrons','staff_interface')",
        [actor], |r|r.get(0)).map_err(|_| "registration catalog unavailable")?;
    if !allowed || rows.len() > MAX_ROWS || origin.trim().is_empty() || agency.trim().is_empty() {
        return Err("registration import unavailable for this operator or scope".into());
    }
    let mut states = Vec::with_capacity(rows.len());
    let mut evidence = Vec::with_capacity(rows.len());
    let mut create = 0;
    for row in rows {
        let projection = fingerprint(&(1, &row.id, &row.fields))
            .map_err(|_| "invalid registration projection")?;
        let binding: Option<(i64,String,i64,i64)> = c.query_row(
            "SELECT k.patron_id,k.projection,k.imported_version,p.row_version FROM patron_origins k JOIN patrons p ON p.id=k.patron_id
             WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3 AND p.anonymized_at IS NULL",
            params![origin,agency,row.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
            .optional().map_err(|_| "registration catalog unavailable")?;
        let link = match binding {
            Some((id, hash, version, observed)) if hash == projection && version == observed => {
                Some((id, version))
            }
            Some(_) => {
                return Err(format!(
                    "row {}: changed registration requires reconciliation",
                    row.number
                ));
            }
            None => {
                create += 1;
                None
            }
        };
        let invalid = || {
            format!(
                "row {}: registration conflicts with the catalog",
                row.number
            )
        };
        patron_fields::check_required(c, &row.fields, None).map_err(|_| invalid())?;
        let (_, expiry) =
            patrons::ready(c, &row.fields, link.map_or(0, |(id, _)| id)).map_err(|_| invalid())?;
        let versions: (i64,i64) = c.query_row("SELECT b.row_version,k.row_version FROM branches b,patron_categories k WHERE b.id=?1 AND k.id=?2",
             params![row.fields.branch.0,row.fields.category.0],|r| Ok((r.get(0)?,r.get(1)?))).map_err(|_| invalid())?;
        evidence.push((projection.clone(), link, versions, expiry));
        states.push(Observed {
            existing: link.map(|(id, _)| id),
            projection,
        });
    }
    let stamp = fingerprint(&(1, actor, origin, agency, evidence))
        .map_err(|_| "invalid registration review")?;
    Ok((
        Review {
            create,
            linked: 0,
            reconciliation: None,
            unprojected_fields: 0,
            unchanged: rows.len() - create,
            stamp,
        },
        states,
    ))
}

pub(crate) fn apply(tx: &WriteTx<'_>, cmd: &Command) -> Result<WriteOutput, Failure> {
    let c = tx.connection();
    let actor: Option<i64> = c
        .query_row(
            "SELECT actor FROM audit_log WHERE seq=?1",
            [tx.audit_seq()],
            |r| r.get(0),
        )
        .map_err(StoreError::from)?;
    let actor = actor.ok_or_else(conflict)?;
    if cmd.mixed && !crate::elzevir::mixed_permissions(c, actor)? {
        return Err(conflict());
    }
    let (review, states) =
        observe(c, actor, &cmd.origin, &cmd.agency, &cmd.rows).map_err(|_| conflict())?;
    if cmd.stamp != review.stamp {
        return Err(conflict());
    }
    for (row, state) in cmd.rows.iter().zip(states) {
        if state.existing.is_some() {
            continue;
        }
        let PatronOutput::Added(id) = patrons::add(c, &row.fields).map_err(|_| conflict())? else {
            return Err(conflict());
        };
        c.execute("INSERT INTO patron_origins(origin,agency,external_id,patron_id,projection,imported_version)
             SELECT ?1,?2,?3,id,?5,row_version FROM patrons WHERE id=?4",
             params![cmd.origin,cmd.agency,row.id,id.0,state.projection]).map_err(StoreError::from)?;
    }
    Ok(WriteOutput::PatronsImported(review))
}
