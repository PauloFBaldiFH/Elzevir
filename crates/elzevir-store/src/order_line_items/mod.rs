// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of order lines on SQLite (docs/specs/acquisitions/orders.md, item 18):
//! made when a line of a basket that makes them on ordering is saved, linked to the line,
//! and deleted with it.

use elzevir_app::catalog::{ItemData, ItemNotes, ItemStatus};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_copies::CopiesFormat;
use elzevir_app::item_deletion::DeletedResult;
use elzevir_app::item_origin::ItemOrigin;
use elzevir_app::order_line_items::{
    ItemsRefusal, LineCopies, ON_ORDER, OrderItems, made_on_ordering,
};
use elzevir_app::order_lines::{LineChangeRefusal, LineId};
use elzevir_app::serial_items::{ItemsProblem, copy_barcodes};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::distribution::{BranchCopies, Distribution};
use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId, Money, SublocationId};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::automatic_barcodes::AutomaticRun;
use crate::catalog::{Places, insert_item, record_changed};
use crate::items::check_places;
use crate::registries::{barcode_prefix, with_first_place};
use crate::{CommandFailed, StoreError, WriteTx, order_line_branches};

mod file_copies;

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: ItemsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(LineChangeRefusal::Items(refusal)))
}

fn storage(error: impl Into<StoreError>) -> CommandFailed<WriteRefusal> {
    error.into().into()
}

/// When a basket makes its lines' Items.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    /// The basket's own moment, none for the library's.
    pub(crate) basket: Option<ItemsMade>,
    /// Whether the basket is standing, which makes none on ordering.
    pub(crate) standing: bool,
}

/// Makes the Items line `line` of `instance` lacks for `quantity` copies, when its
/// basket makes them on ordering (item 18): each new copy takes `items`' fields, the
/// status "on order" and today as its acquisition date. A line never orders fewer copies
/// than it has Items.
///
/// Koha: `acqui/addorder.pl` with `AcqCreateItem` set to `ordering`: `AddItemFromMarc`
/// for each Item block, then `Koha::Acquisition::Order::add_item`.
pub(crate) fn make(
    tx: &WriteTx<'_>,
    moment: Moment,
    line: LineId,
    instance: InstanceId,
    items: &OrderItems,
    quantity: u16,
) -> Checked<()> {
    let (library, brings) = match items {
        OrderItems::Unchecked => return Ok(()),
        OrderItems::Checked { library, copies } => (*library, copies.is_some()),
        OrderItems::File { library, copies } => (*library, !copies.copies.is_empty()),
        OrderItems::Each { library, copies } => (*library, !copies.is_empty()),
    };
    let connection = tx.connection();
    let existing = count(connection, line)?;
    if existing > quantity {
        return Err(refused(ItemsRefusal::BelowItems { items: existing }));
    }
    if !made_on_ordering(moment.basket, library, moment.standing) {
        return if brings {
            Err(refused(ItemsRefusal::NotNow))
        } else {
            Ok(())
        };
    }
    let plan = order_line_branches::plan(connection, line)?;
    let made = order_line_branches::of_items(connection, line, None)?;
    if !plan.is_empty() && !plan.holds(&made, quantity) {
        return Err(refused(ItemsRefusal::MadeElsewhere));
    }
    let needed = quantity - existing;
    if needed == 0 {
        return Ok(());
    }
    match items {
        OrderItems::Checked {
            copies: Some(copies),
            ..
        } => link_all(
            connection,
            &make_shared(
                connection,
                instance,
                copies,
                &plan.after(&made, needed),
                (needed, ON_ORDER),
            )?,
            line,
        )?,
        OrderItems::File { copies, .. } => {
            file_copies::make(connection, line, instance, copies, needed)?;
        }
        OrderItems::Each { copies, .. } => {
            let each = copies.get(..usize::from(needed));
            let each = each.ok_or_else(|| refused(ItemsRefusal::Missing))?;
            make_each(connection, line, instance, (each, ON_ORDER))?;
        }
        OrderItems::Unchecked | OrderItems::Checked { copies: None, .. } => {
            return Err(refused(ItemsRefusal::Missing));
        }
    }
    record_changed(tx, instance)?;
    Ok(())
}

/// Makes `needed` copies of line `line`, available, when it is received in a basket that
/// makes its Items on receiving (receiving.md, item 17), each with `copies`' fields; the
/// receipt then gives them their prices and days.
///
/// Koha: `finishreceive.pl` with `AcqCreateItem` set to `receiving`: `AddItemFromMarc`
/// for each Item block, then `Koha::Acquisition::Order::add_item`.
pub(crate) fn make_received(
    connection: &Connection,
    line: LineId,
    instance: InstanceId,
    copies: &LineCopies,
    (shares, needed): (&Distribution, u16),
) -> Checked<()> {
    let items = make_shared(connection, instance, copies, shares, (needed, 0))?;
    link_all(connection, &items, line)
}

