// SPDX-License-Identifier: GPL-3.0-or-later
//! Baskets of orders on SQLite (docs/specs/acquisitions/orders.md, items 1 to 4).
//!
//! The rules of one basket and of who may manage it are checked by
//! [`elzevir_domain::acquisitions::basket::BasketDraft::checked`] and [`may_manage`]; the vendor, the contract, the branches, the
//! people and the version read are checked here, in the command's transaction.

use elzevir_app::accounts::SendId;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketCount, BasketDeleted, BasketDeletion, BasketHeader,
    BasketId, BasketLine, BasketOutput, Baskets, BasketsError, OrderMailed, StoredBasket,
};
use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::order_cancellations::LineCancel;
use elzevir_app::order_lines::LineId;
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{ContractId, VendorId};
use elzevir_domain::acquisitions::basket::{
    Basket, BasketPeople, ItemsMade, OrderManager, may_manage,
};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::next_id::next_id;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<BasketChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Baskets(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Refuses a form already sent, naming the basket it made, while the basket is there (item 29).
fn sent_before(tx: &WriteTx<'_>, kind: &str, send: Option<&SendId>) -> Checked<()> {
    let at = (kind, "$.Baskets.Add.send");
    let Some(entry) = crate::sent_once::earlier(tx, at, send).map_err(storage)? else {
        return Ok(());
    };
    let made = crate::sent_once::touched(tx, entry, AuditEntity::Basket).map_err(storage)?;
    let there = made
        .map(|id| {
            tx.connection().query_row(
                "SELECT EXISTS (SELECT 1 FROM baskets WHERE id = ?1)",
                [id],
                |row| row.get::<_, bool>(0),
            )
        })
        .transpose()
        .map_err(storage)?;
    match made {
        Some(id) if there == Some(true) => {
            Err(refused(BasketChangeRefusal::AlreadySent(BasketId(id))))
        }
        _ => Ok(()),
    }
}

/// Applies a basket command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &BasketCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let manager = Manager::read(connection, tx.actor())?;
    let output = match command {
        BasketCommand::Add {
            vendor,
            header,
            today,
            send,
        } => {
            sent_before(tx, command.kind(), send.as_ref())?;
            add(connection, tx.actor(), *vendor, header, *today)?
        }
        BasketCommand::Edit {
            id,
            row_version,
            header,
            today,
        } => {
            let current = current(connection, *id, *row_version, manager.as_ref())?;
            edit(connection, *id, &current, header, *today)?
        }
        BasketCommand::SetUsers {
            id,
            row_version,
            users,
        } => {
            current(connection, *id, *row_version, manager.as_ref())?;
            set_users(connection, *id, users)?
        }
        BasketCommand::Close {
            id,
            row_version,
            today,
            group,
        } => {
            let current = current(connection, *id, *row_version, manager.as_ref())?;
            let closed = close(connection, *id, &current, *today)?;
            if *group {
                crate::basket_groups::group_closed_basket(connection, *id)?;
            }
            closed
        }
        BasketCommand::Reopen { id, row_version } => {
            let current = current(connection, *id, *row_version, manager.as_ref())?;
            reopen(connection, *id, &current)?
        }
        BasketCommand::RecordOrderMail { id, sent_at, to } => {
            record_order_mail(connection, tx.actor(), *id, manager.as_ref(), *sent_at, to)?
        }
        BasketCommand::Delete(deletion) => delete(tx, manager.as_ref(), deletion)?,
        BasketCommand::MigrateKoha(batch) => crate::koha_baskets::migrate(connection, batch)?,
    };
    Ok(WriteOutput::Baskets(output))
}

