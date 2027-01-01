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

/// The kinds of the logged commands of a loan.
const LOAN: &[&str] = &[
    "circ.checkout",
    "circ.undo_checkout",
    "circ.renew",
    "circ.checkin",
];

/// Those of a loan that lose the patron only when the patron asks. A note about a loan is
/// written while it is open and says something of the book (loan-notes.md, item 12).
const LOAN_ASKED: &[&str] = &["circ.write_loan_note", "circ.remove_loan_note"];

/// The kinds of the logged commands of a hold.
const HOLD: &[&str] = &[
    "circ.place_hold",
    "circ.hold_any_edition",
    "circ.take_edition_out",
    "circ.cancel_hold",
    "circ.suspend_hold",
    "circ.act_on_waiting_holds",
    "circ.collect_waiting_hold",
    "circ.request_hold_cancellation",
    "circ.move_hold",
    "circ.change_hold_pickup",
];

/// Those of a hold that lose the patron only when the patron asks.
const HOLD_ASKED: &[&str] = &["circ.not_on_shelf", "circ.expire_holds"];

/// Those of a recall (recall.md, item 24), which name whoever has the Item and whoever waits
/// for it: each leaves once neither a loan nor a hold of theirs in the line is open.
const RECALL: &[&str] = &["recalls.ask", "recalls.withdraw"];

/// Those of the bookings (bookings.md, item 24): the patron leaves once they have no open
/// booking of the title.
const BOOKING: &[&str] = &[
    "bookings.make",
    "bookings.change",
    "bookings.cancel",
    "bookings.close",
    "bookings.set_policies",
    "bookings.set_item",
];

/// How far the patron leaves the log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The daily run and an anonymization: the lines they have taken since item 35. The run
    /// erases nothing more of what a library already has (Paulo, 2026-12-29).
    Usual,
    /// The patron asked to forget their history: every line that says it (item 35a).
    Asked,
}

impl Reach {
    /// The kinds of `usual`, with those of `asked` when the patron asked, as SQL text; they
    /// are constants of this file.
    fn kinds(self, usual: &[&str], asked: &[&str]) -> String {
        let more = if self == Reach::Asked { asked } else { &[] };
        format!("'{}'", [usual, more].concat().join("', '"))
    }
}

/// The other kinds that put a patron and an Item or a hold in one line, and why the patron
/// stays there.
const KEPT: &[(&str, &str)] = &[
    (
        "offline.apply",
        "read apart: its payments stay, the rest goes with the loan",
    ),
    ("circ.pay", MONEY),
    ("circ.manual_charge", MONEY),
    ("circ.manual_credit", MONEY),
    ("circ.charge_request", MONEY),
    ("circ.discount", MONEY),
    ("circ.refund", MONEY),
    ("circ.use_credits", MONEY),
    ("circ.claim_returned", CLAIM),
    ("circ.settle_return_claim", CLAIM),
    (
        "patrons.close_account",
        "names holds by number, which leads to no title once they end",
    ),
];

const MONEY: &str = "the library's financial record (item 36)";
const CLAIM: &str = "a dispute about the Item, with a period of its own (return-claims.md)";

/// Whether the lists above say what becomes of the patron in a line of `kind`, which names
/// them beside an Item or a hold.
pub(crate) fn is_declared(kind: &str) -> bool {
    [LOAN, LOAN_ASKED, HOLD, HOLD_ASKED, RECALL, BOOKING]
        .iter()
        .any(|kinds| kinds.contains(&kind))
        || KEPT.iter().any(|(kept, _)| *kept == kind)
}

/// The logged commands of a loan that has ended (`a`, linked to the patron by `e`).
///
/// A loan still open began at the checkout that carries its moment, and every later command
/// of the Item is part of it; a loan without such a checkout (it came from Koha) keeps them
/// all. A command that links no Item (its barcode changed before migration 216) counts as
/// ended when the patron has no loan. `?1` is the patrons' kind, `?2` the Items'.
fn ended_loan(reach: Reach) -> String {
    format!(
        "(a.kind IN ({})
      OR (a.kind = 'offline.apply'
          AND json_extract(a.command, '$.Offline.Apply.act') <> 'Payment'))
    AND {}
    AND (EXISTS (SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?2)
         OR NOT EXISTS (SELECT 1 FROM loans l WHERE l.patron_id = e.entity_id))",
        reach.kinds(LOAN, LOAN_ASKED),
        no_open_loan(reach)
    )
}

