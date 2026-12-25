// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library already knows of the patron and of the Item that a line names.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::loans::LoanId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension as _, params};

/// The patron with this card, or who had it before it was replaced.
pub(super) fn patron(connection: &Connection, card: &str) -> rusqlite::Result<Option<PatronId>> {
    connection
        .prepare_cached(
            "SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL
             UNION ALL
             SELECT p.id FROM patron_former_cards f JOIN patrons p ON p.id = f.patron_id
             WHERE f.cardnumber = ?1 AND p.anonymized_at IS NULL",
        )?
        .query_row([card.trim()], |row| row.get(0).map(PatronId))
        .optional()
}

/// The open loan of an Item.
pub(super) struct Loan {
    pub(super) id: LoanId,
    pub(super) patron: PatronId,
    pub(super) issued: Zoned,
    renewed: Option<String>,
}

impl Loan {
    /// Whether the loan began, or was renewed, after `moment`.
    pub(super) fn after(&self, moment: &Zoned) -> bool {
        self.issued > *moment
            || self
                .renewed
                .as_deref()
                .is_some_and(|renewed| local(renewed) > local(&moment.datetime().to_string()))
    }
}

/// The date and the time, to the second, of a moment as it is stored: stored moments are all
/// in the library's time zone, so these characters compare as the moments do.
fn local(stored: &str) -> &str {
    stored.get(..19).unwrap_or(stored)
}

pub(super) fn loan(connection: &Connection, item: i64) -> rusqlite::Result<Option<Loan>> {
    connection
        .prepare_cached(
            "SELECT id, patron_id, issued_at, renewed_at FROM loans WHERE item_id = ?1",
        )?
        .query_row([item], |row| {
            Ok(Loan {
                id: LoanId(row.get(0)?),
                patron: PatronId(row.get(1)?),
                issued: crate::returns::moment(row, 2)?,
                renewed: row.get(3)?,
            })
        })
        .optional()
}

/// Whether the Item passed a desk or an inventory after `moment`: it was read in or lent, by
/// the server or by another line, so what the line says is no longer how things are.
pub(super) fn seen_since(
    connection: &Connection,
    item: i64,
    moment: &Zoned,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM returned_loans WHERE item_id = ?1
                              AND max(substr(issued_at, 1, 19), substr(returned_at, 1, 19)) > ?2)
                 OR EXISTS (SELECT 1 FROM offline_lines WHERE item_id = ?1
                              AND state IN ('applied', 'known') AND made_at > ?2)
                 OR EXISTS (SELECT 1 FROM items WHERE id = ?1
                              AND substr(last_seen, 1, 10) > substr(?2, 1, 10))
                 OR EXISTS (SELECT 1 FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                            WHERE e.entity_kind = ?3 AND e.entity_id = ?1
                              AND a.kind IN ('circ.checkin', 'circ.checkout', 'circ.transfer')
                              AND substr(coalesce(
                                      json_extract(a.command, '$.Circulation.Checkin.at'),
                                      json_extract(a.command, '$.Circulation.Checkout.at'),
                                      json_extract(a.command, '$.Circulation.Transfer.at')),
                                  1, 19) > ?2)",
        )?
        .query_row(
            params![
                item,
                local(&moment.datetime().to_string()),
                AuditEntity::Item.number()
            ],
            |row| row.get(0),
        )
}
