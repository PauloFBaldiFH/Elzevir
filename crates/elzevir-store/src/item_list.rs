// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a list: read against the catalog for the report, and changed one by one
//! by `catalog.change_item_list`, every Item that passes written in one transaction
//! (docs/specs/catalog/item-batches.md, items 5 to 12).

use elzevir_domain::policy::CirculationPolicy;
use std::collections::HashMap;

use elzevir_app::catalog::ItemStatus;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_list::{
    FoundItem, ItemList, ItemListChange, ItemResult, ListColumn, ListKind, ListLine, ListLoans,
    ListRefusal, ListSet, ListedFields, ListedOutcome,
};
use elzevir_app::item_status::ItemStatusChanged;
use elzevir_app::items::{ItemColumn, ItemFields, RowProblem};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use elzevir_domain::item_note::ItemNotes;
use elzevir_domain::staff_policy::StaffPolicy;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{record_changed, refused, status_at};
use crate::item_status::kept_from_withdrawal;
use crate::items::check_places;
use crate::returns::{LoanEnd, close_loan};
use crate::staff_profiles::Standing;
use crate::statements::{read_statements, replace_property};
use crate::{CommandFailed, StoreError, WriteTx};

/// One Item of the list as the change reads it.
struct Listed {
    instance: InstanceId,
    label: String,
    fields: ListedFields,
}

/// `catalog.change_item_list`. Koha: `Koha::Items::batch_update`, which skips the Items
/// that fail and counts an Item modified only when a value differs.
pub(crate) fn change_item_list(
    tx: &WriteTx<'_>,
    change: &ItemListChange,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    // The command may come from anywhere that serializes one: its rules hold here too.
    let change = change
        .rechecked()
        .map_err(|refusal| refused(CatalogRefusal::ItemList(refusal)))?;
    let connection = tx.connection();
    if let Some(field) = beyond_the_account(connection, tx.actor(), &change)? {
        return Err(refused(CatalogRefusal::ItemList(
            ListRefusal::NotForAccount(field),
        )));
    }
    let reach = crate::items_apart::items_kept_to(tx)?;
    let mut outcomes = Vec::with_capacity(change.items.len());
    let mut changed_instances: Vec<InstanceId> = Vec::new();
    for &item in &change.items {
        let Some(mut listed) = listed(connection, item).map_err(StoreError::from)? else {
            outcomes.push(ListedOutcome {
                item,
                instance: None,
                label: item.0.to_string(),
                result: ItemResult::Gone,
            });
            continue;
        };
        listed.fields.notes = ItemNotes::of(&read_statements(connection, subject(item))?);
        let mut after = listed.fields.clone();
        for set in &change.set {
            set.apply(&mut after);
        }
        let mut problems = Vec::new();
        check_places(connection, &places_of(&after), |column, problem| {
            problems.push((column, problem));
        })?;
        if !reach.covers(listed.fields.home_branch) {
            problems.push((ItemColumn::Row, RowProblem::OtherBranch));
        } else if !reach.covers(after.home_branch) {
            problems.push((ItemColumn::HomeBranch, RowProblem::OtherBranch));
        }
        if let Some(kept) = crate::course_rules::keep_home(connection, item, after.home_branch)
            .map_err(StoreError::from)?
        {
            problems.push((ItemColumn::HomeBranch, kept.problem()));
        }
        problems.extend(
            crate::cataloging_rules::list_number(
                connection,
                item,
                listed.fields.inventory_number.as_deref(),
                after.inventory_number.as_deref(),
            )
            .map_err(StoreError::from)?,
        );
        let columns = listed.fields.changed(&after);
        let withdraws = after.status.withdrawn != 0 && columns.contains(&ListColumn::Withdrawn);
        let kept = if withdraws {
            kept_from_withdrawal(connection, item, &tx.circulation_policy()?)
                .map_err(StoreError::from)?
        } else {
            None
        };
        let result = if let Some(because) = kept {
            ItemResult::NotWithdrawn { because }
        } else if problems.is_empty() {
            if listed.fields.notes != after.notes {
                write_notes(connection, item, &after.notes)?;
            }
            let (columns, circulation, returned) = apply(
                connection,
                &change,
                item,
                &listed.fields,
                (&after, &tx.circulation_policy()?),
                columns,
            )
            .map_err(StoreError::from)?;
            if columns.is_empty() && !returned {
                ItemResult::Unchanged
            } else {
                if !changed_instances.contains(&listed.instance) {
                    changed_instances.push(listed.instance);
                }
                ItemResult::Changed {
                    columns,
                    circulation,
                    returned,
                }
            }
        } else {
            ItemResult::Refused { problems }
        };
        outcomes.push(ListedOutcome {
            item,
            instance: Some(listed.instance),
            label: listed.label,
            result,
        });
    }
    // Once per Instance, however many of its Items changed (item 11).
    for &instance in &changed_instances {
        record_changed(tx, instance)?;
        crate::availability::already_told(tx, instance)?;
    }
    Ok(CatalogOutput::ItemListChanged(outcomes))
}

