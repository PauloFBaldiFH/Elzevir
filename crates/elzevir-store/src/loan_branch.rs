// SPDX-License-Identifier: GPL-3.0-or-later
//! The branches of a loan as the store reads them, for the function that says which one
//! supplies the rule (docs/specs/circulation/branch-rules.md).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::rule_branch::{ItemPlaces, LoanPlaces};
use rusqlite::{Connection, Row};

/// The branches of a loan, from four columns of `row` in a row, starting at `first`: the
/// Item's `home_branch` and `holding_branch`, the patron's `branch_id` and the loan's.
pub(crate) fn places(row: &Row<'_>, first: usize) -> rusqlite::Result<LoanPlaces> {
    let branch = |column: usize| row.get(first + column).map(BranchId);
    Ok(LoanPlaces {
        item: ItemPlaces {
            home: branch(0)?,
            holding: branch(1)?,
        },
        patron: branch(2)?,
        lent_at: branch(3)?,
    })
}

/// The branch of the patron.
pub(crate) fn of_patron(connection: &Connection, patron: PatronId) -> rusqlite::Result<BranchId> {
    connection
        .prepare_cached("SELECT branch_id FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| row.get(0).map(BranchId))
}