/// Makes one Item of line `line` for each of `each`, with its own fields and the
/// not-for-loan number `status` (edifact.md, items 63 and 74).
///
/// Koha: `Koha::EDI::_create_item_from_quote`
pub(crate) fn make_each(
    connection: &Connection,
    line: LineId,
    instance: InstanceId,
    (each, status): (&[LineCopies], i64),
) -> Checked<()> {
    for copies in each {
        let item = make_copies(connection, instance, copies, (1, status))?;
        link_all(connection, &item, line)?;
    }
    Ok(())
}

/// Makes `needed` copies as [`make_copies`], each in the branch `shares` gives it and the
/// others in the branch typed (item 18a). In another branch than the typed one a copy
/// takes the shelving place and the collection of the same name there, or none.
fn make_shared(
    connection: &Connection,
    instance: InstanceId,
    copies: &LineCopies,
    shares: &Distribution,
    (needed, status): (u16, i64),
) -> Checked<Vec<ItemId>> {
    let mut runs: Vec<BranchCopies> = shares.shares().to_vec();
    let undecided = needed.saturating_sub(shares.shared());
    if undecided > 0 {
        let branch = copies.fields.home_branch;
        match runs.iter_mut().find(|run| run.branch == branch) {
            Some(run) => run.copies = run.copies.saturating_add(undecided),
            None => runs.push(BranchCopies {
                branch,
                copies: undecided,
            }),
        }
    }
    check_number(connection, copies, needed)?;
    let mut items = Vec::with_capacity(usize::from(needed));
    for run in runs {
        let mut there = in_branch(connection, copies, run.branch).map_err(storage)?;
        // The barcode typed is the first copy's; the others count on from it in every
        // branch.
        if let Some(last) = items.last()
            && copies.barcode().is_some()
        {
            there.fields.barcode = Some(next_barcode(connection, &there, *last)?);
        }
        items.extend(make_copies(
            connection,
            instance,
            &there,
            (run.copies, status),
        )?);
    }
    Ok(items)
}

/// The barcode after the one of Item `last`, by the format of `there`'s branch.
fn next_barcode(connection: &Connection, there: &LineCopies, last: ItemId) -> Checked<String> {
    let rule = CopiesFormat {
        format: there.auto_barcode,
        today: there.acquired_on,
        prefix: barcode_prefix(connection, there.fields.home_branch).map_err(storage)?,
    };
    let last: Option<String> = connection
        .query_row("SELECT barcode FROM items WHERE id = ?1", [last.0], |row| {
            row.get(0)
        })
        .map_err(storage)?;
    last.and_then(|barcode| rule.next(&barcode))
        .ok_or_else(|| refused(ItemsRefusal::Copies(ItemsProblem::CopiesNeedDigits)))
}

/// `copies` as they are in `branch`.
fn in_branch(
    connection: &Connection,
    copies: &LineCopies,
    branch: BranchId,
) -> rusqlite::Result<LineCopies> {
    let mut there = copies.clone();
    if branch == copies.fields.home_branch {
        return Ok(there);
    }
    let same_name = |sql: &str, id: i64| {
        connection
            .query_row(sql, params![id, branch.0], |row| row.get::<_, i64>(0))
            .optional()
    };
    let fields = &mut there.fields;
    fields.home_branch = branch;
    fields.holding_branch = branch;
    if let Some(location) = fields.location {
        fields.location = same_name(
            "SELECT there.id FROM sublocations here JOIN sublocations there
                 ON there.name = here.name AND there.branch_id = ?2 WHERE here.id = ?1",
            location.0,
        )?
        .map(SublocationId);
    }
    if let Some(collection) = fields.collection {
        fields.collection = same_name(
            "SELECT there.id FROM collections here JOIN collections there
                 ON there.name = here.name AND there.branch_id = ?2 WHERE here.id = ?1",
            collection.0,
        )?
        .map(CollectionId);
    }
    Ok(there)
}

/// Links each of `items` to line `line`.
fn link_all(connection: &Connection, items: &[ItemId], line: LineId) -> Checked<()> {
    items
        .iter()
        .try_for_each(|item| link(connection, *item, line))
}

/// `copies` with the typed barcode as a scan of the label is read
/// (docs/specs/circulation/checkout.md, item 12a; Koha: `Koha::Item::store`).
fn with_read_barcode(connection: &Connection, copies: &LineCopies) -> rusqlite::Result<LineCopies> {
    let mut read = copies.clone();
    if let Some(typed) = copies.barcode() {
        let barcode = crate::policy::scanned_barcode(connection, typed)?;
        read.fields.barcode = Some(barcode.into_owned());
    }
    Ok(read)
}