/// Deletes a basket after cancelling each of its lines that is not cancelled, then its
/// lines, cancelled ones too, as Koha's foreign keys delete its orders (item 7). Koha:
/// `basket.pl`, `cud-delete`.
fn delete(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    deletion: &BasketDeletion,
) -> Checked<BasketOutput> {
    let connection = tx.connection();
    let current = current(connection, deletion.id, deletion.row_version, manager)?;
    let documents = crate::purchase_files::count(connection, PurchaseOwner::Basket(deletion.id))
        .map_err(storage)?;
    if documents > 0 {
        return Err(refused(BasketChangeRefusal::HasDocuments(documents)));
    }
    let received = received_lines(connection, deletion.id)?;
    if received > 0 {
        return Err(refused(BasketChangeRefusal::HasReceived(received)));
    }
    let mut lines = Vec::new();
    for (line, row_version) in lines_to_cancel(connection, deletion.id)? {
        let cancel = LineCancel {
            id: line,
            row_version,
            reason: None,
            delete_record: deletion.delete_records,
            at: deletion.at.clone(),
        };
        lines.push(crate::order_cancellations::cancel(tx, manager, &cancel)?);
    }
    connection
        .execute(
            "DELETE FROM order_lines WHERE basket_id = ?1",
            [deletion.id.0],
        )
        .map_err(storage)?;
    connection
        .execute("DELETE FROM baskets WHERE id = ?1", [deletion.id.0])
        .map_err(storage)?;
    Ok(BasketOutput::Deleted(Box::new(BasketDeleted {
        id: deletion.id,
        vendor: current.vendor,
        lines,
    })))
}

/// How many lines of basket `id` were received.
fn received_lines(connection: &Connection, id: BasketId) -> Checked<u32> {
    connection
        .query_row(
            "SELECT count(*) FROM order_lines WHERE basket_id = ?1 AND status = ?2",
            params![id.0, LineStatus::Complete.as_str()],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// The lines of basket `id` that are not cancelled, with their versions, in line order.
fn lines_to_cancel(connection: &Connection, id: BasketId) -> Checked<Vec<(LineId, i64)>> {
    let mut statement = connection
        .prepare(
            "SELECT id, row_version FROM order_lines
             WHERE basket_id = ?1 AND status <> ?2 ORDER BY id",
        )
        .map_err(storage)?;
    statement
        .query_map(params![id.0, LineStatus::Cancelled.as_str()], |row| {
            Ok((LineId(row.get(0)?), row.get(1)?))
        })
        .and_then(Iterator::collect)
        .map_err(storage)
}

/// Who sends a basket or order line command: `None` for the command line and the switch,
/// which are not staff requests and may change any basket.
pub(crate) struct Manager {
    staff: StaffId,
    orders: bool,
    all_orders: bool,
}

impl Manager {
    /// The staff member `actor` with their order permissions; `None` without one.
    pub(crate) fn read(connection: &Connection, actor: Option<i64>) -> Checked<Option<Self>> {
        let Some(actor) = actor else {
            return Ok(None);
        };
        let holds = |permission: Permission| -> Checked<bool> {
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM staff_permissions
                                   WHERE staff_id = ?1 AND permission = ?2)",
                    params![actor, permission.as_str()],
                    |row| row.get(0),
                )
                .map_err(storage)
        };
        Ok(Some(Self {
            staff: StaffId(actor),
            orders: holds(Permission::Orders)?,
            all_orders: holds(Permission::AllOrders)?,
        }))
    }

    /// Whether they may manage basket `id`, created by `creator` (item 4).
    pub(crate) fn manages(
        &self,
        connection: &Connection,
        id: BasketId,
        creator: Option<StaffId>,
    ) -> Checked<bool> {
        let users = read_users(connection, id).map_err(storage)?;
        let people = BasketPeople {
            creator: creator.as_ref(),
            users: &users,
        };
        let who = OrderManager {
            id: &self.staff,
            orders: self.orders,
            all_orders: self.all_orders,
        };
        Ok(may_manage(&people, &who))
    }
}

/// What a change reads of a stored basket.
struct Current {
    vendor: VendorId,
    contract: Option<ContractId>,
    standing: bool,
    closed: bool,
}

