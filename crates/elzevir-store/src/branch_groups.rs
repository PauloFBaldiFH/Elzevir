// SPDX-License-Identifier: GPL-3.0-or-later
//! The groups of branches (docs/specs/operations/branch-groups.md).

use elzevir_app::branch_groups::{
    BranchGroupChange, BranchGroupId, BranchGroupRefusal, GroupContent, StoredGroup, checked,
};
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::branch_group::{BranchGroup, BranchNetwork};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::{HoldItem, TransferLimit};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{CommandFailed, StoreError};

/// The transfer limits of the policies of some Items and the groups of branches, as the
/// domain asks for them.
pub(crate) struct Joined {
    limits: Vec<TransferLimit>,
    groups: Vec<BranchGroup>,
}

impl Joined {
    /// Reads the limits of the policies of `items`, and every group.
    pub(crate) fn read<'a>(
        connection: &Connection,
        items: impl IntoIterator<Item = &'a HoldItem>,
    ) -> rusqlite::Result<Self> {
        Ok(Self {
            limits: crate::holds::limits_of(connection, items)?,
            groups: groups(connection)?,
        })
    }

    pub(crate) fn network(&self) -> BranchNetwork<'_> {
        BranchNetwork {
            limits: &self.limits,
            groups: &self.groups,
        }
    }
}

/// The groups as the rules of holds and returns read them.
pub(crate) fn groups(connection: &Connection) -> rusqlite::Result<Vec<BranchGroup>> {
    Ok(stored(connection)?
        .into_iter()
        .map(|group| BranchGroup {
            holds: group.content.holds,
            returns: group.content.returns,
            branches: group.content.branches,
        })
        .collect())
}

/// Every group, by name, with its branches.
pub(crate) fn stored(connection: &Connection) -> rusqlite::Result<Vec<StoredGroup>> {
    let mut groups: Vec<StoredGroup> = Vec::new();
    let mut statement = connection.prepare_cached(
        "SELECT g.id, g.name, g.shares_holds, g.shares_returns, g.public_search,
                g.staff_search, g.patrons_seen, g.items_changed, m.branch_id
         FROM branch_groups g LEFT JOIN branch_group_members m ON m.group_id = g.id
         ORDER BY g.name COLLATE NAMES, g.id, m.branch_id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let id = BranchGroupId(row.get(0)?);
        if groups.last().is_none_or(|last| last.id != id) {
            groups.push(StoredGroup {
                id,
                content: GroupContent {
                    name: row.get(1)?,
                    holds: row.get(2)?,
                    returns: row.get(3)?,
                    public_search: row.get(4)?,
                    staff_search: row.get(5)?,
                    patrons_seen: row.get(6)?,
                    items_changed: row.get(7)?,
                    branches: Vec::new(),
                },
            });
        }
        if let (Some(group), Some(branch)) = (groups.last_mut(), row.get::<_, Option<i64>>(8)?) {
            group.content.branches.push(BranchId(branch));
        }
    }
    Ok(groups)
}

/// The branches of each group whose patrons are seen from all of it.
pub(crate) fn seeing_patrons(connection: &Connection) -> rusqlite::Result<Vec<Vec<BranchId>>> {
    marked(connection, |content| content.patrons_seen)
}

/// The branches of each group whose Items are changed only from it.
pub(crate) fn changing_items(connection: &Connection) -> rusqlite::Result<Vec<Vec<BranchId>>> {
    marked(connection, |content| content.items_changed)
}

fn marked(
    connection: &Connection,
    mark: fn(&GroupContent) -> bool,
) -> rusqlite::Result<Vec<Vec<BranchId>>> {
    Ok(stored(connection)?
        .into_iter()
        .filter(|group| mark(&group.content))
        .map(|group| group.content.branches)
        .collect())
}

