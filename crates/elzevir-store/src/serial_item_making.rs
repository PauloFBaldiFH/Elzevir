// SPDX-License-Identifier: GPL-3.0-or-later
//! Items of arrived issues on SQLite (docs/specs/serials/receiving.md, items 22 and 23):
//! checking a change's Item blocks, making their copies and making the previous issue's
//! Item loanable.

use elzevir_app::catalog::{ItemData, ItemNotes, ItemStatus};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::serial_issues::{IssueAction, IssueChange, IssueId, IssueRefusal};
use elzevir_app::serial_items::{
    IssueItems, ItemsFor, ItemsProblem, ItemsReasons, MadeItems, TakenBarcode, copy_barcodes,
};
use elzevir_domain::barcode::{AutoBarcode, next_automatic};
use elzevir_domain::catalog::{InstanceId, ItemId, PolicyId};
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{Places, insert_item};
use crate::items::check_places;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: impl Into<StoreError>) -> Failed {
    error.into().into()
}

/// What the change does to a block's issue.
enum After {
    /// The change does not have the issue.
    Unlisted,
    /// The change deletes it.
    Deleted,
    /// The issue's state after the change.
    State(IssueState),
}

/// What the change does to `block`'s issue.
fn after(block: &IssueItems, changes: &[IssueChange], added: Option<&IssueEdit>) -> After {
    let found = match block.issue {
        ItemsFor::Listed(issue) => {
            changes
                .iter()
                .find(|change| change.issue == issue)
                .map(|change| match &change.action {
                    IssueAction::Edit(edit) => After::State(edit.state),
                    IssueAction::Delete { .. } => After::Deleted,
                })
        }
        ItemsFor::Added => added.map(|edit| After::State(edit.state)),
    };
    found.unwrap_or(After::Unlisted)
}

/// The blocks that make Items: those of issues arrived after the change (item 22; Koha
/// makes Items only for an issue whose new state is arrived). Every reason of every
/// block refuses the change (item 22.3).
pub(crate) fn arriving<'b>(
    connection: &Connection,
    blocks: &'b [IssueItems],
    changes: &[IssueChange],
    added: Option<&IssueEdit>,
) -> Result<Vec<&'b IssueItems>, Failed> {
    let mut arriving = Vec::new();
    let mut refused = Vec::new();
    for (position, block) in blocks.iter().enumerate() {
        let mut problems = Vec::new();
        let twice = blocks
            .iter()
            .take(position)
            .any(|other| other.issue == block.issue);
        match after(block, changes, added) {
            After::Unlisted => problems.push(ItemsProblem::NotListed),
            After::State(IssueState::Arrived) => {
                problems.extend(block.problems());
                check_places(connection, &block.fields, |column, problem| {
                    problems.push(ItemsProblem::Place { column, problem });
                })
                .map_err(storage)?;
                arriving.push(block);
            }
            // The form shows a block only while its issue is arrived.
            After::State(_) | After::Deleted => {}
        }
        if twice {
            problems.push(ItemsProblem::Twice);
        }
        if !problems.is_empty() {
            refused.push(ItemsReasons {
                issue: block.issue,
                problems,
            });
        }
    }
    if refused.is_empty() {
        Ok(arriving)
    } else {
        Err(CommandFailed::Rejected(WriteRefusal::Issues(
            IssueRefusal::Items(refused),
        )))
    }
}

/// Makes the copies of each block whose issue has no Item yet (items 22.4 to 22.6), as
/// Items of `instance` linked to their issue; `added` is the issue the change added.
pub(crate) fn make(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    blocks: &[&IssueItems],
    added: Option<IssueId>,
    auto_barcode: AutoBarcode,
) -> Result<MadeItems, Failed> {
    let connection = tx.connection();
    let mut made = MadeItems::default();
    for block in blocks {
        let issue = match block.issue {
            ItemsFor::Listed(issue) => issue,
            ItemsFor::Added => match added {
                Some(issue) => issue,
                None => continue,
            },
        };
        if has_items(connection, issue)? {
            continue;
        }
        let first = match (block.barcode(), auto_barcode) {
            (Some(barcode), _) => Some(barcode.to_owned()),
            (None, AutoBarcode::Incremental) => {
                Some(next_automatic(highest_barcode(connection)?.as_deref()))
            }
            // Koha's `serials-edit.pl` numbers an empty barcode only for `incremental`;
            // the other formats reach serial issues with automatic-barcodes.md, part d4.
            (
                None,
                AutoBarcode::Off
                | AutoBarcode::Annual
                | AutoBarcode::BranchYearMonth
                | AutoBarcode::Ean13,
            ) => None,
        };
        for barcode in copy_barcodes(first, block.copies) {
            if let Some(code) = barcode.as_deref()
                && barcode_taken(connection, code).map_err(storage)?
            {
                made.taken.push(TakenBarcode {
                    issue,
                    barcode: code.to_owned(),
                });
                continue;
            }
            let item = make_copy(connection, instance, block, barcode)?;
            connection
                .execute(
                    "INSERT INTO serial_items (item_id, issue_id) VALUES (?1, ?2)",
                    params![item.0, issue.0],
                )
                .map_err(storage)?;
            made.items.push(item);
        }
    }
    if !made.items.is_empty() {
        crate::catalog::record_changed(tx, instance).map_err(storage)?;
    }
    Ok(made)
}