/// The patron has no open loan the line is part of.
fn no_open_loan(reach: Reach) -> String {
    let at_terminal = if reach == Reach::Asked {
        "json_extract(c.command, '$.Circulation.CheckoutAtTerminal.at'),"
    } else {
        ""
    };
    format!(
        "NOT EXISTS (
        SELECT 1 FROM audit_entities i JOIN loans l ON l.item_id = i.entity_id
        WHERE i.audit_seq = a.seq AND i.entity_kind = ?2 AND l.patron_id = e.entity_id
          AND a.seq >= coalesce((
              SELECT max(c.seq) FROM audit_entities t JOIN audit_log c ON c.seq = t.audit_seq
              WHERE t.entity_kind = ?2 AND t.entity_id = l.item_id AND c.kind IN ('circ.checkout', 'offline.apply')
                AND coalesce(json_extract(c.command, '$.Circulation.Checkout.at'),
                             {at_terminal}
                             json_extract(c.command, '$.Offline.Apply.moment')) = l.issued_at), 0))"
    )
}

/// The logged commands of a hold that has ended, as [`ended_loan`] reads loans. `?3` is the
/// holds' kind. An open hold may carry the number of one that ended, so its commands are
/// those from the last one that placed that number on. A check-in names a hold only when it
/// ended one whose patron had asked to cancel it.
fn ended_hold(reach: Reach) -> String {
    format!(
        "(a.kind IN ({})
     OR (a.kind = 'circ.checkin' AND EXISTS (
         SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?3)))
    AND {NO_OPEN_HOLD}
    AND (EXISTS (SELECT 1 FROM audit_entities i WHERE i.audit_seq = a.seq AND i.entity_kind = ?3)
         OR NOT EXISTS (SELECT 1 FROM holds h WHERE h.patron_id = e.entity_id))",
        reach.kinds(HOLD, HOLD_ASKED)
    )
}

/// The patron has no open hold the line is about.
const NO_OPEN_HOLD: &str = "NOT EXISTS (
        SELECT 1 FROM audit_entities i JOIN holds h ON h.id = i.entity_id
        WHERE i.audit_seq = a.seq AND i.entity_kind = ?3 AND h.patron_id = e.entity_id
          AND a.seq >= coalesce((
              SELECT max(c.seq) FROM audit_entities t JOIN audit_log c ON c.seq = t.audit_seq
              WHERE t.entity_kind = ?3 AND t.entity_id = h.id
                AND c.kind IN ('circ.place_hold', 'circ.hold_any_edition')), 0))";

/// The logged commands of a recall whose loan, for who had the Item, or whose hold, for who
/// waited for it, has ended.
fn ended_recall(reach: Reach) -> String {
    format!(
        "a.kind IN ({}) AND {} AND {NO_OPEN_HOLD}",
        reach.kinds(RECALL, &[]),
        no_open_loan(reach)
    )
}

/// The logged commands of the bookings of a title of which the patron has none open.
fn ended_booking(reach: Reach) -> String {
    format!(
        "a.kind IN ({}) AND NOT EXISTS (
        SELECT 1 FROM audit_entities i JOIN bookings b ON b.instance_id = i.entity_id
        WHERE i.audit_seq = a.seq AND i.entity_kind = {} AND b.patron_id = e.entity_id)",
        reach.kinds(BOOKING, &[]),
        AuditEntity::Instance.number()
    )
}

/// Takes `patron` off the lines of their ended loans, ended holds or both, and with the holds
/// off those of their bookings; how many lines.
pub(crate) fn forget(
    connection: &Connection,
    patron: PatronId,
    (part, reach): (HistoryPart, Reach),
) -> Result<usize, StoreError> {
    let mut lines = 0;
    for (wanted, ended) in [
        (part.loans(), ended_loan(reach)),
        (part.holds(), ended_hold(reach)),
        (part.loans() || part.holds(), ended_recall(reach)),
        (part.holds(), ended_booking(reach)),
    ] {
        if wanted {
            lines += take_off(connection, (&ended, reach), "e.entity_id = ?4", patron.0)?;
        }
    }
    if part.loans() {
        lines += crate::offline::forget(connection, Some(patron), None)?;
    }
    if part.loans() && reach == Reach::Asked {
        lines += leave_terminals(connection, patron)?;
    }
    Ok(lines)
}

