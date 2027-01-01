// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of an order line shared out among branches, on SQLite
//! (docs/specs/acquisitions/orders.md, item 18a). The rules are
//! [`elzevir_domain::acquisitions::distribution::Distribution`]'s.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_line_items::ItemsRefusal;
use elzevir_app::order_lines::{LineChangeRefusal, LineId};
use elzevir_domain::acquisitions::distribution::{BranchCopies, Distribution, DistributionRefusal};
use elzevir_domain::catalog::{BranchId, ItemId};
use rusqlite::{Connection, params};

use crate::CommandFailed;

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    crate::StoreError::from(error).into()
}

/// The refusal of a distribution, as the line's.
pub(crate) fn refused(refusal: DistributionRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(LineChangeRefusal::Items(
        ItemsRefusal::Shares(refusal),
    )))
}

/// The branches `line`'s copies go to, by the branches' names.
pub(crate) fn read(connection: &Connection, line: LineId) -> rusqlite::Result<Vec<BranchCopies>> {
    connection
        .prepare_cached(
            "SELECT d.branch_id, d.copies FROM order_line_branches d
             JOIN branches b ON b.id = d.branch_id
             WHERE d.line_id = ?1 ORDER BY b.name COLLATE NAMES, b.id",
        )?
        .query_map([line.0], |row| {
            Ok(BranchCopies {
                branch: BranchId(row.get(0)?),
                copies: row.get(1)?,
            })
        })?
        .collect()
}

/// As [`read`], as the plan the rules read.
pub(crate) fn plan(connection: &Connection, line: LineId) -> Checked<Distribution> {
    let shares = read(connection, line).map_err(storage)?;
    // What is stored was checked when it was written, and a branch has one row.
    Distribution::new(&shares, u16::MAX).map_err(refused)
}

/// Keeps what the form says of `line`, of `copies` copies; saying nothing keeps what the
/// line has, which must still fit.
pub(crate) fn save(
    connection: &Connection,
    line: LineId,
    said: Option<&[BranchCopies]>,
    copies: u16,
) -> Checked<()> {
    if let Some(shares) = said {
        let shares = Distribution::new(shares, copies).map_err(refused)?;
        return write(connection, line, &shares);
    }
    let kept = read(connection, line).map_err(storage)?;
    Distribution::new(&kept, copies)
        .map(|_| ())
        .map_err(refused)
}

/// Makes `shares` the branches of `line`.
pub(crate) fn write(connection: &Connection, line: LineId, shares: &Distribution) -> Checked<()> {
    connection
        .execute(
            "DELETE FROM order_line_branches WHERE line_id = ?1",
            [line.0],
        )
        .map_err(storage)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO order_line_branches (line_id, branch_id, copies) VALUES (?1, ?2, ?3)",
        )
        .map_err(storage)?;
    for share in shares.shares() {
        // A branch deleted since the form was read comes only from a stale form.
        let known: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM branches WHERE id = ?1)",
                [share.branch.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !known {
            return Err(CommandFailed::Rejected(WriteRefusal::OrderLines(
                LineChangeRefusal::Items(ItemsRefusal::UnknownCode(
                    elzevir_app::codes::CodeTable::Branch,
                )),
            )));
        }
        insert
            .execute(params![line.0, share.branch.0, share.copies])
            .map_err(storage)?;
    }
    Ok(())
}

/// Gives the copy `to` of line `from` its branches (items 20 and 21).
pub(crate) fn copy(connection: &Connection, from: LineId, to: LineId) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_branches (line_id, branch_id, copies)
             SELECT ?2, branch_id, copies FROM order_line_branches WHERE line_id = ?1",
            params![from.0, to.0],
        )
        .map_err(storage)?;
    Ok(())
}

/// Gives the branches of `from`, whose receipt is undone, back to `to` (receiving.md,
/// item 20).
pub(crate) fn give_back(connection: &Connection, from: LineId, to: LineId) -> Checked<()> {
    let both = plan(connection, to)?.with(&plan(connection, from)?);
    write(connection, to, &both)
}

/// The home branches of `line`'s Items, those of `only` when given.
pub(crate) fn of_items(
    connection: &Connection,
    line: LineId,
    only: Option<&std::collections::BTreeSet<ItemId>>,
) -> Checked<Distribution> {
    let homes = connection
        .prepare_cached(
            "SELECT i.id, i.home_branch FROM order_line_items o JOIN items i ON i.id = o.item_id
             WHERE o.line_id = ?1 ORDER BY i.id",
        )
        .and_then(|mut statement| {
            statement
                .query_map([line.0], |row| {
                    Ok((ItemId(row.get(0)?), BranchId(row.get(1)?)))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(storage)?;
    let mut all = Distribution::default();
    for (item, branch) in homes {
        if only.is_none_or(|only| only.contains(&item)) {
            let one = Distribution::new(&[BranchCopies { branch, copies: 1 }], 1);
            all = all.with(&one.map_err(refused)?);
        }
    }
    Ok(all)
}
