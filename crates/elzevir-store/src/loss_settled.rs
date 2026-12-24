// SPDX-License-Identifier: GPL-3.0-or-later
//! What settling the charge for a lost Item does to the Item and to its loan
//! (docs/specs/circulation/lost-items.md, item 21; return-claims.md, item 6).

use elzevir_domain::account::{CreditType, DebitType};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::return_claims::{set_lost, still_out};
use crate::returns::{LoanEnd, close_loan};

/// When `credit` leaves nothing owed of the loss `debit` charges, gives the Item the lost
/// status the library chose for a loss paid, or written off, and ends the loan if it is still
/// open: only a claim, or Koha before the switch, leaves such a loan open. Returns the Item
/// whose loss was settled.
///
/// An Item found since, whose charge the rules did not give back, keeps its status. Koha
/// marks it lost again.
///
/// Koha: `Koha::Account::Line::apply`, with `onpayment` in `MarkLostItemsAsReturned`.
pub(crate) fn loss_settled(
    connection: &Connection,
    (credit, debit): (i64, i64),
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<ItemId>> {
    let settled: Option<(ItemId, i64, bool, Option<i64>)> = connection
        .prepare_cached(
            "SELECT i.id, i.lost, c.credit_type = ?3, l.id
             FROM account_lines a
             JOIN account_lines c ON c.id = ?2
             JOIN items i ON i.id = a.item_id
             LEFT JOIN loans l ON l.id = a.loan_id AND l.item_id = a.item_id
             WHERE a.id = ?1 AND a.debit_type = ?4 AND a.outstanding = 0",
        )?
        .query_row(
            params![
                debit,
                credit,
                CreditType::Writeoff.code(),
                DebitType::Lost.code()
            ],
            |row| Ok((ItemId(row.get(0)?), row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((item, lost, written_off, loan)) = settled else {
        return Ok(None);
    };
    let status = if written_off {
        policy.update_item_lost_status_when_writeoff()
    } else {
        policy.update_item_lost_status_when_paid()
    };
    let status = i64::from(status.value);
    if status != 0 && lost != 0 && lost != status {
        set_lost(connection, item, status, &now.to_string())?;
    }
    if let Some(loan) = loan
        && let Some(holding) = still_out(connection, loan)?
    {
        let end = LoanEnd {
            returned: now,
            now,
            branch: holding,
            policy,
        };
        close_loan(connection, loan, &end)?;
    }
    Ok(Some(item))
}
