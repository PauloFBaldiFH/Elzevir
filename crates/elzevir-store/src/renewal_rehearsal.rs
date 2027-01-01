// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.rehearse_renewals`: what the renewal of a patron's loans would give
//! (docs/specs/circulation/renewal.md, item 23).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::loans::{RenewRefusal, RenewRequest};
use elzevir_app::renewal_rehearsal::{
    MAX_LOANS, RehearsalRefusal, RehearsedRenewal, RenewalRehearsal, ShownRenewal,
};
use elzevir_domain::policy::CirculationPolicy;
use rusqlite::Connection;

use crate::renewals::{renew, zoned};
use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// Renews each loan by the renewal itself, one after the other, and takes it all back. So
/// what one renewal changes for the next is in the answer.
pub(crate) fn rehearse(
    connection: &Connection,
    asked: &RenewalRehearsal,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, Failed> {
    let mut loans = loans(connection, asked).map_err(StoreError::from)?;
    if loans.len() > MAX_LOANS {
        let refusal = RehearsalRefusal::TooMany { loans: loans.len() };
        return Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Rehearsal(refusal),
        )));
    }
    // On an error the writer takes the whole command back, these savepoints with it.
    savepoint(connection, "SAVEPOINT rehearsal")?;
    for loan in &mut loans {
        if loan.barcode.is_empty() {
            continue;
        }
        let request = RenewRequest {
            barcode: loan.barcode.clone(),
            override_limit: false,
            exception: None,
            desk: asked.desk,
            at: asked.at.clone(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        };
        loan.outcome = match renew(connection, (&request, None), (policy, &policy.renewal())) {
            Ok(WriteOutput::Circulation(CirculationOutput::Renewed(renewed))) => Ok(ShownRenewal {
                loan: loan.loan,
                before: loan.before.clone(),
                after: renewed.due.date(),
                fine: renewed.fine,
            }),
            // A refused renewal wrote nothing, so there is nothing of its own to take back.
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
                refusal,
            )))) => Err(refusal),
            Err(failed) => return Err(failed),
            Ok(_) => continue,
        };
    }
    savepoint(connection, "ROLLBACK TO rehearsal; RELEASE rehearsal")?;
    let rehearsed = CirculationOutput::RenewalsRehearsed(loans);
    Ok(WriteOutput::Circulation(rehearsed))
}

fn savepoint(connection: &Connection, sql: &str) -> Result<(), StoreError> {
    connection.execute_batch(sql).map_err(StoreError::from)
}

/// The patron's loans in the order of their record, not renewed yet.
fn loans(
    connection: &Connection,
    asked: &RenewalRehearsal,
) -> rusqlite::Result<Vec<RehearsedRenewal>> {
    let mut statement = connection.prepare_cached(
        "SELECT l.id, coalesce(i.barcode, ''), n.title, l.due
         FROM loans l JOIN items i ON i.id = l.item_id JOIN instances n ON n.id = i.instance_id
         WHERE l.patron_id = ?1",
    )?;
    let loans = statement.query_map([asked.patron.0], |row| {
        Ok(RehearsedRenewal {
            loan: row.get(0)?,
            barcode: row.get(1)?,
            title: row.get(2)?,
            before: zoned(&row.get::<_, String>(3)?, 3)?,
            // What a loan without a barcode keeps: the desk renews by the barcode.
            outcome: Err(RenewRefusal::UnknownBarcode),
        })
    })?;
    let mut loans = loans.collect::<rusqlite::Result<Vec<_>>>()?;
    loans.retain(|loan| asked.due_until.is_none_or(|day| loan.before.date() <= day));
    // The text sorts wrongly across time-zone offsets; the instants do not.
    loans.sort_by(|a, b| {
        let instants = a.before.timestamp().cmp(&b.before.timestamp());
        instants.then_with(|| a.barcode.cmp(&b.barcode))
    });
    Ok(loans)
}