/// The first field of the change that the account may not set: one that changes only some
/// fields of Items keeps to those the library chose (item-batches.md, item 42). No account
/// is the code itself (tests, the command line), as for every command.
///
/// Koha: `tools/batchMod.pl` and `cataloguing/additem.pl`, which draw no field for the
/// others.
fn beyond_the_account(
    connection: &Connection,
    actor: Option<i64>,
    change: &ItemListChange,
) -> Result<Option<ListColumn>, StoreError> {
    Ok(limits_of(connection, actor)?.and_then(|chosen| {
        (change.set.iter().map(ListSet::column)).find(|column| !chosen.allows(column.name()))
    }))
}

/// The fields the account is kept to; `None` for one that changes any.
pub(crate) fn limits_of(
    connection: &Connection,
    actor: Option<i64>,
) -> Result<Option<elzevir_domain::item_fields::ItemFields>, StoreError> {
    let Some(actor) = actor else {
        return Ok(None);
    };
    let limited = match crate::staff_profiles::standing(connection, actor)? {
        Standing::Active(granted) => !granted.contains(&Permission::Cataloguing),
        Standing::NoAccount | Standing::Disabled => false,
    };
    if !limited {
        return Ok(None);
    }
    let chosen = StaffPolicy::resolve(&crate::policy::staff_row(connection)?)
        .limited_item_fields()
        .value;
    Ok(Some(chosen))
}

/// The statements' subject that is `item`.
const fn subject(item: ItemId) -> EntityRef {
    EntityRef {
        entity: EntityKind::Item,
        id: item.0,
    }
}

/// Writes the notes of one Item (item 21): the first note of each kind takes the new
/// text, and a note that goes takes every note of its kind with it; notes of other types
/// stay.
fn write_notes(
    connection: &Connection,
    item: ItemId,
    notes: &ItemNotes,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let current = read_statements(connection, subject(item))?;
    let notes: Vec<Statement> = notes
        .replace_on(&current)
        .into_iter()
        .filter(|statement| statement.property == "note")
        .collect();
    replace_property(connection, subject(item), "note", &notes)
}

/// Writes one Item that passed its checks: the fields that differ, what a change of the
/// lost status does by the circulation rules (item 16), the hold of an Item that leaves
/// circulation put back in the queue (item 16b), then its loan marked returned
/// when the change says so (item 18), as Koha's `batch_update` does in that order.
fn apply(
    connection: &Connection,
    change: &ItemListChange,
    item: ItemId,
    before: &ListedFields,
    (after, policy): (&ListedFields, &CirculationPolicy),
    columns: Vec<ListColumn>,
) -> rusqlite::Result<(Vec<ListColumn>, ItemStatusChanged, bool)> {
    let at = change.at.as_ref().map(ToString::to_string);
    let mut circulation = ItemStatusChanged::default();
    if !columns.is_empty() {
        let lost_on = match &change.at {
            Some(moment) => crate::lost_found::lost_on(connection, item.0, moment)?,
            None => None,
        };
        write(connection, item, before, after, at.as_deref())?;
        if let Some(moment) = &change.at
            && before.status.lost != after.status.lost
        {
            circulation = crate::item_status::lost_in_batch(
                connection,
                item,
                (before.status.lost, after.status.lost),
                (change.desk, lost_on),
                (moment, policy),
            )?;
        }
        if columns.contains(&ListColumn::Withdrawn) || columns.contains(&ListColumn::NotForLoan) {
            circulation.hold_back |= crate::holds::put_back_out_of_use(connection, item, policy)?;
        }
    }
    let returned = match (change.loans, &change.at) {
        (ListLoans::MarkedReturned, Some(moment)) => {
            let end = LoanEnd {
                returned: moment,
                now: moment,
                branch: after.holding_branch,
                policy,
            };
            mark_returned(connection, item, &end)?
        }
        _ => false,
    };
    Ok((columns, circulation, returned))
}

/// Ends the loan of `item`, if it has one, returned at its branch with no check-in: no
/// fine is calculated or closed, no hold is filled and no notice is sent. A loss the same
/// change made has already ended it.
///
/// Koha: `C4::Circulation::MarkIssueReturned`, as `Koha::Items::batch_update` calls it
/// for `mark_items_returned`.
fn mark_returned(
    connection: &Connection,
    item: ItemId,
    end: &LoanEnd<'_>,
) -> rusqlite::Result<bool> {
    let loan: Option<i64> = connection
        .query_row("SELECT id FROM loans WHERE item_id = ?1", [item.0], |row| {
            row.get(0)
        })
        .optional()?;
    let Some(loan) = loan else {
        return Ok(false);
    };
    close_loan(connection, loan, end)?;
    Ok(true)
}

