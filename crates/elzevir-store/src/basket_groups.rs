// SPDX-License-Identifier: GPL-3.0-or-later
//! Basket groups on SQLite (docs/specs/acquisitions/orders.md, item 9).
//!
//! The rules of one group are checked by
//! [`elzevir_domain::acquisitions::basket_group`]; the vendor, the branches, the baskets
//! and the version read are checked here, in the command's transaction. Koha:
//! `NewBasketgroup`, `ModBasketgroup`, `CloseBasketgroup`, `ReOpenBasketgroup`,
//! `DelBasketgroup`.

use std::collections::BTreeSet;

use elzevir_app::basket_groups::{
    BasketGroups, BasketInGroup, GroupChangeRefusal, GroupCommand, GroupId, GroupOutput,
    GroupsError, MAX_GROUP_BASKETS, StoredGroup,
};
use elzevir_app::baskets::BasketId;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::basket_group::{BasketGroup, Delivery, GroupDraft};
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<GroupChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::BasketGroups(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a basket group command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &GroupCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let output = match command {
        GroupCommand::Add {
            vendor,
            group,
            baskets,
            closed,
        } => add(connection, *vendor, group, baskets, *closed)?,
        GroupCommand::Edit {
            id,
            row_version,
            group,
            baskets,
        } => {
            let vendor = current(connection, *id, *row_version, Some(false))?;
            let group = checked(connection, group)?;
            check_baskets(connection, vendor, baskets)?;
            write_fields(connection, *id, &group, 1)?;
            place_baskets(connection, *id, baskets)?;
            saved(connection, *id)?
        }
        GroupCommand::Close { id, row_version } => {
            current(connection, *id, *row_version, Some(false))?;
            set_closed(connection, *id, true)?
        }
        GroupCommand::Reopen { id, row_version } => {
            current(connection, *id, *row_version, Some(true))?;
            set_closed(connection, *id, false)?
        }
        GroupCommand::Delete { id, row_version } => {
            current(connection, *id, *row_version, None)?;
            connection
                .execute("DELETE FROM basket_groups WHERE id = ?1", [id.0])
                .map_err(storage)?;
            GroupOutput::Deleted(*id)
        }
    };
    Ok(WriteOutput::BasketGroups(output))
}

/// A new group of vendor `vendor`'s closed `baskets`.
fn add(
    connection: &Connection,
    vendor: VendorId,
    group: &GroupDraft,
    baskets: &[BasketId],
    closed: bool,
) -> Checked<GroupOutput> {
    let known: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM vendors WHERE id = ?1)",
            [vendor.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(GroupChangeRefusal::UnknownVendor(vendor)));
    }
    let group = checked(connection, group)?;
    check_baskets(connection, vendor, baskets)?;
    connection
        .execute(
            "INSERT INTO basket_groups (vendor_id, name, closed) VALUES (?1, ?2, ?3)",
            params![vendor.0, group.name, closed],
        )
        .map_err(storage)?;
    let id = GroupId(connection.last_insert_rowid());
    write_fields(connection, id, &group, 0)?;
    place_baskets(connection, id, baskets)?;
    Ok(GroupOutput::Saved { id, row_version: 1 })
}