/// Makes `needed` copies that all take `copies`' fields and the not-for-loan number
/// `status`: those of a line, and those of a title accepted without a purchase
/// (gifts.md, item 22).
pub(crate) fn make_copies(
    connection: &Connection,
    instance: InstanceId,
    copies: &LineCopies,
    (needed, status): (u16, i64),
) -> Checked<Vec<ItemId>> {
    let copies = &with_read_barcode(connection, copies).map_err(storage)?;
    let rule = CopiesFormat {
        format: copies.auto_barcode,
        today: copies.acquired_on,
        prefix: barcode_prefix(connection, copies.fields.home_branch).map_err(storage)?,
    };
    let mut problems = copies.problems(needed, &rule);
    check_places(connection, &copies.fields, |column, problem| {
        problems.push(ItemsProblem::Place { column, problem });
    })?;
    if let Some(problem) = problems.first() {
        return Err(refused(ItemsRefusal::Copies(*problem)));
    }
    check_number(connection, copies, needed)?;
    let mut items = Vec::with_capacity(usize::from(needed));
    for barcode in barcodes(connection, copies, needed, &rule)? {
        if let Some(code) = barcode.as_deref()
            && taken(connection, code).map_err(storage)?
        {
            return Err(refused(ItemsRefusal::BarcodeTaken));
        }
        items.push(make_copy(connection, instance, copies, barcode, status)?);
    }
    Ok(items)
}

/// Refuses `needed` copies whose inventory number another Item has, or that would share it
/// (quality-rules.md, item 35).
fn check_number(connection: &Connection, copies: &LineCopies, needed: u16) -> Checked<()> {
    let number = copies.fields.inventory_number.as_deref();
    match crate::cataloging_rules::new_copies_number(connection, number, usize::from(needed))
        .map_err(storage)?
    {
        Some((column, problem)) => Err(refused(ItemsRefusal::Copies(ItemsProblem::Place {
            column,
            problem,
        }))),
        None => Ok(()),
    }
}

/// Links Item `item` to line `line`, and says that it was bought (gifts.md, item 24).
fn link(connection: &Connection, item: ItemId, line: LineId) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_items (item_id, line_id) VALUES (?1, ?2)",
            params![item.0, line.0],
        )
        .map_err(storage)?;
    crate::gifts::set_source(connection, item, ItemSource::Purchase, None).map_err(storage)?;
    Ok(())
}

/// The barcodes of `needed` copies: counted on from the one typed, or else each the
/// format's next (automatic-barcodes.md, items 10 and 12).
fn barcodes(
    connection: &Connection,
    copies: &LineCopies,
    needed: u16,
    rule: &CopiesFormat,
) -> Checked<Vec<Option<String>>> {
    if let Some(first) = copies.barcode() {
        return Ok(copy_barcodes(Some(first.to_owned()), needed, |barcode| {
            rule.next(barcode)
        }));
    }
    let mut run = AutomaticRun::new(copies.auto_barcode, copies.acquired_on);
    let mut barcodes = Vec::with_capacity(usize::from(needed));
    for _ in 0..needed {
        let problem = match run
            .next(connection, rule.prefix.as_ref())
            .map_err(storage)?
        {
            Ok(barcode) => {
                barcodes.push(barcode);
                continue;
            }
            Err(AutomaticRefusal::NoPrefix) => ItemsProblem::NoBarcodePrefix,
            Err(AutomaticRefusal::Exhausted | AutomaticRefusal::AllTaken) => {
                ItemsProblem::NoAutomaticBarcode
            }
        };
        return Err(refused(ItemsRefusal::Copies(problem)));
    }
    Ok(barcodes)
}

/// One copy, with the not-for-loan number `status`.
fn make_copy(
    connection: &Connection,
    instance: InstanceId,
    copies: &LineCopies,
    barcode: Option<String>,
    status: i64,
) -> Checked<ItemId> {
    let fields = &copies.fields;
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
    let item = item_data(OnOrder {
        barcode,
        inventory_number: fields.inventory_number.clone(),
        call_number: fields.call_number.clone(),
        copy_number: fields.copy_number.clone(),
        price: fields.price,
        acquired_on: copies.acquired_on,
        status,
    });
    insert_item(connection, instance, &item, &places)
}

/// What a copy made for a line takes besides its places.
struct OnOrder {
    barcode: Option<String>,
    inventory_number: Option<String>,
    call_number: Option<String>,
    copy_number: Option<String>,
    price: Option<Money>,
    acquired_on: Date,
    /// [`ON_ORDER`] on ordering, 0 on receiving.
    status: i64,
}

