// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes the patron off the logged commands of their ended loans and holds
//! (docs/specs/circulation/lgpd.md, items 35 to 39): without it the audit log would be a
//! reading history of every patron, kept without consent.
//!
//! The command loses the patron and leaves the patron's History; the rest of it stays, in
//! the Item's History too.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::patrons::HistoryPart;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, params};

use crate::StoreError;

/// The logged commands of a loan that has ended (`a`, linked to the patron by `e`).
///
/// A loan still open began at the checkout that carries its moment, and every later command
/// of the Item is part of it; a loan without such a checkout (it came from Koha) keeps them
/// all. A command that links no Item (its barcode changed before migration 216) counts as
/// ended when the patron has no loan. `?1` is the patrons' kind, `?2` the Items'.
const ENDED_LOAN: &str =
    "(a.kind IN ('circ.checkout', 'circ.undo_checkout', 'circ.renew', 'circ.checkin')
      OR (a.kind = 'offline.apply'
          AND json_extract(a.command, '$.Offline.Apply.act') <> 'Payment'))
    AND NOT EXISTS (
        SELECT 1 FROM audit_entities i JOIN loans l ON l.item_id = i.entity_id
        WHERE i.audit_seq = a.seq AND i.entity_kind = ?2 AND l.patron_id = e.entity_id
          AND a.seq >= coalesce((
              SELECT max(c.seq) FROM audit_entities t JOIN audit_log c ON c.seq = t.audit_seq
              WHERE t.entity_kind = ?2 AND t.entity_id = l.item_id AND c.kind IN ('circ.checkout', 'offline.apply')
                AND coalesce(json_extract(c.command, '$.Circulation.Checkout.at'),
                             json_extract(c.command, '$.Offline.Apply.moment')) = l.issued_at), 0))
    AND (EXISTS (SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?2)
         OR NOT EXISTS (SELECT 1 FROM loans l WHERE l.patron_id = e.entity_id))";

/// The logged commands of a hold that has ended, as [`ENDED_LOAN`] reads loans. `?3` is the
/// holds' kind. An open hold may carry the number of one that ended, so its commands are
/// those from the last one that placed that number on. A check-in names a hold only when it
/// ended one whose patron had asked to cancel it.
const ENDED_HOLD: &str = "(a.kind IN ('circ.place_hold', 'circ.hold_any_edition',
                                      'circ.take_edition_out', 'circ.cancel_hold', 'circ.suspend_hold',
                                      'circ.act_on_waiting_holds', 'circ.collect_waiting_hold',
                                      'circ.request_hold_cancellation', 'circ.move_hold',
                                      'circ.change_hold_pickup')
     OR (a.kind = 'circ.checkin' AND EXISTS (
         SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?3)))
    AND NOT EXISTS (
        SELECT 1 FROM audit_entities i JOIN holds h ON h.id = i.entity_id
        WHERE i.audit_seq = a.seq AND i.entity_kind = ?3 AND h.patron_id = e.entity_id
          AND a.seq >= coalesce((
              SELECT max(c.seq) FROM audit_entities t JOIN audit_log c ON c.seq = t.audit_seq
              WHERE t.entity_kind = ?3 AND t.entity_id = h.id 
                AND c.kind IN ('circ.place_hold', 'circ.hold_any_edition')), 0))
    AND (EXISTS (SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?3)
         OR NOT EXISTS (SELECT 1 FROM holds h WHERE h.patron_id = e.entity_id))";

/// Takes `patron` off the lines of their ended loans, ended holds or both; how many lines.
pub(crate) fn forget(
    connection: &Connection,
    patron: PatronId,
    part: HistoryPart,
) -> Result<usize, StoreError> {
    let mut lines = 0;
    for (wanted, ended) in [(part.loans(), ENDED_LOAN), (part.holds(), ENDED_HOLD)] {
        if wanted {
            lines += take_off(connection, ended, "e.entity_id = ?4", patron.0)?;
        }
    }
    if part.loans() {
        lines += crate::offline::forget(connection, Some(patron), None)?;
    }
    Ok(lines)
}

