// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps the notices that went out from being a reading history the patron asked to forget
//! (docs/specs/circulation/lgpd.md, items 39a and 39b): the Item leaves the notice of a loan
//! or a hold that ended.

use elzevir_app::patrons::HistoryPart;
use elzevir_domain::patron::PatronId;
use rusqlite::Connection;

/// The Items of the notices `n` that no longer wait to go, when what each was about has ended:
/// the patron has no loan of the Item made before the notice went, no hold with it, and no
/// charge for it still open that an overdue notice led to. `?1` is the patron.
///
/// A notice that waits keeps its Items, because its text is written when it goes.
macro_rules! ended {
    ($kinds:literal) => {
        concat!(
            "DELETE FROM notice_items AS x WHERE EXISTS (
                 SELECT 1 FROM notices n
                 WHERE n.id = x.notice_id AND n.status <> 'pending' AND n.patron_id = ?1
                   AND n.kind ",
            $kinds,
            "
                   AND NOT EXISTS (SELECT 1 FROM loans l
                                   WHERE l.item_id = x.item_id AND l.patron_id = n.patron_id
                                     AND l.issued_at <= coalesce(n.sent_at, n.created_at))
                   AND NOT EXISTS (SELECT 1 FROM holds h
                                   WHERE h.item_id = x.item_id AND h.patron_id = n.patron_id)
                   AND NOT (n.kind = 'OVERDUE' AND EXISTS (
                           SELECT 1 FROM account_lines a
                           WHERE a.item_id = x.item_id AND a.patron_id = n.patron_id
                             AND a.outstanding > 0)))"
        )
    };
}

/// Takes the Items off the notices of `patron` about ended loans, ended holds or both, at
/// once; how many.
pub(crate) fn forget(
    connection: &Connection,
    patron: PatronId,
    part: HistoryPart,
) -> rusqlite::Result<usize> {
    let mut items = 0;
    for (wanted, sql) in [
        (part.loans(), ended!("NOT IN ('HOLD', 'HOLD_REMINDER')")),
        (part.holds(), ended!("IN ('HOLD', 'HOLD_REMINDER')")),
    ] {
        if wanted {
            items += connection.prepare_cached(sql)?.execute([patron.0])?;
        }
    }
    Ok(items)
}
