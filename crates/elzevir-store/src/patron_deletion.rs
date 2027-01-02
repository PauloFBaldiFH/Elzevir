// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.delete`: a record made by mistake goes completely, and only while nothing ever
//! happened with it (docs/specs/circulation/lgpd.md, items 40 to 47; evolution roadmap item
//! W2-27).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_data::personal_data::{Movement, PERSONAL_TABLES};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_migration::Keyed;
use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

/// Every kind of movement of `patron`, once each (item 41): the rows the declaration of
/// personal data calls movement, the day of the latest checkout, which stays when a patron
/// keeps no reading history, and the circulation commands of the log that name them.
pub(crate) fn movement(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Vec<Movement>> {
    let has = |sql: &str| -> rusqlite::Result<bool> {
        Ok(connection
            .query_row(sql, [patron.0], |_| Ok(()))
            .optional()?
            .is_some())
    };
    let mut found = Vec::new();
    for table in PERSONAL_TABLES {
        for (link, kind) in table.movement {
            // Table and link are constants of the declaration, never input.
            if !found.contains(kind)
                && has(&format!(
                    "SELECT 1 FROM {} WHERE {link} = ?1 LIMIT 1",
                    table.table
                ))?
            {
                found.push(*kind);
            }
        }
    }
    if !found.contains(&Movement::Loans)
        && has("SELECT 1 FROM patrons WHERE id = ?1 AND last_issued_on IS NOT NULL")?
    {
        found.push(Movement::Loans);
    }
    let desk = connection
        .query_row(
            "SELECT 1 FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND a.kind LIKE 'circ.%' LIMIT 1",
            params![AuditEntity::Patron.number(), patron.0],
            |_| Ok(()),
        )
        .optional()?;
    if desk.is_some() {
        found.push(Movement::Desk);
    }
    found.sort_unstable();
    Ok(found)
}

/// Items 41 to 45: refused with the first kind of movement found; else the log loses the
/// person, and the record goes with the rows that only described it.
///
/// Koha: `Koha::Patron::safe_to_delete` and `delete` (`members/deletemem.pl`), which refuse
/// fewer records and keep a copy in `deletedborrowers`.
pub(crate) fn delete(
    connection: &Connection,
    patron: PatronId,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let on_file = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    if on_file.is_none() {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    let found = movement(connection, patron).map_err(StoreError::from)?;
    if let Some(kind) = found.first() {
        return Err(refused(PatronRefusal::HasMovement(*kind)));
    }
    crate::patron_privacy::forget_identities(connection, &[patron])?;
    crate::reports::library::kept::forget_patron(connection, patron).map_err(StoreError::from)?;
    crate::home_delivery::forget_patron(connection, patron).map_err(StoreError::from)?;
    // The declaration names the record itself first, and the others reference it.
    for table in PERSONAL_TABLES.iter().rev() {
        for link in table.links {
            if !table.movement.iter().any(|(movement, _)| movement == link) {
                connection
                    .execute(
                        &format!("DELETE FROM {} WHERE {link} = ?1", table.table),
                        [patron.0],
                    )
                    .map_err(StoreError::from)?;
            }
        }
    }
    connection
        .execute(
            "DELETE FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
            params![Keyed::Patron as i64, patron.0],
        )
        .map_err(StoreError::from)?;
    Ok(PatronOutput::Deleted(patron))
}
