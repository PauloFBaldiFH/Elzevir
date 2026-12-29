// SPDX-License-Identifier: GPL-3.0-or-later
//! The credits a lost Item gives: what a finding gives back, and the overdue fine forgiven
//! when the loss is declared (docs/specs/circulation/lost-items.md, items 4, 11 and 12).

use elzevir_domain::account::{CreditType, DebitType, OverdueStatus};
use elzevir_domain::catalog::{BranchId, Money};
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{OverdueLoan, void_credit};

/// The debit a credit is about, and what the credit's line says.
pub(crate) struct CreditOn {
    /// The debit.
    pub(crate) debit: i64,
    /// Whose account.
    pub(crate) patron: i64,
    /// The Item.
    pub(crate) item: i64,
    /// The loan the debit came from.
    pub(crate) loan: Option<i64>,
    /// The branch the credit belongs to, when there is one.
    pub(crate) branch: Option<BranchId>,
}

/// Writes a credit of `amount` and cancels `cancelled` of the debit with it; what is left
/// stays as the patron's credit. Returns its `account_lines.id`.
///
/// Koha: `Koha::Account::add_credit`, `Koha::Account::Line::apply`.
pub(crate) fn credit_debit(
    connection: &Connection,
    about: &CreditOn,
    kind: CreditType,
    (amount, cancelled): (Money, i64),
    at: &str,
) -> rusqlite::Result<i64> {
    connection.execute(
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, item_id,
                                    loan_id, branch_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            about.patron,
            kind.code(),
            -amount.0,
            cancelled - amount.0,
            about.item,
            about.loan,
            about.branch.map(|branch| branch.0),
            at
        ],
    )?;
    let line = connection.last_insert_rowid();
    crate::receipt_numbers::give(connection, line)?;
    connection.execute(
        "INSERT INTO account_offsets (credit_id, kind, amount, created_at)
         VALUES (?1, 'CREATE', ?2, ?3)",
        params![line, -amount.0, at],
    )?;
    if cancelled > 0 {
        connection.execute(
            "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
             VALUES (?1, ?2, 'APPLY', ?3, ?4)",
            params![line, about.debit, -cancelled, at],
        )?;
    }
    connection.execute(
        "UPDATE account_lines SET outstanding = outstanding - ?2 WHERE id = ?1",
        params![about.debit, cancelled],
    )?;
    Ok(line)
}

/// Ties a credit to the debit it is about with a movement of zero, when it cancelled nothing
/// of it: whoever reads the debit then finds what came back of it.
pub(crate) fn tie(
    connection: &Connection,
    (credit, debit): (i64, i64),
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
         VALUES (?1, ?2, 'APPLY', 0, ?3)",
        params![credit, debit, at],
    )?;
    Ok(())
}

/// Forgives what is still owed of the loan's growing fine, before the loss stops it.
/// Returns how much, `None` when nothing was owed. The credit is of `desk`, the branch of
/// who says the Item is lost.
///
/// Koha: `C4::Circulation::_FixOverduesOnReturn` with `$exemptfine`, which `LostItem` gives
/// from `WhenLostForgiveFine`.
pub(crate) fn forgive_growing_fine(
    connection: &Connection,
    about: &OverdueLoan,
    desk: Option<BranchId>,
    at: &str,
) -> rusqlite::Result<Option<Money>> {
    let fine: Option<(i64, i64)> = connection
        .query_row(
            "SELECT id, outstanding FROM account_lines
             WHERE patron_id = ?1 AND item_id = ?2 AND debit_type = ?3 AND status = ?4
             ORDER BY id LIMIT 1",
            params![
                about.patron.0,
                about.item,
                DebitType::Overdue.code(),
                OverdueStatus::Unreturned.code()
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((debit, owed)) = fine.filter(|(_, owed)| *owed > 0) else {
        return Ok(None);
    };
    let line = CreditOn {
        debit,
        patron: about.patron.0,
        item: about.item,
        loan: Some(about.loan),
        branch: desk,
    };
    credit_debit(
        connection,
        &line,
        CreditType::Forgiven,
        (Money(owed), owed),
        at,
    )?;
    Ok(Some(Money(owed)))
}

/// Takes back the newest credit that forgave the fine `debit` of the Item, so the fine is
/// owed again. Does nothing when it was never forgiven.
///
/// Koha: `Koha::Item::_set_found_trigger` (`restore`), which voids the `FORGIVEN` credit.
pub(crate) fn take_back_forgiven(
    connection: &Connection,
    (debit, item): (i64, i64),
    desk: Option<BranchId>,
    at: &str,
) -> rusqlite::Result<()> {
    let credit: Option<(i64, i64, i64)> = connection
        .query_row(
            "SELECT c.id, c.patron_id, c.amount FROM account_offsets o
             JOIN account_lines c ON c.id = o.credit_id
             WHERE o.debit_id = ?1 AND c.credit_type = ?2 AND c.item_id = ?3
               AND (c.status IS NULL OR c.status <> 'VOID')
             ORDER BY c.created_at DESC, c.id DESC LIMIT 1",
            params![debit, CreditType::Forgiven.code(), item],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((credit, patron, amount)) = credit {
        void_credit(connection, (credit, patron, amount), (desk, None), at)?;
    }
    Ok(())
}