/// The places of `fields`, as the grid's rule checks them.
fn places_of(fields: &ListedFields) -> ItemFields {
    ItemFields {
        barcode: None,
        inventory_number: None,
        home_branch: fields.home_branch,
        holding_branch: fields.holding_branch,
        policy: fields.policy,
        call_number: None,
        location: fields.location,
        collection: fields.collection,
        copy_number: None,
        price: None,
    }
}

/// `item` with the fields a list change reads, or `None` when it is gone (item 10).
fn listed(connection: &Connection, item: ItemId) -> Result<Option<Listed>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT instance_id, barcode, inventory_number, home_branch, holding_branch,
                    policy_id, sublocation_id, collection_id, call_number, copy_number,
                    price_cents, replacement_price_cents, acquired_on,
                    not_for_loan, damaged, lost, withdrawn, restricted, came_from,
                    replacement_price_on
             FROM items WHERE id = ?1",
        )?
        .query_row(params![item.0], |row| {
            let barcode: Option<String> = row.get(1)?;
            let inventory_number: Option<String> = row.get(2)?;
            Ok(Listed {
                instance: InstanceId(row.get(0)?),
                label: barcode
                    .or_else(|| inventory_number.clone())
                    .unwrap_or_else(|| item.0.to_string()),
                fields: ListedFields {
                    home_branch: BranchId(row.get(3)?),
                    holding_branch: BranchId(row.get(4)?),
                    policy: PolicyId(row.get(5)?),
                    location: row.get::<_, Option<i64>>(6)?.map(SublocationId),
                    collection: row.get::<_, Option<i64>>(7)?.map(CollectionId),
                    call_number: row.get(8)?,
                    copy_number: row.get(9)?,
                    inventory_number,
                    price: row.get::<_, Option<i64>>(10)?.map(Money),
                    replacement_price: row.get::<_, Option<i64>>(11)?.map(Money),
                    acquired_on: row.get(12)?,
                    came_from: row.get(18)?,
                    replacement_price_on: row.get(19)?,
                    status: ItemStatus {
                        not_for_loan: row.get(13)?,
                        damaged: row.get(14)?,
                        lost: row.get(15)?,
                        withdrawn: row.get(16)?,
                        restricted: row.get(17)?,
                    },
                    // Read from the statements by the caller.
                    notes: ItemNotes::default(),
                },
            })
        })
        .optional()
}

/// Writes the fields of one Item, moving its version, and its statuses when they
/// changed: writing a status column marks the Instance's availability as changed even
/// with the same value.
fn write(
    connection: &Connection,
    item: ItemId,
    before: &ListedFields,
    fields: &ListedFields,
    at: Option<&str>,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE items SET home_branch = ?2, holding_branch = ?3, policy_id = ?4,
                              sublocation_id = ?5, collection_id = ?6, call_number = ?7,
                              copy_number = ?8, inventory_number = ?9, price_cents = ?10,
                              replacement_price_cents = ?11, acquired_on = ?12,
                              came_from = ?13, replacement_price_on = ?14,
                              row_version = row_version + 1
             WHERE id = ?1",
        )?
        .execute(params![
            item.0,
            fields.home_branch.0,
            fields.holding_branch.0,
            fields.policy.0,
            fields.location.map(|id| id.0),
            fields.collection.map(|id| id.0),
            fields.call_number,
            fields.copy_number,
            fields.inventory_number,
            fields.price.map(|money| money.0),
            fields.replacement_price.map(|money| money.0),
            fields.acquired_on,
            fields.came_from,
            fields.replacement_price_on,
        ])?;
    if before.status != fields.status {
        write_status(connection, item, fields.status, at)?;
    }
    Ok(())
}

/// Writes the statuses of one Item. A status keeps the moment it went from 0 to a
/// number, and loses it at 0 (Koha: the `*_on` columns of `Koha::Item::store`), as at
/// the desk; the expressions read the values before the update.
fn write_status(
    connection: &Connection,
    item: ItemId,
    status: ItemStatus,
    at: Option<&str>,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE items SET not_for_loan = ?2, damaged = ?3, lost = ?4, withdrawn = ?5,
                              restricted = ?6,
                              damaged_on = CASE WHEN ?3 = 0 THEN NULL
                                                WHEN damaged = 0 THEN ?7 ELSE damaged_on END,
                              lost_on = CASE WHEN ?4 = 0 THEN NULL
                                             WHEN lost = 0 THEN ?7 ELSE lost_on END,
                              withdrawn_on = CASE WHEN ?5 = 0 THEN NULL
                                                  WHEN withdrawn = 0 THEN ?7 ELSE withdrawn_on END
             WHERE id = ?1",
        )?
        .execute(params![
            item.0,
            status.not_for_loan,
            status.damaged,
            status.lost,
            status.withdrawn,
            status.restricted,
            at,
        ])?;
    Ok(())
}