/// Refuses an unknown basket, one changed since `row_version` was read, or one that
/// `manager` may not manage (item 4).
fn current(
    connection: &Connection,
    id: BasketId,
    row_version: i64,
    manager: Option<&Manager>,
) -> Checked<Current> {
    let found = connection
        .query_row(
            "SELECT vendor_id, contract_id, creator_id, row_version, standing,
                 closed_on IS NOT NULL
             FROM baskets WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    Current {
                        vendor: VendorId(row.get(0)?),
                        contract: row.get::<_, Option<i64>>(1)?.map(ContractId),
                        standing: row.get(4)?,
                        closed: row.get(5)?,
                    },
                    row.get::<_, Option<i64>>(2)?.map(StaffId),
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((current, creator, stored_version)) = found else {
        return Err(refused(BasketChangeRefusal::Unknown(id)));
    };
    if let Some(manager) = manager
        && !manager.manages(connection, id, creator)?
    {
        return Err(refused(BasketChangeRefusal::NotYours));
    }
    if stored_version != row_version {
        return Err(refused(BasketChangeRefusal::Stale));
    }
    Ok(current)
}

/// The basket of `header`, checked with its branches and its contract, which must be one of
/// `vendor`'s that has not ended by `today` unless the basket already names it (item 1).
fn checked(
    connection: &Connection,
    vendor: VendorId,
    header: &BasketHeader,
    named: Option<ContractId>,
    today: Date,
) -> Checked<Basket> {
    let basket = header.basket.clone().checked().map_err(refused)?;
    for branch in [
        basket.billing_branch,
        basket.delivery_branch,
        basket.managing_branch,
    ]
    .into_iter()
    .flatten()
    {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM branches WHERE id = ?1)",
                [branch.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !exists {
            return Err(refused(BasketChangeRefusal::UnknownBranch(branch)));
        }
    }
    if let Some(contract) = header.contract {
        let end: Option<String> = connection
            .query_row(
                "SELECT end_day FROM vendor_contracts WHERE id = ?1 AND vendor_id = ?2",
                params![contract.0, vendor.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        let Some(end) = end else {
            return Err(refused(BasketChangeRefusal::UnknownContract(contract)));
        };
        // The day is stored as ISO text, so it compares as the date it holds.
        if named != Some(contract) && end.as_str() < today.to_string().as_str() {
            return Err(refused(BasketChangeRefusal::ContractEnded));
        }
    }
    Ok(basket)
}

/// Creates a basket for active vendor `vendor`, made by `actor` on `today` (item 1).
fn add(
    connection: &Connection,
    actor: Option<i64>,
    vendor: VendorId,
    header: &BasketHeader,
    today: Date,
) -> Checked<BasketOutput> {
    let active: Option<bool> = connection
        .query_row(
            "SELECT active FROM vendors WHERE id = ?1",
            [vendor.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match active {
        None => return Err(refused(BasketChangeRefusal::UnknownVendor(vendor))),
        Some(false) => return Err(refused(BasketChangeRefusal::InactiveVendor)),
        Some(true) => {}
    }
    let basket = checked(connection, vendor, header, None, today)?;
    connection
        .execute(
            concat!(
                "INSERT INTO baskets (id, vendor_id, name, note, vendor_note, billing_branch_id,
                 delivery_branch_id, managing_branch_id, standing, items_made, contract_id,
                 creator_id, created_on)
             VALUES (",
                next_id!(baskets),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
            ),
            params![
                vendor.0,
                basket.name,
                basket.note,
                basket.vendor_note,
                basket.billing_branch.map(|branch| branch.0),
                basket.delivery_branch.map(|branch| branch.0),
                basket.managing_branch.map(|branch| branch.0),
                basket.standing,
                basket.items_made.map(ItemsMade::as_str),
                header.contract.map(|contract| contract.0),
                actor,
                today.to_string(),
            ],
        )
        .map_err(storage)?;
    Ok(BasketOutput::Saved {
        id: BasketId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

/// Saves the header of basket `id` (item 1).
fn edit(
    connection: &Connection,
    id: BasketId,
    current: &Current,
    header: &BasketHeader,
    today: Date,
) -> Checked<BasketOutput> {
    let basket = checked(connection, current.vendor, header, current.contract, today)?;
    let row_version: i64 = connection
        .query_row(
            "UPDATE baskets SET name = ?2, note = ?3, vendor_note = ?4, billing_branch_id = ?5,
                 delivery_branch_id = ?6, managing_branch_id = ?7, standing = ?8,
                 items_made = ?9, contract_id = ?10, row_version = row_version + 1
             WHERE id = ?1 RETURNING row_version",
            params![
                id.0,
                basket.name,
                basket.note,
                basket.vendor_note,
                basket.billing_branch.map(|branch| branch.0),
                basket.delivery_branch.map(|branch| branch.0),
                basket.managing_branch.map(|branch| branch.0),
                basket.standing,
                basket.items_made.map(ItemsMade::as_str),
                header.contract.map(|contract| contract.0),
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(BasketOutput::Saved { id, row_version })
}

/// Replaces the users of basket `id` (item 4; Koha: `ModBasketUsers`).
fn set_users(connection: &Connection, id: BasketId, users: &[StaffId]) -> Checked<BasketOutput> {
    for user in users {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id = ?1)",
                [user.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !exists {
            return Err(refused(BasketChangeRefusal::UnknownStaff(*user)));
        }
    }
    connection
        .execute("DELETE FROM basket_users WHERE basket_id = ?1", [id.0])
        .map_err(storage)?;
    for user in users {
        connection
            .execute(
                "INSERT OR IGNORE INTO basket_users (basket_id, staff_id) VALUES (?1, ?2)",
                params![id.0, user.0],
            )
            .map_err(storage)?;
    }
    let row_version: i64 = connection
        .query_row(
            "UPDATE baskets SET row_version = row_version + 1 WHERE id = ?1
             RETURNING row_version",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(BasketOutput::Saved { id, row_version })
}

/// Closes basket `id` on `today`: its lines that are neither complete nor cancelled become
/// ordered (item 5; Koha: `Koha::Acquisition::Basket::close`). Refused for a closed or
/// standing basket, one without any line (Koha's `unclosable` counts cancelled lines), and
/// one with a line not cancelled whose price is uncertain (Koha's page hides the button).
fn close(
    connection: &Connection,
    id: BasketId,
    current: &Current,
    today: Date,
) -> Checked<BasketOutput> {
    if current.closed {
        return Err(refused(BasketChangeRefusal::AlreadyClosed));
    }
    if current.standing {
        return Err(refused(BasketChangeRefusal::Standing));
    }
    let (lines, uncertain): (i64, bool) = connection
        .query_row(
            "SELECT count(*),
                 coalesce(max(uncertain = 1 AND status <> 'cancelled'), 0)
             FROM order_lines WHERE basket_id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    if lines == 0 {
        return Err(refused(BasketChangeRefusal::NoLines));
    }
    if uncertain {
        return Err(refused(BasketChangeRefusal::UncertainPrice));
    }
    set_line_status(connection, id, LineStatus::Ordered)?;
    let row_version: i64 = connection
        .query_row(
            "UPDATE baskets SET closed_on = ?2, row_version = row_version + 1 WHERE id = ?1
             RETURNING row_version",
            params![id.0, today.to_string()],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(BasketOutput::Saved { id, row_version })
}

/// Reopens closed basket `id`: its lines that are neither complete nor cancelled become new
/// again, partly received ones included (item 6; Koha: `ReopenBasket`).
fn reopen(connection: &Connection, id: BasketId, current: &Current) -> Checked<BasketOutput> {
    if !current.closed {
        return Err(refused(BasketChangeRefusal::NotClosed));
    }
    let grouped: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM basket_group_baskets WHERE basket_id = ?1)",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if grouped {
        return Err(refused(BasketChangeRefusal::Grouped));
    }
    set_line_status(connection, id, LineStatus::New)?;
    let row_version: i64 = connection
        .query_row(
            "UPDATE baskets SET closed_on = NULL, row_version = row_version + 1 WHERE id = ?1
             RETURNING row_version",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(BasketOutput::Saved { id, row_version })
}

/// Records that the order of basket `id` went to `to` at `sent_at`, sent by `actor`
/// (item 8). The e-mail went before, so no version is checked; the basket must still
/// exist and be `manager`'s.
fn record_order_mail(
    connection: &Connection,
    actor: Option<i64>,
    id: BasketId,
    manager: Option<&Manager>,
    sent_at: jiff::Timestamp,
    to: &str,
) -> Checked<BasketOutput> {
    let to = to.trim();
    if to.is_empty() || to.chars().count() > MAX_ADDRESS {
        return Err(refused(BasketChangeRefusal::MailAddress));
    }
    let creator: Option<Option<i64>> = connection
        .query_row(
            "SELECT creator_id FROM baskets WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(creator) = creator else {
        return Err(refused(BasketChangeRefusal::Unknown(id)));
    };
    if let Some(manager) = manager
        && !manager.manages(connection, id, creator.map(StaffId))?
    {
        return Err(refused(BasketChangeRefusal::NotYours));
    }
    connection
        .execute(
            "INSERT INTO basket_order_mails (basket_id, sent_at, staff_id, recipient)
             VALUES (?1, ?2, ?3, ?4)",
            params![id.0, sent_at.to_string(), actor, to],
        )
        .map_err(storage)?;
    Ok(BasketOutput::OrderMailed(id))
}

/// Most characters of an e-mail address (RFC 5321's path, less its brackets).
const MAX_ADDRESS: usize = 254;

/// Gives every line of basket `id` that is neither complete nor cancelled `status`, a new
/// version for those it changes.
fn set_line_status(connection: &Connection, id: BasketId, status: LineStatus) -> Checked<()> {
    connection
        .execute(
            "UPDATE order_lines SET status = ?2, row_version = row_version + 1
             WHERE basket_id = ?1 AND status NOT IN ('complete', 'cancelled') AND status <> ?2",
            params![id.0, status.as_str()],
        )
        .map_err(storage)?;
    Ok(())
}

/// How many baskets name vendor `vendor`, which then cannot be deleted
/// (docs/specs/acquisitions/vendors.md, item 7).
pub(crate) fn baskets_of_vendor(
    connection: &Connection,
    vendor: VendorId,
) -> Result<usize, rusqlite::Error> {
    count(
        connection,
        "SELECT count(*) FROM baskets WHERE vendor_id = ?1",
        vendor.0,
    )
}

/// How many baskets name contract `contract`, which then cannot be deleted
/// (docs/specs/acquisitions/vendors.md, item 22).
pub(crate) fn baskets_of_contract(
    connection: &Connection,
    contract: ContractId,
) -> Result<usize, rusqlite::Error> {
    count(
        connection,
        "SELECT count(*) FROM baskets WHERE contract_id = ?1",
        contract.0,
    )
}

fn count(connection: &Connection, sql: &str, id: i64) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(sql, [id], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

fn read_users(connection: &Connection, id: BasketId) -> Result<Vec<StaffId>, rusqlite::Error> {
    let mut statement = connection
        .prepare("SELECT staff_id FROM basket_users WHERE basket_id = ?1 ORDER BY staff_id")?;
    statement
        .query_map([id.0], |row| Ok(StaffId(row.get(0)?)))?
        .collect()
}

pub(crate) fn day(row: &Row<'_>, at: usize) -> Result<Date, rusqlite::Error> {
    let text: String = row.get(at)?;
    text.parse()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(at, Type::Text, Box::new(error)))
}

pub(crate) fn closed_day(row: &Row<'_>, at: usize) -> Result<Option<Date>, rusqlite::Error> {
    if row.get::<_, Option<String>>(at)?.is_none() {
        return Ok(None);
    }
    day(row, at).map(Some)
}

fn read_baskets(
    connection: &Connection,
    vendor: VendorId,
) -> Result<Vec<BasketLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT id, name, standing, created_on, closed_on FROM baskets WHERE vendor_id = ?1
         ORDER BY created_on DESC, id DESC",
    )?;
    statement
        .query_map([vendor.0], |row| {
            Ok(BasketLine {
                id: BasketId(row.get(0)?),
                name: row.get(1)?,
                standing: row.get(2)?,
                created_on: day(row, 3)?,
                closed_on: closed_day(row, 4)?,
            })
        })?
        .collect()
}

fn items_made(row: &Row<'_>, at: usize) -> Result<Option<ItemsMade>, rusqlite::Error> {
    row.get::<_, Option<String>>(at)?
        .map(|name| {
            ItemsMade::from_name(&name).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(
                    at,
                    Type::Text,
                    format!("unknown moment for Items: {name}").into(),
                )
            })
        })
        .transpose()
}

fn read_basket(
    connection: &Connection,
    id: BasketId,
) -> Result<Option<StoredBasket>, rusqlite::Error> {
    let found = connection
        .query_row(
            "SELECT row_version, vendor_id, name, note, vendor_note, billing_branch_id,
                 delivery_branch_id, managing_branch_id, standing, items_made, contract_id,
                 creator_id, created_on, closed_on
             FROM baskets WHERE id = ?1",
            [id.0],
            |row| {
                let branch = |at: usize| -> Result<Option<BranchId>, rusqlite::Error> {
                    Ok(row.get::<_, Option<i64>>(at)?.map(BranchId))
                };
                Ok(StoredBasket {
                    id,
                    row_version: row.get(0)?,
                    vendor: VendorId(row.get(1)?),
                    basket: Basket {
                        name: row.get(2)?,
                        note: row.get(3)?,
                        vendor_note: row.get(4)?,
                        billing_branch: branch(5)?,
                        delivery_branch: branch(6)?,
                        managing_branch: branch(7)?,
                        standing: row.get(8)?,
                        items_made: items_made(row, 9)?,
                    },
                    contract: row.get::<_, Option<i64>>(10)?.map(ContractId),
                    creator: row.get::<_, Option<i64>>(11)?.map(StaffId),
                    users: Vec::new(),
                    created_on: day(row, 12)?,
                    closed_on: closed_day(row, 13)?,
                    order_mail: None,
                    group: None,
                })
            },
        )
        .optional()?;
    let Some(mut basket) = found else {
        return Ok(None);
    };
    basket.users = read_users(connection, id)?;
    basket.order_mail = read_order_mail(connection, id)?;
    basket.group = crate::basket_groups::group_of_basket(connection, id)?;
    Ok(Some(basket))
}

/// The last e-mail of basket `id`'s order (item 8).
fn read_order_mail(
    connection: &Connection,
    id: BasketId,
) -> Result<Option<OrderMailed>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT sent_at, recipient FROM basket_order_mails WHERE basket_id = ?1
             ORDER BY id DESC LIMIT 1",
            [id.0],
            |row| {
                let text: String = row.get(0)?;
                let sent_at = text.parse().map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
                })?;
                Ok(OrderMailed {
                    sent_at,
                    to: row.get(1)?,
                })
            },
        )
        .optional()
}

fn unavailable(error: &impl std::fmt::Display) -> BasketsError {
    BasketsError::Unavailable(error.to_string())
}

fn read_counts(
    connection: &Connection,
) -> Result<BTreeMap<VendorId, BasketCount>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT vendor_id, count(*) FILTER (WHERE closed_on IS NULL),
             count(*) FILTER (WHERE closed_on IS NOT NULL)
         FROM baskets GROUP BY vendor_id",
    )?;
    statement
        .query_map([], |row| {
            Ok((
                VendorId(row.get(0)?),
                BasketCount {
                    open: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                    closed: u64::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                },
            ))
        })?
        .collect()
}

impl Baskets for ElzevirStore {
    fn counts(&self) -> Result<BTreeMap<VendorId, BasketCount>, BasketsError> {
        self.readers()
            .read(read_counts)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn baskets(&self, vendor: VendorId) -> Result<Vec<BasketLine>, BasketsError> {
        self.readers()
            .read(|connection| read_baskets(connection, vendor))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn basket(&self, id: BasketId) -> Result<Option<StoredBasket>, BasketsError> {
        self.readers()
            .read(|connection| read_basket(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn order_text(&self) -> Result<Option<NoticeText>, BasketsError> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT subject, body FROM notice_texts WHERE kind = ?1",
                        [NoticeTextKind::Order.as_str()],
                        |row| {
                            Ok(NoticeText {
                                subject: row.get(0)?,
                                body: row.get(1)?,
                            })
                        },
                    )
                    .optional()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_baskets(
        &self,
        actor: StaffId,
        command: BasketCommand,
    ) -> Result<BasketOutput, BasketsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Baskets(command))
            .map_err(|error| match error {
                SubmitError::Busy => BasketsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Baskets(output)) => Ok(output),
            Ok(_) => Err(BasketsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Baskets(refusal))) => {
                Err(BasketsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
