// SPDX-License-Identifier: GPL-3.0-or-later
//! How what the library knows of the books it takes home ends: with the service, with the
//! agreement, with the patron, and for past visits after some days (items 6, 7, 12, 15 and 16).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::{Connection, params};

/// The commands of the log that name a patron in the service, and nobody in them any more.
const UNNAME: &str = "UPDATE audit_log
     SET command = json_replace(command, '$.HomeDelivery.Join.patron', 0,
                                '$.HomeDelivery.Change.patron', 0,
                                '$.HomeDelivery.Agree.patron', 0,
                                '$.HomeDelivery.End.patron', 0,
                                '$.HomeDelivery.AddVisit.patron', 0,
                                '$.HomeDelivery.ChangeVisit.patron', 0,
                                '$.HomeDelivery.RemoveVisit.patron', 0)
     WHERE seq IN (SELECT audit_seq FROM audit_entities WHERE entity_kind = ?1 AND entity_id = ?2)
        OR (kind = 'home_delivery.end'
            AND json_extract(command, '$.HomeDelivery.End.patron') = ?2)";

/// The commands of the log that name `?1` as a helper, and nobody in them any more.
const UNNAME_HELPER: [&str; 2] = [
    "UPDATE audit_log
     SET command = json_replace(command, '$.HomeDelivery.Help.patron', 0,
                                '$.HomeDelivery.StopHelping.patron', 0)
     WHERE kind IN ('home_delivery.help', 'home_delivery.stop_helping')
       AND ?1 IN (json_extract(command, '$.HomeDelivery.Help.patron'),
                  json_extract(command, '$.HomeDelivery.StopHelping.patron'))",
    "UPDATE audit_log
     SET command = json_replace(command, '$.HomeDelivery.AddVisit.visit.chooser', NULL,
                                '$.HomeDelivery.AddVisit.visit.deliverer', NULL,
                                '$.HomeDelivery.ChangeVisit.visit.chooser', NULL,
                                '$.HomeDelivery.ChangeVisit.visit.deliverer', NULL)
     WHERE kind IN ('home_delivery.add_visit', 'home_delivery.change_visit')
       AND ?1 IN (json_extract(command, '$.HomeDelivery.AddVisit.visit.chooser'),
                  json_extract(command, '$.HomeDelivery.AddVisit.visit.deliverer'),
                  json_extract(command, '$.HomeDelivery.ChangeVisit.visit.chooser'),
                  json_extract(command, '$.HomeDelivery.ChangeVisit.visit.deliverer'))",
];

/// Item 6: everything of the service of a patron goes, and the log no longer says whose it was.
pub(super) fn end(db: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    let of_service = params![AuditEntity::HomeDelivery.number(), patron.0];
    db.execute(UNNAME, of_service)?;
    db.execute(
        "DELETE FROM audit_entities WHERE entity_kind = ?1 AND entity_id = ?2",
        of_service,
    )?;
    for sql in [
        "DELETE FROM home_delivery_visits WHERE patron_id = ?1",
        "DELETE FROM home_delivery_profiles WHERE patron_id = ?1",
    ] {
        db.execute(sql, [patron.0])?;
    }
    Ok(())
}

/// Item 8: whether the patron helped; they leave every visit, and the log.
pub(super) fn stop_helping(db: &Connection, patron: PatronId) -> rusqlite::Result<bool> {
    let helped = db.execute(
        "DELETE FROM home_delivery_helpers WHERE patron_id = ?1",
        [patron.0],
    )?;
    if helped == 0 {
        return Ok(false);
    }
    db.execute(
        "DELETE FROM home_delivery_visit_helpers WHERE patron_id = ?1",
        [patron.0],
    )?;
    for sql in UNNAME_HELPER {
        db.execute(sql, [patron.0])?;
    }
    Ok(true)
}

/// Item 15: the record is anonymized or deleted.
pub(crate) fn forget_patron(db: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    let is_in = db
        .prepare_cached("SELECT 1 FROM home_delivery_profiles WHERE patron_id = ?1")?
        .exists([patron.0])?;
    if is_in {
        end(db, patron)?;
    }
    stop_helping(db, patron)?;
    Ok(())
}

/// Item 15: the service of the record that stays is kept, or the other's comes when it has
/// none; the visits that do not repeat come along, and so does helping.
pub(crate) fn merge(db: &Connection, keeper: PatronId, merged: PatronId) -> rusqlite::Result<()> {
    for sql in [
        "INSERT OR IGNORE INTO home_delivery_profiles
             (patron_id, row_version, weekday, weeks, materials, subjects, authors, note,
              agreed_on, until)
         SELECT ?1, row_version, weekday, weeks, materials, subjects, authors, note, agreed_on,
                until
         FROM home_delivery_profiles WHERE patron_id = ?2",
        "UPDATE OR IGNORE home_delivery_visits SET patron_id = ?1 WHERE patron_id = ?2",
        "INSERT INTO home_delivery_helpers (patron_id, chooses, delivers)
         SELECT ?1, chooses, delivers FROM home_delivery_helpers WHERE patron_id = ?2
         ON CONFLICT (patron_id) DO UPDATE
             SET chooses = max(chooses, excluded.chooses),
                 delivers = max(delivers, excluded.delivers)",
        "UPDATE home_delivery_visit_helpers SET patron_id = ?1 WHERE patron_id = ?2",
    ] {
        db.execute(sql, params![keeper.0, merged.0])?;
    }
    for sql in [
        "DELETE FROM home_delivery_visits WHERE patron_id = ?1",
        "DELETE FROM home_delivery_profiles WHERE patron_id = ?1",
        "DELETE FROM home_delivery_helpers WHERE patron_id = ?1",
    ] {
        db.execute(sql, [merged.0])?;
    }
    db.execute(
        "UPDATE OR IGNORE audit_entities SET entity_id = ?1
         WHERE entity_kind = ?3 AND entity_id = ?2",
        params![keeper.0, merged.0, AuditEntity::HomeDelivery.number()],
    )?;
    Ok(())
}

/// The daily run: the agreements that ended, and the visits that are too old (items 7 and 12).
pub(crate) fn retain(
    db: &Connection,
    policy: &CirculationPolicy,
    today: Date,
) -> rusqlite::Result<()> {
    let ended: Vec<i64> = db
        .prepare_cached("SELECT patron_id FROM home_delivery_profiles WHERE until < ?1")?
        .query_map([today.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for patron in ended {
        end(db, PatronId(patron))?;
    }
    if let Some(oldest) = crate::patron_retention::before(today, policy.past_visit_days().value) {
        db.execute("DELETE FROM home_delivery_visits WHERE day < ?1", [oldest])?;
    }
    Ok(())
}