/// The Item of a copy made for a line.
fn item_data(copy: OnOrder) -> ItemData {
    ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: copy.barcode,
        inventory_number: copy.inventory_number,
        // The places, given apart, stand for the codes, which only an import reads.
        home_branch: String::new(),
        holding_branch: String::new(),
        item_type: String::new(),
        call_number: copy.call_number,
        location: None,
        collection: None,
        price: copy.price,
        replacement_price: None,
        copy_number: copy.copy_number,
        status: ItemStatus {
            not_for_loan: copy.status,
            ..ItemStatus::default()
        },
        // Koha's `AddItem` dates the Item's accession today.
        acquired_on: Some(copy.acquired_on.to_string()),
        notes: ItemNotes::default(),
        origin: ItemOrigin::default(),
    }
}

/// Deletes the Items of line `line` before it is removed, each as the catalog deletes
/// one; any Item the catalog keeps refuses the removal, which then leaves everything as
/// it was (deviation: Koha's `Koha::Acquisition::Order::cancel` keeps such an Item and
/// cancels the line all the same).
pub(crate) fn delete_with(tx: &WriteTx<'_>, line: LineId) -> Checked<()> {
    let items = of_line(tx.connection(), line)?;
    if items.is_empty() {
        return Ok(());
    }
    let outcomes = crate::item_deletion::delete_each(tx, &items)?;
    let kept = outcomes.iter().find_map(|outcome| match outcome.result {
        DeletedResult::Refused(reason) => Some(reason),
        DeletedResult::Deleted | DeletedResult::Gone => None,
    });
    match kept {
        Some(reason) => Err(refused(ItemsRefusal::Kept(reason))),
        None => Ok(()),
    }
}

/// The Items line `line` made, in the order they were made.
pub(crate) fn of_line(connection: &Connection, line: LineId) -> Checked<Vec<ItemId>> {
    let mut statement = connection
        .prepare_cached("SELECT item_id FROM order_line_items WHERE line_id = ?1 ORDER BY item_id")
        .map_err(storage)?;
    statement
        .query_map([line.0], |row| Ok(ItemId(row.get(0)?)))
        .and_then(Iterator::collect)
        .map_err(storage)
}

/// How many Items line `line` has.
fn count(connection: &Connection, line: LineId) -> Checked<u16> {
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM order_line_items WHERE line_id = ?1",
            [line.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    // A line has at most 1,000 copies, so its Items fit.
    Ok(u16::try_from(count).unwrap_or(u16::MAX))
}

/// Whether an Item has `barcode`, regardless of case, as Koha's database finds it.
pub(crate) fn taken(connection: &Connection, barcode: &str) -> rusqlite::Result<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM items WHERE barcode = ?1 COLLATE NOCASE LIMIT 1",
            params![barcode],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Copies the Items of line `from` to line `to`, of record `instance`, without their
/// barcodes, on order and dated `today` (item 21; Koha: `duplicate_to` copies each Item
/// but its number and barcode, its accession day too). Returns how many were copied.
pub(crate) fn copy_unnumbered(
    connection: &Connection,
    from: LineId,
    to: LineId,
    instance: InstanceId,
    today: Date,
) -> Checked<u16> {
    let mut statement = connection
        .prepare(
            "SELECT i.inventory_number, i.home_branch, i.holding_branch, i.policy_id,
                    i.call_number, i.sublocation_id, i.collection_id, i.price_cents,
                    i.copy_number
             FROM order_line_items o JOIN items i ON i.id = o.item_id
             WHERE o.line_id = ?1 ORDER BY i.id",
        )
        .map_err(storage)?;
    let sources = statement
        .query_map([from.0], |row| {
            Ok((
                Places {
                    home: row.get(1)?,
                    holding: row.get(2)?,
                    policy: row.get(3)?,
                    location: row.get(5)?,
                    collection: row.get(6)?,
                },
                OnOrder {
                    barcode: None,
                    inventory_number: row.get(0)?,
                    call_number: row.get(4)?,
                    copy_number: row.get(8)?,
                    price: row.get::<_, Option<i64>>(7)?.map(Money),
                    acquired_on: today,
                    status: ON_ORDER,
                },
            ))
        })
        .map_err(storage)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage)?;
    let mut copied: u16 = 0;
    for (places, mut copy) in sources {
        copy.inventory_number =
            crate::cataloging_rules::copied_number(connection, copy.inventory_number)
                .map_err(storage)?;
        let places = with_first_place(connection, places).map_err(storage)?;
        let item = insert_item(connection, instance, &item_data(copy), &places)?;
        link(connection, item, to)?;
        copied = copied.saturating_add(1);
    }
    Ok(copied)
}