/// The vendor of group `id`, refusing an unknown group, a stale version, and a group whose
/// closed state is not `closed` when one is asked.
fn current(
    connection: &Connection,
    id: GroupId,
    row_version: i64,
    closed: Option<bool>,
) -> Checked<VendorId> {
    let found = connection
        .query_row(
            "SELECT vendor_id, row_version, closed FROM basket_groups WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    VendorId(row.get(0)?),
                    row.get::<_, i64>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((vendor, stored_version, is_closed)) = found else {
        return Err(refused(GroupChangeRefusal::Unknown(id)));
    };
    if stored_version != row_version {
        return Err(refused(GroupChangeRefusal::Stale));
    }
    match closed {
        Some(false) if is_closed => Err(refused(GroupChangeRefusal::Closed)),
        Some(true) if !is_closed => Err(refused(GroupChangeRefusal::NotClosed)),
        _ => Ok(vendor),
    }
}

/// The group's fields checked, and its branches known.
fn checked(connection: &Connection, draft: &GroupDraft) -> Checked<BasketGroup> {
    let group = draft
        .clone()
        .checked()
        .map_err(|refusal| refused(GroupChangeRefusal::Invalid(refusal)))?;
    let delivery = match group.delivery {
        Delivery::Branch(branch) => Some(branch),
        Delivery::Unsaid | Delivery::Place(_) => None,
    };
    for branch in group.billing_branch.into_iter().chain(delivery) {
        let known: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM branches WHERE id = ?1)",
                [branch.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !known {
            return Err(refused(GroupChangeRefusal::UnknownBranch(branch)));
        }
    }
    Ok(group)
}

/// Refuses a list of baskets that are not all closed baskets of `vendor`.
fn check_baskets(connection: &Connection, vendor: VendorId, baskets: &[BasketId]) -> Checked<()> {
    if baskets.len() > MAX_GROUP_BASKETS {
        return Err(refused(GroupChangeRefusal::TooManyBaskets));
    }
    for &basket in baskets {
        let found = connection
            .query_row(
                "SELECT vendor_id, closed_on IS NOT NULL FROM baskets WHERE id = ?1",
                [basket.0],
                |row| Ok((VendorId(row.get(0)?), row.get::<_, bool>(1)?)),
            )
            .optional()
            .map_err(storage)?;
        match found {
            None => return Err(refused(GroupChangeRefusal::UnknownBasket(basket))),
            Some((owner, _)) if owner != vendor => {
                return Err(refused(GroupChangeRefusal::OtherVendor(basket)));
            }
            Some((_, false)) => return Err(refused(GroupChangeRefusal::BasketOpen(basket))),
            Some(_) => {}
        }
    }
    Ok(())
}

/// Writes the group's fields, raising its version by `bump` (0 for the group just
/// inserted, which starts at version 1).
fn write_fields(
    connection: &Connection,
    id: GroupId,
    group: &BasketGroup,
    bump: i64,
) -> Checked<()> {
    let (branch, place) = match &group.delivery {
        Delivery::Unsaid => (None, None),
        Delivery::Branch(branch) => (Some(branch.0), None),
        Delivery::Place(place) => (None, Some(place.as_str())),
    };
    connection
        .execute(
            "UPDATE basket_groups SET name = ?2, billing_branch_id = ?3,
                 delivery_branch_id = ?4, delivery_place = ?5, delivery_comment = ?6,
                 row_version = row_version + ?7
             WHERE id = ?1",
            params![
                id.0,
                group.name,
                group.billing_branch.map(|branch| branch.0),
                branch,
                place,
                group.delivery_comment,
                bump,
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Makes `baskets` the group's whole list; a basket in another group moves here. Koha:
/// `ModBasketgroup`, which clears the group's baskets and sets the list again.
fn place_baskets(connection: &Connection, id: GroupId, baskets: &[BasketId]) -> Checked<()> {
    connection
        .execute(
            "DELETE FROM basket_group_baskets WHERE group_id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    let unique: BTreeSet<BasketId> = baskets.iter().copied().collect();
    for basket in unique {
        connection
            .execute(
                "INSERT INTO basket_group_baskets (basket_id, group_id) VALUES (?1, ?2)
                 ON CONFLICT (basket_id) DO UPDATE SET group_id = excluded.group_id",
                params![basket.0, id.0],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// Closes or reopens group `id`.
fn set_closed(connection: &Connection, id: GroupId, closed: bool) -> Checked<GroupOutput> {
    connection
        .execute(
            "UPDATE basket_groups SET closed = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, closed],
        )
        .map_err(storage)?;
    saved(connection, id)
}

/// The output of a saved group, at its version now.
fn saved(connection: &Connection, id: GroupId) -> Checked<GroupOutput> {
    let row_version = connection
        .query_row(
            "SELECT row_version FROM basket_groups WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(GroupOutput::Saved { id, row_version })
}

/// Puts basket `id`, just closed, in a new closed group named as it is, billed to and
/// delivered at its branches (orders.md, item 9). Koha: `basket.pl`, `cud-close` with
/// `createbasketgroup`, which takes the staff member's branch for both.
pub(crate) fn group_closed_basket(connection: &Connection, id: BasketId) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO basket_groups (vendor_id, name, billing_branch_id, delivery_branch_id,
                 closed)
             SELECT vendor_id, name, billing_branch_id, delivery_branch_id, 1
             FROM baskets WHERE id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    let group = GroupId(connection.last_insert_rowid());
    place_baskets(connection, group, &[id])
}

/// The group basket `id` is in, or `None`.
pub(crate) fn group_of_basket(
    connection: &Connection,
    id: BasketId,
) -> rusqlite::Result<Option<BasketInGroup>> {
    connection
        .query_row(
            "SELECT g.id, g.name, g.closed FROM basket_group_baskets b
             JOIN basket_groups g ON g.id = b.group_id WHERE b.basket_id = ?1",
            [id.0],
            |row| {
                Ok(BasketInGroup {
                    id: GroupId(row.get(0)?),
                    name: row.get(1)?,
                    closed: row.get(2)?,
                })
            },
        )
        .optional()
}

const COLUMNS: &str = "SELECT id, row_version, vendor_id, name, billing_branch_id,
         delivery_branch_id, delivery_place, delivery_comment, closed FROM basket_groups";

/// A stored group from a row of [`COLUMNS`], its baskets still to read.
fn group_of(row: &Row<'_>) -> rusqlite::Result<StoredGroup> {
    let delivery = match (
        row.get::<_, Option<i64>>(5)?,
        row.get::<_, Option<String>>(6)?,
    ) {
        (Some(branch), _) => Delivery::Branch(BranchId(branch)),
        (None, Some(place)) => Delivery::Place(place),
        (None, None) => Delivery::Unsaid,
    };
    Ok(StoredGroup {
        id: GroupId(row.get(0)?),
        row_version: row.get(1)?,
        vendor: VendorId(row.get(2)?),
        group: BasketGroup {
            name: row.get(3)?,
            billing_branch: row.get::<_, Option<i64>>(4)?.map(BranchId),
            delivery,
            delivery_comment: row.get(7)?,
        },
        closed: row.get(8)?,
        baskets: Vec::new(),
    })
}

/// The baskets of group `id`, by number.
fn baskets_of(connection: &Connection, id: GroupId) -> rusqlite::Result<Vec<BasketId>> {
    let mut statement = connection.prepare_cached(
        "SELECT basket_id FROM basket_group_baskets WHERE group_id = ?1 ORDER BY basket_id",
    )?;
    statement
        .query_map([id.0], |row| Ok(BasketId(row.get(0)?)))?
        .collect()
}

fn with_baskets(connection: &Connection, mut group: StoredGroup) -> rusqlite::Result<StoredGroup> {
    group.baskets = baskets_of(connection, group.id)?;
    Ok(group)
}

/// The groups of vendor `vendor`, open ones first, then by name.
fn read_groups(connection: &Connection, vendor: VendorId) -> rusqlite::Result<Vec<StoredGroup>> {
    let mut statement = connection.prepare(&format!(
        "{COLUMNS} WHERE vendor_id = ?1 ORDER BY closed, name COLLATE NOCASE, id"
    ))?;
    let groups = statement
        .query_map([vendor.0], group_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    groups
        .into_iter()
        .map(|group| with_baskets(connection, group))
        .collect()
}

/// Group `id`, or `None`.
fn read_group(connection: &Connection, id: GroupId) -> rusqlite::Result<Option<StoredGroup>> {
    let group = connection
        .query_row(&format!("{COLUMNS} WHERE id = ?1"), [id.0], group_of)
        .optional()?;
    group
        .map(|group| with_baskets(connection, group))
        .transpose()
}

fn unavailable(error: &dyn std::fmt::Display) -> GroupsError {
    GroupsError::Unavailable(error.to_string())
}

impl BasketGroups for ElzevirStore {
    fn groups(&self, vendor: VendorId) -> Result<Vec<StoredGroup>, GroupsError> {
        self.readers()
            .read(|connection| read_groups(connection, vendor))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn group(&self, id: GroupId) -> Result<Option<StoredGroup>, GroupsError> {
        self.readers()
            .read(|connection| read_group(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_groups(
        &self,
        actor: StaffId,
        command: GroupCommand,
    ) -> Result<GroupOutput, GroupsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::BasketGroups(command))
            .map_err(|error| match error {
                SubmitError::Busy => GroupsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::BasketGroups(output)) => Ok(output),
            Ok(_) => Err(GroupsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::BasketGroups(refusal))) => {
                Err(GroupsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
