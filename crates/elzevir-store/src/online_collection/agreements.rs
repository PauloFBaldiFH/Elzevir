// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements about electronic resources
//! (docs/specs/acquisitions/electronic-resources.md, section 3).

use std::collections::BTreeMap;

use elzevir_app::online_collection::WarnedAgreement;
use elzevir_app::online_collection::agreements::{
    Agreement, AgreementCommand, AgreementDetails, AgreementId, AgreementLine, AgreementRefusal,
    Allowed, Period, PersonRole, RelatedAgreement, RelationKind, Terms, TermsKind, TermsRole,
};
use elzevir_app::purchase_files::FileOwner;
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::{ContractId, VendorId};
use elzevir_domain::acquisitions::agreement::{
    AgreementState, PeriodDays, RenewalIntent, agreement_warnings,
};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, count, day, has_vendor, refused, said, storage, word};
use crate::cached::CachedStatements as _;

/// Applies one command inside the writer's transaction (item 14).
pub(super) fn apply(
    connection: &Connection,
    command: &AgreementCommand,
) -> Result<AgreementId, Failed> {
    match command {
        AgreementCommand::Add(details) => add(connection, details),
        AgreementCommand::Change {
            id,
            row_version,
            details,
        } => change(connection, (*id, *row_version), details),
        AgreementCommand::Delete { id, row_version } => delete(connection, (*id, *row_version)),
    }
}

fn add(connection: &Connection, details: &AgreementDetails) -> Result<AgreementId, Failed> {
    write(connection, None, &taken(connection, None, details)?)
}

/// Writes a new agreement with the number of `id`, or with the next one.
pub(super) fn write(
    connection: &Connection,
    id: Option<AgreementId>,
    details: &AgreementDetails,
) -> Result<AgreementId, Failed> {
    connection
        .execute_cached(
            "INSERT INTO online_agreements
                 (id, name, vendor_id, description, state, closed_because, intent, is_perpetual,
                  note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.map(|id| id.0),
                details.name,
                details.vendor.map(|vendor| vendor.0),
                details.description,
                details.state.name(),
                details.closed_because,
                details.intent.name(),
                details.is_perpetual,
                details.note
            ],
        )
        .map_err(storage)?;
    let id = AgreementId(connection.last_insert_rowid());
    write_lists(connection, id, details).map_err(storage)?;
    Ok(id)
}

fn change(
    connection: &Connection,
    read: (AgreementId, i64),
    details: &AgreementDetails,
) -> Result<AgreementId, Failed> {
    let id = at(connection, read)?;
    let details = taken(connection, Some(id), details)?;
    connection
        .execute_cached(
            "UPDATE online_agreements
             SET name = ?2, vendor_id = ?3, description = ?4, state = ?5, closed_because = ?6,
                 intent = ?7, is_perpetual = ?8, note = ?9, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                details.name,
                details.vendor.map(|vendor| vendor.0),
                details.description,
                details.state.name(),
                details.closed_because,
                details.intent.name(),
                details.is_perpetual,
                details.note
            ],
        )
        .map_err(storage)?;
    for clear in [
        "DELETE FROM online_agreement_periods WHERE agreement_id = ?1",
        "DELETE FROM online_agreement_terms WHERE agreement_id = ?1",
        "DELETE FROM online_agreement_people WHERE agreement_id = ?1",
        "DELETE FROM online_agreement_relations WHERE agreement_id = ?1",
    ] {
        connection.execute_cached(clear, [id.0]).map_err(storage)?;
    }
    write_lists(connection, id, &details).map_err(storage)?;
    Ok(id)
}