/// The daily run (item 37): the ended loans and holds of every patron who keeps no reading
/// history now, and of any patron those written before `cutoff`; how many lines.
pub(crate) fn apply(connection: &Connection, cutoff: Option<&str>) -> Result<usize, StoreError> {
    let mut lines = 0;
    for ended in [
        ended_loan(Reach::Usual),
        ended_hold(Reach::Usual),
        ended_recall(Reach::Usual),
        ended_booking(Reach::Usual),
    ] {
        lines += take_off(
            connection,
            (&ended, Reach::Usual),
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

/// Takes `patron` off the text of the terminal loans whose line the daily run already took
/// off their History, which is how it says that the loan ended; how many.
fn leave_terminals(connection: &Connection, patron: PatronId) -> Result<usize, StoreError> {
    Ok(connection.execute(
        "UPDATE audit_log
         SET command = json_replace(command, '$.Circulation.CheckoutAtTerminal.patron', NULL)
         WHERE kind = 'circ.checkout'
           AND json_extract(command, '$.Circulation.CheckoutAtTerminal.patron') = ?1
           AND NOT EXISTS (SELECT 1 FROM audit_entities e
                           WHERE e.audit_seq = audit_log.seq AND e.entity_kind = ?2
                             AND e.entity_id = ?1)",
        params![patron.0, AuditEntity::Patron.number()],
    )?)
}

/// Takes the patron off each line that `ended` and `whose` choose, both fixed texts; `value`
/// is `?4` of `whose`.
fn take_off(
    connection: &Connection,
    (ended, reach): (&str, Reach),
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
    // A checkout at a terminal is logged under a name of its own, and a note about a loan as
    // its patron and Item alone.
    let more = if reach == Reach::Asked {
        "'$.Circulation.CheckoutAtTerminal.patron',
             nullif(json_extract(command, '$.Circulation.CheckoutAtTerminal.patron'), ?2),
         '$.patron', NULL,"
    } else {
        ""
    };
    for (patron, seq) in &found {
        connection
            .prepare_cached(&format!(
                // A checkout also ends the loan of whoever had the Item (desk-exceptions.md,
                // item 31): forgetting that one leaves the borrower's name where it is.
                "UPDATE audit_log SET command = json_replace(command,
                     '$.Circulation.Checkout.patron',
                         nullif(json_extract(command, '$.Circulation.Checkout.patron'), ?2),
                     '$.Circulation.Recall.Ask.patron',
                         nullif(json_extract(command, '$.Circulation.Recall.Ask.patron'), ?2),
                     '$.Circulation.Recall.OwnWithdraw.patron',
                         nullif(json_extract(command,
                             '$.Circulation.Recall.OwnWithdraw.patron'), ?2),
                     '$.Circulation.Booking.Make.patron', NULL,
                     '$.Circulation.Booking.OwnCancel.patron', NULL,
                     {more}
                     '$.Circulation.Renew.by_patron', NULL,
                     '$.Circulation.UndoCheckout.patron', NULL,
                     '$.Circulation.PlaceHold.patron', NULL, '$.Circulation.CancelHold.patron', NULL,
                     '$.Circulation.PlaceHoldAtTerminal.patron', NULL,
                     '$.Circulation.HoldAnyEdition.patron', NULL,
                     '$.Circulation.TakeEditionOut.patron', NULL,
                     '$.Circulation.SuspendHold.patron', NULL,
                     '$.Circulation.RequestHoldCancellation.patron', NULL,
                     '$.Circulation.ChangeHoldPickup.patron', NULL)
                 WHERE seq = ?1"
            ))?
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_declared_once_and_with_its_reason() {
        let kept: Vec<&str> = KEPT.iter().map(|(kind, _)| *kind).collect();
        let mut all = [LOAN, LOAN_ASKED, HOLD, HOLD_ASKED, RECALL, BOOKING, &kept].concat();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count, "a kind is in two lists");
        assert!(KEPT.iter().all(|(_, why)| !why.is_empty()));
        assert!(!is_declared("circ.pull_out_of_a_hat"));
    }
}