/// Checks the content against the other groups and the branches on record.
fn settle(
    connection: &Connection,
    content: &GroupContent,
    own: Option<BranchGroupId>,
) -> rusqlite::Result<Result<GroupContent, BranchGroupRefusal>> {
    let content = match checked(content) {
        Ok(content) => content,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let taken = crate::names::taken(
        connection,
        "SELECT id, name FROM branch_groups",
        [],
        &content.name,
        own.map(|own| own.0),
    )?;
    if taken {
        return Ok(Err(BranchGroupRefusal::NameTaken(content.name)));
    }
    let known = crate::holds::branches(connection)?;
    if content
        .branches
        .iter()
        .any(|branch| !known.contains(branch))
    {
        return Ok(Err(BranchGroupRefusal::UnknownBranch));
    }
    Ok(Ok(content))
}

fn write_members(
    connection: &Connection,
    group: BranchGroupId,
    branches: &[BranchId],
) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM branch_group_members WHERE group_id = ?1",
        [group.0],
    )?;
    let mut insert = connection
        .prepare_cached("INSERT INTO branch_group_members (group_id, branch_id) VALUES (?1, ?2)")?;
    for branch in branches {
        insert.execute([group.0, branch.0])?;
    }
    Ok(())
}

fn create(connection: &Connection, content: &GroupContent) -> rusqlite::Result<BranchGroupId> {
    connection.execute(
        "INSERT INTO branch_groups
             (name, shares_holds, shares_returns, public_search, staff_search, patrons_seen,
              items_changed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            content.name,
            content.holds,
            content.returns,
            content.public_search,
            content.staff_search,
            content.patrons_seen,
            content.items_changed,
        ],
    )?;
    let group = BranchGroupId(connection.last_insert_rowid());
    write_members(connection, group, &content.branches)?;
    Ok(group)
}

/// Makes a group that the switch brings; `false` when it cannot be, as with a name taken.
pub(crate) fn create_new(
    connection: &Connection,
    content: &GroupContent,
) -> rusqlite::Result<bool> {
    match settle(connection, content, None)? {
        Ok(content) => create(connection, &content).map(|_| true),
        Err(_) => Ok(false),
    }
}

fn change(
    connection: &Connection,
    asked: &BranchGroupChange,
) -> rusqlite::Result<Result<BranchGroupId, BranchGroupRefusal>> {
    match asked {
        BranchGroupChange::Create(content) => match settle(connection, content, None)? {
            Ok(content) => create(connection, &content).map(Ok),
            Err(refusal) => Ok(Err(refusal)),
        },
        BranchGroupChange::Update { group, content } => {
            let there = connection
                .query_row(
                    "SELECT 1 FROM branch_groups WHERE id = ?1",
                    [group.0],
                    |_| Ok(()),
                )
                .optional()?;
            if there.is_none() {
                return Ok(Err(BranchGroupRefusal::UnknownGroup));
            }
            let content = match settle(connection, content, Some(*group))? {
                Ok(content) => content,
                Err(refusal) => return Ok(Err(refusal)),
            };
            connection.execute(
                "UPDATE branch_groups SET name = ?2, shares_holds = ?3, shares_returns = ?4,
                        public_search = ?5, staff_search = ?6, patrons_seen = ?7,
                        items_changed = ?8
                 WHERE id = ?1",
                params![
                    group.0,
                    content.name,
                    content.holds,
                    content.returns,
                    content.public_search,
                    content.staff_search,
                    content.patrons_seen,
                    content.items_changed,
                ],
            )?;
            write_members(connection, *group, &content.branches)?;
            Ok(Ok(*group))
        }
        BranchGroupChange::Delete(group) => {
            let gone = connection.execute("DELETE FROM branch_groups WHERE id = ?1", [group.0])?;
            Ok(if gone == 0 {
                Err(BranchGroupRefusal::UnknownGroup)
            } else {
                Ok(*group)
            })
        }
    }
}

/// Applies `circ.change_branch_group`.
pub(crate) fn apply(
    connection: &Connection,
    asked: &BranchGroupChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match change(connection, asked).map_err(StoreError::from)? {
        Ok(group) => Ok(WriteOutput::Circulation(
            CirculationOutput::BranchGroupChanged(group),
        )),
        Err(refusal) => Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::BranchGroup(refusal),
        ))),
    }
}