/// The daily run (item 37): the ended loans and holds of every patron who keeps no reading
/// history now, and of any patron those written before `cutoff`; how many lines.
pub(crate) fn apply(connection: &Connection, cutoff: Option<&str>) -> Result<usize, StoreError> {
    let mut lines = 0;
    for ended in [ENDED_LOAN, ENDED_HOLD] {
        lines += take_off(
            connection,
            ended,
            // A line from before the log kept times (migration 37) is older than any period.
            "(NOT EXISTS (SELECT 1 FROM patrons p WHERE p.id = e.entity_id
                            AND p.reading_history = 1 AND p.anonymized_at IS NULL)
              OR (?4 IS NOT NULL AND coalesce(substr(a.at, 1, 10), '') < ?4))",
            cutoff,
        )?;
    }
    lines += crate::offline::forget(connection, None, cutoff)?;
    Ok(lines)
}

/// Takes the patron off each line that `ended` and `whose` choose, both fixed texts; `value`
/// is `?4` of `whose`.
fn take_off(
    connection: &Connection,
    ended: &str,
    whose: &str,
    value: impl rusqlite::ToSql,
) -> Result<usize, StoreError> {
    let patrons = AuditEntity::Patron.number();
    let found = connection
        .prepare_cached(&format!(
            "SELECT e.entity_id, a.seq FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND {whose} AND {ended}"
        ))?
        .query_map(
            params![
                patrons,
                AuditEntity::Item.number(),
                AuditEntity::Hold.number(),
                value
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    for (patron, seq) in &found {
        connection
            .prepare_cached(
                // A checkout also ends the loan of whoever had the Item (desk-exceptions.md,
                // item 31): forgetting that one leaves the borrower's name where it is.
                "UPDATE audit_log SET command = json_replace(command,
                     '$.Circulation.Checkout.patron',
                         nullif(json_extract(command, '$.Circulation.Checkout.patron'), ?2),
                     '$.Circulation.Renew.by_patron', NULL,
                     '$.Circulation.UndoCheckout.patron', NULL,
                     '$.Circulation.PlaceHold.patron', NULL, '$.Circulation.CancelHold.patron', NULL,
                     '$.Circulation.PlaceHoldAtTerminal.patron', NULL,
                     '$.Circulation.HoldAnyEdition.patron', NULL,
                     '$.Circulation.TakeEditionOut.patron', NULL,
                     '$.Circulation.SuspendHold.patron', NULL,
                     '$.Circulation.RequestHoldCancellation.patron', NULL,
                     '$.Circulation.ChangeHoldPickup.patron', NULL)
                 WHERE seq = ?1",
            )?
            .execute([seq, patron])?;
        connection
            .prepare_cached(
                "DELETE FROM audit_entities
                 WHERE entity_kind = ?1 AND entity_id = ?2 AND audit_seq = ?3",
            )?
            .execute(params![patrons, patron, seq])?;
    }
    Ok(found.len())
}

/// The rows of the loans and holds an older version logged while switching from Koha give
/// way to their count, as the switch logs them now (item 38); how many commands changed.
pub(crate) fn count_switched(connection: &Connection) -> Result<usize, StoreError> {
    let mut changed = 0;
    for (kind, lists) in [
        (
            "patrons.migrate_koha_circulation",
            "$.Patrons.MigrateKohaCirculation",
        ),
        (
            "patrons.migrate_koha_history",
            "$.Patrons.MigrateKohaHistory",
        ),
    ] {
        changed += connection.execute(
            "UPDATE audit_log SET command = json_object('rows', (
                 SELECT coalesce(sum(json_array_length(list.value)), 0)
                 FROM json_each(command, ?2) list
                 WHERE list.type = 'array' AND list.key <> 'reasons'))
             WHERE kind = ?1 AND json_type(command, ?2) = 'object'",
            [kind, lists],
        )?;
    }
    Ok(changed)
}