fn delete(connection: &Connection, read: (AgreementId, i64)) -> Result<AgreementId, Failed> {
    let id = at(connection, read)?;
    let packages = count(
        connection,
        "SELECT count(*) FROM online_package_agreements WHERE agreement_id = ?1",
        id.0,
    )
    .map_err(storage)?;
    if packages > 0 {
        return Err(refused(AgreementRefusal::HasPackages(packages)));
    }
    let documents =
        crate::purchase_files::count(connection, FileOwner::Agreement(id)).map_err(storage)?;
    if documents > 0 {
        return Err(refused(AgreementRefusal::HasDocuments(documents.into())));
    }
    connection
        .execute_cached("DELETE FROM online_agreements WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(id)
}

/// The agreement, as the person read it.
fn at(connection: &Connection, (id, version): (AgreementId, i64)) -> Result<AgreementId, Failed> {
    let kept: Option<i64> = connection
        .query_row_cached(
            "SELECT row_version FROM online_agreements WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match kept {
        None => Err(refused(AgreementRefusal::Unknown)),
        Some(kept) if kept == version => Ok(id),
        Some(_) => Err(refused(AgreementRefusal::Stale)),
    }
}

/// The details as stored, when everything they name is there.
fn taken(
    connection: &Connection,
    own: Option<AgreementId>,
    details: &AgreementDetails,
) -> Result<AgreementDetails, Failed> {
    let details = details.checked(own).map_err(refused)?;
    if !has_vendor(connection, details.vendor).map_err(storage)? {
        return Err(refused(AgreementRefusal::UnknownVendor));
    }
    for contract in details.periods.iter().filter_map(|period| period.contract) {
        let vendor: Option<i64> = connection
            .query_row_cached(
                "SELECT vendor_id FROM vendor_contracts WHERE id = ?1",
                [contract.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        if vendor.is_none() || vendor != details.vendor.map(|vendor| vendor.0) {
            return Err(refused(AgreementRefusal::ContractOfAnother));
        }
    }
    let is_there = |sql: &str, id: i64| count(connection, sql, id).map(|found| found > 0);
    for (person, _) in &details.people {
        let sql = "SELECT count(*) FROM staff_accounts WHERE id = ?1";
        if !is_there(sql, person.0).map_err(storage)? {
            return Err(refused(AgreementRefusal::UnknownPerson));
        }
    }
    for (related, _) in &details.related {
        let sql = "SELECT count(*) FROM online_agreements WHERE id = ?1";
        if !is_there(sql, related.0).map_err(storage)? {
            return Err(refused(AgreementRefusal::UnknownRelated));
        }
    }
    Ok(details)
}

fn write_lists(
    connection: &Connection,
    id: AgreementId,
    details: &AgreementDetails,
) -> rusqlite::Result<()> {
    for (position, period) in (1_i64..).zip(&details.periods) {
        connection.execute_cached(
            "INSERT INTO online_agreement_periods
                 (agreement_id, position, start_day, end_day, notice_day, contract_id, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.0,
                position,
                period.days.start.to_string(),
                said(period.days.end),
                said(period.days.notice_by),
                period.contract.map(|contract| contract.0),
                period.note
            ],
        )?;
    }
    for (position, terms) in (1_i64..).zip(&details.terms) {
        connection.execute_cached(
            "INSERT INTO online_agreement_terms
                 (agreement_id, position, name, kind, role, start_day, end_day,
                  interlibrary_loan, remote_access, printing, visitors, at_once, address,
                  paper_at, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                id.0,
                position,
                terms.name,
                terms.kind.name(),
                terms.role.name(),
                said(terms.start),
                said(terms.end),
                terms.interlibrary_loan.name(),
                terms.remote_access.name(),
                terms.printing.name(),
                terms.visitors.name(),
                terms.at_once,
                terms.address,
                terms.paper_at,
                terms.note
            ],
        )?;
    }
    for (person, role) in &details.people {
        connection.execute_cached(
            "INSERT INTO online_agreement_people (agreement_id, staff_id, role)
             VALUES (?1, ?2, ?3)",
            params![id.0, person.0, role.name()],
        )?;
    }
    for (related, kind) in &details.related {
        connection.execute_cached(
            "INSERT INTO online_agreement_relations (agreement_id, related_id, kind)
             VALUES (?1, ?2, ?3)",
            params![id.0, related.0, kind.name()],
        )?;
    }
    Ok(())
}

pub(super) fn one(connection: &Connection, id: AgreementId) -> rusqlite::Result<Option<Agreement>> {
    let found = connection
        .query_row_cached(
            "SELECT a.id, a.name, a.vendor_id, v.name, a.description, a.state, a.closed_because,
                    a.intent, a.is_perpetual, a.note, a.row_version
             FROM online_agreements a LEFT JOIN vendors v ON v.id = a.vendor_id
             WHERE a.id = ?1",
            [id.0],
            |row| {
                Ok(Agreement {
                    id: AgreementId(row.get(0)?),
                    vendor_name: row.get(3)?,
                    row_version: row.get(10)?,
                    details: AgreementDetails {
                        name: row.get(1)?,
                        vendor: row.get::<_, Option<i64>>(2)?.map(VendorId),
                        description: row.get(4)?,
                        state: word(row, 5, AgreementState::named)?,
                        closed_because: row.get(6)?,
                        intent: word(row, 7, RenewalIntent::named)?,
                        is_perpetual: row.get(8)?,
                        note: row.get(9)?,
                        ..AgreementDetails::default()
                    },
                })
            },
        )
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    found.details.periods = connection
        .prepare_cached(
            "SELECT start_day, end_day, notice_day, contract_id, note
             FROM online_agreement_periods WHERE agreement_id = ?1 ORDER BY position",
        )?
        .query_map([id.0], |row| {
            Ok(Period {
                days: days(row, 0)?,
                contract: row.get::<_, Option<i64>>(3)?.map(ContractId),
                note: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    found.details.terms = connection
        .prepare_cached(
            "SELECT name, kind, role, start_day, end_day, interlibrary_loan, remote_access,
                    printing, visitors, at_once, address, paper_at, note
             FROM online_agreement_terms WHERE agreement_id = ?1 ORDER BY position",
        )?
        .query_map([id.0], terms_row)?
        .collect::<rusqlite::Result<_>>()?;
    found.details.people = connection
        .prepare_cached(
            "SELECT p.staff_id, p.role
             FROM online_agreement_people p JOIN staff_accounts s ON s.id = p.staff_id
             WHERE p.agreement_id = ?1 ORDER BY p.role, s.login",
        )?
        .query_map([id.0], |row| {
            Ok((StaffId(row.get(0)?), word(row, 1, PersonRole::named)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    found.details.related = connection
        .prepare_cached(
            "SELECT r.related_id, r.kind
             FROM online_agreement_relations r JOIN online_agreements a ON a.id = r.related_id
             WHERE r.agreement_id = ?1 ORDER BY a.name COLLATE NAMES, a.id",
        )?
        .query_map([id.0], |row| {
            Ok((AgreementId(row.get(0)?), word(row, 1, RelationKind::named)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(found))
}

/// The days of a period: the first, the last, and the one of the notice, from the column `at`.
fn days(row: &Row<'_>, at: usize) -> rusqlite::Result<PeriodDays> {
    Ok(PeriodDays {
        start: day(row, at)?.ok_or(rusqlite::Error::InvalidQuery)?,
        end: day(row, at + 1)?,
        notice_by: day(row, at + 2)?,
    })
}

fn terms_row(row: &Row<'_>) -> rusqlite::Result<Terms> {
    Ok(Terms {
        name: row.get(0)?,
        kind: word(row, 1, TermsKind::named)?,
        role: word(row, 2, TermsRole::named)?,
        start: day(row, 3)?,
        end: day(row, 4)?,
        interlibrary_loan: word(row, 5, Allowed::named)?,
        remote_access: word(row, 6, Allowed::named)?,
        printing: word(row, 7, Allowed::named)?,
        visitors: word(row, 8, Allowed::named)?,
        at_once: row.get(9)?,
        address: row.get(10)?,
        paper_at: row.get(11)?,
        note: row.get(12)?,
    })
}

/// Every agreement, for the list.
pub(super) fn lines(connection: &Connection) -> rusqlite::Result<Vec<AgreementLine>> {
    connection
        .prepare_cached(
            "SELECT a.id, a.name, v.name, a.description, a.state,
                    (SELECT CASE WHEN count(*) = count(p.end_day) THEN max(p.end_day) END
                     FROM online_agreement_periods p WHERE p.agreement_id = a.id)
             FROM online_agreements a LEFT JOIN vendors v ON v.id = a.vendor_id",
        )?
        .query_map([], |row| {
            Ok(AgreementLine {
                id: AgreementId(row.get(0)?),
                name: row.get(1)?,
                vendor: row.get(2)?,
                description: row.get(3)?,
                state: word(row, 4, AgreementState::named)?,
                ends_on: day(row, 5)?,
            })
        })?
        .collect()
}

pub(super) fn names(connection: &Connection) -> rusqlite::Result<Vec<(AgreementId, String)>> {
    connection
        .prepare_cached("SELECT id, name FROM online_agreements ORDER BY name COLLATE NAMES, id")?
        .query_map([], |row| Ok((AgreementId(row.get(0)?), row.get(1)?)))?
        .collect()
}

/// The agreements that name `id`, with what each says of it (item 11).
pub(super) fn related_to(
    connection: &Connection,
    id: AgreementId,
) -> rusqlite::Result<Vec<RelatedAgreement>> {
    connection
        .prepare_cached(
            "SELECT a.id, a.name, r.kind
             FROM online_agreement_relations r JOIN online_agreements a ON a.id = r.agreement_id
             WHERE r.related_id = ?1 ORDER BY a.name COLLATE NAMES, a.id",
        )?
        .query_map([id.0], |row| {
            Ok(RelatedAgreement {
                id: AgreementId(row.get(0)?),
                name: row.get(1)?,
                kind: word(row, 2, RelationKind::named)?,
            })
        })?
        .collect()
}

/// What the active agreements warn of on `today`, soonest first (item 13).
pub(super) fn warned(
    connection: &Connection,
    today: Date,
    notice_days: u16,
) -> rusqlite::Result<Vec<WarnedAgreement>> {
    type Active = (String, Option<String>, RenewalIntent, Vec<PeriodDays>);
    let mut active: BTreeMap<i64, Active> = BTreeMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT p.start_day, p.end_day, p.notice_day, a.id, a.name, v.name, a.intent
         FROM online_agreements a
         JOIN online_agreement_periods p ON p.agreement_id = a.id
         LEFT JOIN vendors v ON v.id = a.vendor_id
         WHERE a.state = 'active'",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let days = days(row, 0)?;
        let (name, vendor) = (row.get(4)?, row.get(5)?);
        let intent = word(row, 6, RenewalIntent::named)?;
        active
            .entry(row.get(3)?)
            .or_insert((name, vendor, intent, Vec::new()))
            .3
            .push(days);
    }
    let mut warned: Vec<WarnedAgreement> = active
        .into_iter()
        .flat_map(|(id, (name, vendor, intent, periods))| {
            let state = (AgreementState::Active, intent);
            agreement_warnings(state, &periods, today, notice_days)
                .into_iter()
                .map(move |warning| WarnedAgreement {
                    id: AgreementId(id),
                    name: name.clone(),
                    vendor: vendor.clone(),
                    warning,
                })
        })
        .collect();
    warned.sort_by_key(|one| (one.warning.day(), one.id));
    Ok(warned)
}
