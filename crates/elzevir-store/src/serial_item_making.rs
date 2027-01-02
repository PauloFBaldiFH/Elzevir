// SPDX-License-Identifier: GPL-3.0-or-later
//! Items of arrived issues on SQLite (docs/specs/serials/receiving.md, items 22 and 23):
//! checking a change's Item blocks, making their copies and making the previous issue's
//! Item loanable.

use elzevir_app::catalog::{ItemData, ItemNotes, ItemStatus};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_copies::CopiesFormat;
use elzevir_app::item_origin::ItemOrigin;
use elzevir_app::serial_issues::{IssueAction, IssueChange, IssueId, IssueRefusal};
use elzevir_app::serial_items::{
    IssueItems, ItemsFor, ItemsProblem, ItemsReasons, MadeItems, ReceivedItems, TakenBarcode,
    copy_barcodes,
};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_domain::catalog::{InstanceId, ItemId, PolicyId};
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use rusqlite::{Connection, OptionalExtension, params};

use crate::automatic_barcodes::AutomaticRun;
use crate::catalog::{Places, insert_item};
use crate::items::check_places;
use crate::registries::{barcode_prefix, with_first_place};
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
    items: &'b ReceivedItems,
    changes: &[IssueChange],
    added: Option<&IssueEdit>,
) -> Result<Vec<&'b IssueItems>, Failed> {
    let blocks = &items.blocks;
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
                problems.extend(block.problems(&copies_rule(
                    connection,
                    block,
                    items.auto_barcode,
                )?));
                check_places(connection, &block.fields, |column, problem| {
                    problems.push(ItemsProblem::Place { column, problem });
                })
                .map_err(storage)?;
                problems.extend(number_problem(connection, block, blocks)?);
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

/// Why `block`'s copies cannot get the inventory number typed (quality-rules.md, item 35):
/// another Item has it, or several copies of the change would. An issue that has its Items
/// gets no other, so its block asks for nothing.
fn number_problem(
    connection: &Connection,
    block: &IssueItems,
    blocks: &[IssueItems],
) -> Result<Option<ItemsProblem>, Failed> {
    let number = block.fields.inventory_number.as_deref();
    let mut copies = 0;
    for other in blocks {
        if other.fields.inventory_number.as_deref() != number {
            continue;
        }
        let made = match other.issue {
            ItemsFor::Listed(issue) => has_items(connection, issue)?,
            ItemsFor::Added => false,
        };
        if !made {
            copies += usize::from(other.copies);
        } else if other.issue == block.issue {
            return Ok(None);
        }
    }
    let refused =
        crate::cataloging_rules::new_copies_number(connection, number, copies).map_err(storage)?;
    Ok(refused.map(|(column, problem)| ItemsProblem::Place { column, problem }))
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
    let Some(today) = blocks.first().map(|block| block.acquired_on) else {
        return Ok(made);
    };
    // A typed barcode is saved as a scan of the label is read (docs/specs/circulation/
    // checkout.md, item 12a; Koha: `Koha::Item::store`).
    let mut read = Vec::with_capacity(blocks.len());
    for block in blocks {
        let mut block = (*block).clone();
        if let Some(typed) = block.barcode() {
            let barcode = crate::policy::scanned_barcode(connection, typed).map_err(storage)?;
            let barcode = barcode.into_owned();
            block.fields.barcode = Some(barcode);
        }
        read.push(block);
    }
    let blocks = &read;
    // Every block is dated today (item 22.4): one run numbers all of them in order.
    let mut run = AutomaticRun::new(auto_barcode, today);
    for block in blocks.iter().filter_map(|block| block.barcode()) {
        run.reserve(block);
    }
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
        let barcodes = match block.barcode() {
            Some(first) => {
                let rule = copies_rule(connection, block, auto_barcode)?;
                copy_barcodes(Some(first.to_owned()), block.copies, |barcode| {
                    rule.next(barcode)
                })
            }
            None => automatic_copies(connection, block, &mut run)?,
        };
        for barcode in barcodes {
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

/// How `block`'s copies count on from a typed barcode: the library's format on the day
/// they arrive, with the block's home branch prefix (automatic-barcodes.md, item 12).
fn copies_rule(
    connection: &Connection,
    block: &IssueItems,
    format: AutoBarcode,
) -> Result<CopiesFormat, Failed> {
    Ok(CopiesFormat {
        format,
        today: block.acquired_on,
        prefix: barcode_prefix(connection, block.fields.home_branch).map_err(storage)?,
    })
}

/// The automatic barcodes of `block`'s copies, typed none (automatic-barcodes.md,
/// item 10): each copy gets the next one of the format, so they count on from the first
/// and pass over taken ones; none with [`AutoBarcode::Off`]. Koha's `serials-edit.pl`
/// numbers only `incremental`; every format numbers here (deviation).
fn automatic_copies(
    connection: &Connection,
    block: &IssueItems,
    run: &mut AutomaticRun,
) -> Result<Vec<Option<String>>, Failed> {
    let prefix = barcode_prefix(connection, block.fields.home_branch).map_err(storage)?;
    let mut barcodes = Vec::with_capacity(usize::from(block.copies));
    for _ in 0..block.copies {
        let problem = match run.next(connection, prefix.as_ref()).map_err(storage)? {
            Ok(barcode) => {
                barcodes.push(barcode);
                continue;
            }
            Err(AutomaticRefusal::NoPrefix) => ItemsProblem::NoBarcodePrefix,
            Err(AutomaticRefusal::Exhausted | AutomaticRefusal::AllTaken) => {
                ItemsProblem::NoAutomaticBarcode
            }
        };
        return Err(CommandFailed::Rejected(WriteRefusal::Issues(
            IssueRefusal::Items(vec![ItemsReasons {
                issue: block.issue,
                problems: vec![problem],
            }]),
        )));
    }
    Ok(barcodes)
}

/// One copy of `block` with `barcode`.
fn make_copy(
    connection: &Connection,
    instance: InstanceId,
    block: &IssueItems,
    barcode: Option<String>,
) -> Result<ItemId, Failed> {
    let fields = &block.fields;
    let places = with_first_place(
        connection,
        Places {
            home: fields.home_branch.0,
            holding: fields.holding_branch.0,
            policy: fields.policy.0,
            location: fields.location.map(|id| id.0),
            collection: fields.collection.map(|id| id.0),
        },
    )
    .map_err(storage)?;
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
        origin: ItemOrigin::default(),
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