/// Each line of `list` with the Item it names (items 5 and 6). Koha matches barcodes with
/// `lc` on both sides; here the exact barcode wins, and among barcodes that differ only in
/// case, the newest Item.
pub(crate) fn listed_items(
    connection: &Connection,
    list: &ItemList,
) -> Result<Vec<ListLine>, rusqlite::Error> {
    let mut ids: Vec<Option<ItemId>> = Vec::with_capacity(list.entries.len());
    for entry in &list.entries {
        let id = match list.kind {
            ListKind::Barcodes => connection
                .prepare_cached("SELECT id FROM items WHERE barcode = ?1")?
                .query_row(
                    [crate::policy::scanned_barcode(connection, entry)?],
                    |row| row.get(0),
                )
                .optional()?,
            ListKind::ItemNumbers => match entry.parse::<i64>() {
                Ok(id) => connection
                    .prepare_cached("SELECT id FROM items WHERE id = ?1")?
                    .query_row(params![id], |row| row.get(0))
                    .optional()?,
                Err(_) => None,
            },
        };
        ids.push(id.map(ItemId));
    }
    if list.kind == ListKind::Barcodes && ids.iter().any(Option::is_none) {
        let folded = folded_barcodes(connection)?;
        for (id, entry) in ids.iter_mut().zip(&list.entries) {
            if id.is_none() {
                let read = crate::policy::scanned_barcode(connection, entry)?;
                *id = folded.get(&read.to_lowercase()).copied();
            }
        }
    }
    let mut lines = Vec::with_capacity(ids.len());
    for (id, entry) in ids.into_iter().zip(&list.entries) {
        let found = match id {
            Some(id) => found_item(connection, id)?,
            None => None,
        };
        lines.push(match found {
            Some(item) => ListLine::Found {
                entry: entry.clone(),
                item,
            },
            None => ListLine::NotFound(entry.clone()),
        });
    }
    Ok(lines)
}

/// Every barcode in lower case, with the newest Item that has it.
fn folded_barcodes(connection: &Connection) -> Result<HashMap<String, ItemId>, rusqlite::Error> {
    let mut statement = connection
        .prepare_cached("SELECT id, barcode FROM items WHERE barcode IS NOT NULL ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok((ItemId(row.get(0)?), row.get::<_, String>(1)?))
    })?;
    let mut folded = HashMap::new();
    for row in rows {
        let (id, barcode) = row?;
        folded.insert(barcode.to_lowercase(), id);
    }
    Ok(folded)
}

/// The report's view of one Item.
fn found_item(connection: &Connection, item: ItemId) -> Result<Option<FoundItem>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT i.instance_id, i.barcode, n.title, i.call_number, i.home_branch,
                    i.not_for_loan, i.damaged, i.lost, i.withdrawn, i.restricted,
                    EXISTS (SELECT 1 FROM items_out WHERE item_id = i.id)
             FROM items i JOIN instances n ON n.id = i.instance_id
             WHERE i.id = ?1",
        )?
        .query_row(params![item.0], |row| {
            Ok(FoundItem {
                item,
                instance: InstanceId(row.get(0)?),
                barcode: row.get(1)?,
                title: row.get(2)?,
                call_number: row.get(3)?,
                home_branch: BranchId(row.get(4)?),
                status: status_at(row, 5)?,
                on_loan: row.get(10)?,
            })
        })
        .optional()
}

/// The stored barcodes that start with `head`, regardless of case (item 36). SQLite's
/// `LIKE` folds ASCII letters only, so a head with other letters reads every barcode and
/// leaves the folding to the caller.
pub(crate) fn barcodes_starting(
    connection: &Connection,
    head: &str,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut pattern = String::with_capacity(head.len() + 2);
    if head.is_ascii() {
        for c in head.chars() {
            if matches!(c, '%' | '_' | '\\') {
                pattern.push('\\');
            }
            pattern.push(c);
        }
    }
    pattern.push('%');
    let mut statement = connection.prepare_cached(
        "SELECT barcode FROM items WHERE barcode IS NOT NULL AND barcode LIKE ?1 ESCAPE '\\'",
    )?;
    let rows = statement.query_map(params![pattern], |row| row.get(0))?;
    rows.collect()
}
