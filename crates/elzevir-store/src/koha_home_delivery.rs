// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_home_delivery`: the housebound patrons of Koha
//! (docs/specs/circulation/home-delivery.md, items 18 and 19).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaHomeBatch, KohaHomeMigrated, KohaHomePatron, KohaHomeVisit};
use elzevir_domain::home_delivery::asked_until;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::cached::CachedStatements as _;
use crate::koha_circulation::patron;
use crate::{CommandFailed, StoreError, WriteTx};

/// Adds what is not here yet, so that a second run adds nothing.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    batch: &KohaHomeBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let today = tx.at()?.date();
    let days = tx.circulation_policy()?.past_visit_days().value;
    let oldest = crate::patron_retention::before(today, days).unwrap_or_default();
    let mut done = KohaHomeMigrated::default();
    for helper in &batch.helpers {
        let Ok(id) = patron(db, helper.borrowernumber)? else {
            done.patrons_left += 1;
            continue;
        };
        done.helpers += db
            .execute_cached(
                "INSERT OR IGNORE INTO home_delivery_helpers (patron_id, chooses, delivers)
                 VALUES (?1, ?2, ?3)",
                params![id, helper.chooses, helper.delivers],
            )
            .map_err(StoreError::from)?;
    }
    for one in &batch.patrons {
        add(db, one, (today, &oldest), &mut done)?;
    }
    Ok(WriteOutput::KohaHomeDeliveryBrought(done))
}

/// A patron, in the service with the agreement still to be asked.
fn add(
    db: &Connection,
    koha: &KohaHomePatron,
    (today, oldest): (Date, &str),
    done: &mut KohaHomeMigrated,
) -> Result<(), StoreError> {
    let Ok(id) = patron(db, koha.borrowernumber)? else {
        done.patrons_left += 1;
        return Ok(());
    };
    let plan = &koha.plan;
    let added = db.execute_cached(
        "INSERT OR IGNORE INTO home_delivery_profiles
             (patron_id, weekday, weeks, materials, subjects, authors, note, agreed_on, until)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8)",
        params![
            id,
            plan.weekday,
            plan.weeks,
            plan.materials,
            plan.subjects,
            plan.authors,
            plan.note,
            asked_until(today).to_string(),
        ],
    )?;
    if added == 0 {
        // What the library did here since then stays.
        done.patrons_existing += 1;
        return Ok(());
    }
    done.patrons += 1;
    for visit in &koha.visits {
        if visit.day.to_string().as_str() >= oldest && add_visit(db, id, visit)? {
            done.visits += 1;
        } else {
            done.visits_left += 1;
        }
    }
    Ok(())
}

/// Whether the visit was added: one that repeats the day and the part of it was not. Who helped
/// and is not a helper any more does not come with it.
fn add_visit(db: &Connection, patron_id: i64, visit: &KohaHomeVisit) -> Result<bool, StoreError> {
    let added = db.execute_cached(
        "INSERT OR IGNORE INTO home_delivery_visits (patron_id, day, part) VALUES (?1, ?2, ?3)",
        params![patron_id, visit.day.to_string(), visit.part],
    )?;
    if added == 0 {
        return Ok(false);
    }
    let id = db.last_insert_rowid();
    for (task, helper) in [("choose", visit.chooser), ("deliver", visit.deliverer)] {
        let Some(Ok(helper)) = helper.map(|helper| patron(db, helper)).transpose()? else {
            continue;
        };
        db.execute_cached(
            "INSERT INTO home_delivery_visit_helpers (visit_id, task, patron_id)
             SELECT ?1, ?2, patron_id FROM home_delivery_helpers
             WHERE patron_id = ?3 AND CASE ?2 WHEN 'choose' THEN chooses ELSE delivers END",
            params![id, task, helper],
        )?;
    }
    Ok(true)
}
