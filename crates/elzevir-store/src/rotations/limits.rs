// SPDX-License-Identifier: GPL-3.0-or-later
//! The limits of Items of a policy by branch, and the emptiest branch for a return
//! (docs/specs/circulation/rotation.md, items 19 to 24).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::rotations::{ItemLimitsChange, item_limits_mark};
use elzevir_app::transfers::TransferRefusal;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::rotation::{Share, emptiest};
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, StoreError};

/// The limits of a policy, by the name of the branch.
pub(crate) fn of_policy(
    connection: &Connection,
    policy: PolicyId,
) -> rusqlite::Result<Vec<(BranchId, u32)>> {
    connection
        .prepare_cached(
            "SELECT l.branch_id, l.most FROM item_limits l JOIN branches b ON b.id = l.branch_id
             WHERE l.policy_id = ?1 ORDER BY b.name COLLATE NAMES, b.id",
        )?
        .query_map([policy.0], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
        .collect()
}

/// Applies `circ.set_item_limits`: the limits of the policy become those given.
pub(crate) fn set(
    connection: &Connection,
    change: &ItemLimitsChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = || crate::transfers::refused(TransferRefusal::UnknownBranch);
    if !change.is_sound() {
        return Err(refused());
    }
    let store = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let known = connection
        .prepare_cached("SELECT 1 FROM circulation_policies WHERE id = ?1")
        .and_then(|mut query| query.exists([change.policy.0]))
        .map_err(store)?;
    if !known {
        return Err(refused());
    }
    crate::read_marks::unchanged(
        change.read.as_ref(),
        || of_policy(connection, change.policy).map(|stored| Some(item_limits_mark(&stored))),
        CirculationRefusal::Stale,
    )?;
    connection
        .execute_cached(
            "DELETE FROM item_limits WHERE policy_id = ?1",
            [change.policy.0],
        )
        .map_err(store)?;
    for (branch, most) in &change.limits {
        let written = connection
            .execute_cached(
                "INSERT INTO item_limits (policy_id, branch_id, most)
                 SELECT ?1, id, ?3 FROM branches WHERE id = ?2",
                params![change.policy.0, branch.0, most],
            )
            .map_err(store)?;
        if written == 0 {
            return Err(refused());
        }
    }
    Ok(WriteOutput::Circulation(CirculationOutput::ItemLimitsSet))
}

/// The branch an Item of `policy` returned at `desk` goes to, when it is not the desk's: the one
/// with the smallest share of its limit. `None` leaves it where it is.
///
/// Koha: `Koha::Library::FloatLimits::lowest_ratio_library`
pub(crate) fn elsewhere(
    connection: &Connection,
    (item, policy): (i64, PolicyId),
    desk: BranchId,
    may_go: impl Fn(BranchId) -> rusqlite::Result<bool>,
) -> rusqlite::Result<Option<BranchId>> {
    let limits = of_policy(connection, policy)?;
    if !limits.iter().any(|(branch, _)| *branch == desk) {
        return Ok(None);
    }
    let mut shares = Vec::with_capacity(limits.len());
    let mut barred = Vec::new();
    for (branch, limit) in limits {
        if branch != desk && !may_go(branch)? {
            barred.push(branch);
        }
        shares.push(Share {
            branch,
            items: standing(connection, (item, policy), branch)? + i64::from(branch == desk),
            limit,
        });
    }
    Ok(emptiest(desk, &shares, |to| !barred.contains(&to)).filter(|to| *to != desk))
}

/// The other Items of the policy that stand at the branch and are not on loan, with those on
/// their way to it and without those on their way from it (item 21).
fn standing(
    connection: &Connection,
    (item, policy): (i64, PolicyId),
    branch: BranchId,
) -> rusqlite::Result<i64> {
    connection
        .prepare_cached(
            "SELECT (SELECT count(*) FROM items i
                     WHERE i.holding_branch = ?1 AND i.policy_id = ?2 AND i.id <> ?3
                       AND NOT EXISTS (SELECT 1 FROM loans l WHERE l.item_id = i.id))
                  + (SELECT count(*) FROM transfers t JOIN items i ON i.id = t.item_id
                     WHERE t.to_branch = ?1 AND t.arrived_at IS NULL
                       AND i.policy_id = ?2 AND i.id <> ?3)
                  - (SELECT count(*) FROM transfers t JOIN items i ON i.id = t.item_id
                     WHERE t.from_branch = ?1 AND t.arrived_at IS NULL
                       AND i.policy_id = ?2 AND i.id <> ?3)",
        )?
        .query_row(params![branch.0, policy.0, item], |row| row.get(0))
}
