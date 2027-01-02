// SPDX-License-Identifier: GPL-3.0-or-later
//! What the receipt of a credit prints (docs/specs/circulation/receipts.md).

use elzevir_app::accounts::{AccountLineId, CreditReceipt, LineKind, PaidDebit};
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension};

/// The receipt of the patron's credit `line`, or `None` when it is not one (items 1 to 4).
///
/// Koha: `members/printfeercpt.pl`, letter `ACCOUNT_CREDIT`
pub(crate) fn receipt(
    connection: &Connection,
    patron: PatronId,
    line: AccountLineId,
) -> rusqlite::Result<Option<CreditReceipt>> {
    let Some(credit) = crate::accounts::lines(connection, patron)?
        .into_iter()
        .find(|found| found.id == line && matches!(found.kind, LineKind::Credit(_)))
    else {
        return Ok(None);
    };
    let branch: Option<String> = connection
        .query_row(
            "SELECT b.name FROM account_lines a JOIN branches b ON b.id = a.branch_id
             WHERE a.id = ?1",
            [line.0],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Some(CreditReceipt {
        credit,
        branch,
        paid: paid(connection, line)?,
        owed: crate::accounts::owed(connection, patron)?,
    }))
}

/// The debits the credit paid: each `APPLY` movement, oldest first (item 3).
fn paid(connection: &Connection, line: AccountLineId) -> rusqlite::Result<Vec<PaidDebit>> {
    let mut statement = connection.prepare(
        "SELECT d.debit_type, coalesce(n.title, gone.title), -o.amount
         FROM account_offsets o
         JOIN account_lines d ON d.id = o.debit_id
         LEFT JOIN items i ON i.id = d.item_id
         LEFT JOIN instances n ON n.id = i.instance_id
         LEFT JOIN deleted_items gone ON gone.id = d.item_id
         WHERE o.credit_id = ?1 AND o.kind = 'APPLY' AND o.amount <> 0
         ORDER BY o.id",
    )?;
    let rows = statement.query_map([line.0], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut debits = Vec::new();
    for row in rows {
        let (code, title, amount) = row?;
        // A debit of a type this version does not know is left out, as on the record.
        let Some(kind) = code.as_deref().and_then(DebitType::from_code) else {
            continue;
        };
        debits.push(PaidDebit {
            kind: LineKind::Debit(kind),
            title,
            amount: Money(amount),
        });
    }
    Ok(debits)
}