/// One copy of `block` with `barcode`.
fn make_copy(
    connection: &Connection,
    instance: InstanceId,
    block: &IssueItems,
    barcode: Option<String>,
) -> Result<ItemId, Failed> {
    let fields = &block.fields;
    let places = Places {
        home: fields.home_branch.0,
        holding: fields.holding_branch.0,
        policy: fields.policy.0,
        location: fields.location.map(|id| id.0),
        collection: fields.collection.map(|id| id.0),
    };
    let item = ItemData {
        // Koha's `enumchron`, which `952$h` carries, is the statement of the Item's
        // enumeration and chronology (receiving.md, items 22.2 and 25).
        issue_statement: block.enumeration.clone(),
        enumeration: None,
        chronology: None,
        barcode,
        inventory_number: fields.inventory_number.clone(),
        // The places above stand for the codes, which only an import reads.
        home_branch: String::new(),
        holding_branch: String::new(),
        item_type: String::new(),
        call_number: fields.call_number.clone(),
        location: None,
        collection: None,
        price: fields.price,
        replacement_price: None,
        copy_number: fields.copy_number.clone(),
        status: ItemStatus::default(),
        // Koha's `AddItem` dates the Item's accession today.
        acquired_on: Some(block.acquired_on.to_string()),
        notes: ItemNotes::default(),
    };
    insert_item(connection, instance, &item, &places)
}

fn has_items(connection: &Connection, issue: IssueId) -> Result<bool, Failed> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM serial_items WHERE issue_id = ?1",
            params![issue.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?
        .is_some())
}

fn barcode_taken(connection: &Connection, barcode: &str) -> Result<bool, rusqlite::Error> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM items WHERE barcode = ?1",
            params![barcode],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The catalog's highest all-digit barcode by its number (item 22.5), leading zeros
/// left out of the comparison.
fn highest_barcode(connection: &Connection) -> Result<Option<String>, Failed> {
    connection
        .query_row(
            "SELECT barcode FROM items
             WHERE barcode <> '' AND barcode NOT GLOB '*[^0-9]*'
             ORDER BY length(ltrim(barcode, '0')) DESC, ltrim(barcode, '0') DESC
             LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// Makes the first Item of the subscription's second latest arrived issue loanable,
/// under `policy` when given (item 23); returns its Instance, whose version must move.
///
/// Koha: `serials-edit.pl` with `makePreviousSerialAvailable`, `C4::Serials::GetPreviousSerialid`
pub(crate) fn make_previous_loanable(
    connection: &Connection,
    subscription: i64,
    policy: Option<PolicyId>,
) -> Result<Option<InstanceId>, Failed> {
    let found: Option<(i64, i64)> = connection
        .query_row(
            "SELECT items.id, items.instance_id FROM serial_items
             JOIN items ON items.id = serial_items.item_id
             WHERE serial_items.issue_id = (
                 SELECT id FROM serial_issues WHERE subscription_id = ?1 AND status = ?2
                 ORDER BY id DESC LIMIT 1 OFFSET 1)
             ORDER BY items.id LIMIT 1",
            params![subscription, IssueState::Arrived.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((item, instance)) = found else {
        return Ok(None);
    };
    connection
        .execute(
            "UPDATE items SET not_for_loan = 0, policy_id = coalesce(?2, policy_id),
                 row_version = row_version + 1
             WHERE id = ?1",
            params![item, policy.map(|id| id.0)],
        )
        .map_err(storage)?;
    Ok(Some(InstanceId(instance)))
}
