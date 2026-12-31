// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors' invoices on SQLite (docs/specs/acquisitions/receiving.md, items 1 to 5).
//!
//! The rules of one invoice are checked by
//! [`elzevir_domain::acquisitions::invoice::InvoiceDraft::checked`] and
//! [`InvoiceState`]; the vendor, the shipping fund and the version read are checked here, in
//! the command's transaction.

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::invoice_adjustments::{AdjustmentChange, AdjustmentReason, StoredAdjustment};
use elzevir_app::invoices::{
    FundInvoiceCost, INVOICES_PER_PAGE, InvoiceChangeRefusal, InvoiceCommand, InvoiceFilter,
    InvoiceHeader, InvoiceId, InvoiceOutput, InvoicePage, Invoices, InvoicesError, MAX_MERGED,
    StoredInvoice,
};
use elzevir_app::purchase_files::FileOwner;
use elzevir_app::staff::StaffId;
use elzevir_app::suggestion_cost::FundChoice;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{Invoice, InvoiceState, number_key};
use jiff::civil::Date;
use rusqlite::types::{Type, Value};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};

use crate::next_id::next_id;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: impl Into<InvoiceChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Invoices(refusal.into()))
}

pub(crate) fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies an invoice command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &InvoiceCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let output = match command {
        InvoiceCommand::Add { vendor, header } => add(connection, tx.actor(), *vendor, header)?,
        InvoiceCommand::Edit {
            id,
            row_version,
            header,
        } => {
            let current = current(connection, *id, *row_version)?;
            edit(connection, tx.actor(), *id, &current, header)?
        }
        InvoiceCommand::Close {
            id,
            row_version,
            today,
        } => {
            let current = current(connection, *id, *row_version)?;
            let state = current.state.close(*today).map_err(refused)?;
            set_state(connection, *id, state)?
        }
        InvoiceCommand::Reopen { id, row_version } => {
            let current = current(connection, *id, *row_version)?;
            let state = current.state.reopen().map_err(refused)?;
            set_state(connection, *id, state)?
        }
        InvoiceCommand::Merge {
            id,
            row_version,
            header,
            others,
        } => merge(connection, tx.actor(), (*id, *row_version), header, others)?,
        InvoiceCommand::Delete { id, row_version } => {
            current(connection, *id, *row_version)?;
            let lines = crate::order_receipts::lines_of_invoice(connection, *id)?;
            if lines > 0 {
                return Err(refused(InvoiceChangeRefusal::HasLines(lines)));
            }
            let documents = crate::purchase_files::count(connection, FileOwner::Invoice(*id))
                .map_err(storage)?;
            if documents > 0 {
                return Err(refused(InvoiceChangeRefusal::HasDocuments(documents)));
            }
            let packages =
                crate::online_collection::packages_paid_by(connection, *id).map_err(storage)?;
            if packages > 0 {
                return Err(refused(InvoiceChangeRefusal::PaysPackages(packages)));
            }
            // Its adjustments go with it, by the foreign key's cascade (item 5).
            connection
                .execute("DELETE FROM invoices WHERE id = ?1", [id.0])
                .map_err(storage)?;
            InvoiceOutput::Deleted(*id)
        }
        InvoiceCommand::Adjustment(change) => {
            if let AdjustmentChange::Add { invoice, send, .. } = change {
                let at = (command.kind(), "$.Invoices.Adjustment.Add.send");
                let sent = crate::sent_once::earlier(tx, at, send.as_ref()).map_err(storage)?;
                if sent.is_some() {
                    return Err(refused(InvoiceChangeRefusal::AlreadySent(*invoice)));
                }
            }
            crate::invoice_adjustments::apply(connection, tx.actor(), change)?
        }
        InvoiceCommand::AdjustmentReason(change) => {
            crate::invoice_adjustments::change_reason(connection, change)?
        }
        InvoiceCommand::Receive(receipt) => crate::order_receipts::receive(tx, receipt)?,
        InvoiceCommand::UndoReceipt(undo) => crate::order_receipt_undo::undo_receipt(tx, undo)?,
        InvoiceCommand::MigrateKoha(koha) => crate::koha_invoices::migrate(connection, koha)?,
        InvoiceCommand::MigrateKohaReceipts(receipts) => {
            crate::koha_receipts::migrate(connection, receipts)?
        }
        InvoiceCommand::MigrateKohaReasons(names) => {
            crate::koha_invoices::migrate_reasons(connection, names)?
        }
    };
    Ok(WriteOutput::Invoices(output))
}

/// What a change reads of a stored invoice.
pub(crate) struct Current {
    pub(crate) vendor: VendorId,
    shipping_fund: Option<FundId>,
    pub(crate) state: InvoiceState,
}

/// Refuses an unknown invoice, or one changed since `row_version` was read.
pub(crate) fn current(
    connection: &Connection,
    id: InvoiceId,
    row_version: i64,
) -> Checked<Current> {
    let found = connection
        .query_row(
            "SELECT shipping_fund_id, closed_on, row_version, vendor_id FROM invoices
             WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?.map(FundId),
                    day(row, 1)?,
                    row.get::<_, i64>(2)?,
                    VendorId(row.get(3)?),
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((shipping_fund, closed_on, stored_version, vendor)) = found else {
        return Err(refused(InvoiceChangeRefusal::Unknown(id)));
    };
    if stored_version != row_version {
        return Err(refused(InvoiceChangeRefusal::Stale));
    }
    Ok(Current {
        vendor,
        shipping_fund,
        state: InvoiceState::of(closed_on),
    })
}

/// The invoice of `header`, checked with its shipping fund (item 1).
fn checked(
    connection: &Connection,
    actor: Option<i64>,
    header: &InvoiceHeader,
    named: Option<FundId>,
) -> Checked<Invoice> {
    let invoice = header.invoice.clone().checked().map_err(refused)?;
    check_fund(connection, actor, header.shipping_fund, named)?;
    Ok(invoice)
}

/// Refuses `fund` for a shipping cost or an adjustment unless it is in an active budget
/// that is not locked and one `actor` may use; the fund already `named` stays (items 1 and
/// 6). The command line, without an actor, needs only an open budget.
pub(crate) fn check_fund(
    connection: &Connection,
    actor: Option<i64>,
    fund: Option<FundId>,
    named: Option<FundId>,
) -> Checked<()> {
    let Some(fund) = fund else {
        return Ok(());
    };
    if named == Some(fund) {
        return Ok(());
    }
    let open = connection
        .query_row(
            "SELECT b.active AND NOT b.locked FROM funds f JOIN budgets b ON b.id = f.budget_id
             WHERE f.id = ?1",
            [fund.0],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(storage)?;
    match open {
        None => return Err(refused(InvoiceChangeRefusal::UnknownFund(fund))),
        Some(false) => return Err(refused(InvoiceChangeRefusal::FundClosed)),
        Some(true) => {}
    }
    if let Some(actor) = actor
        && crate::funds::may_charge_invoice(connection, fund, StaffId(actor)).map_err(storage)?
            != Some(true)
    {
        return Err(refused(InvoiceChangeRefusal::FundNotYours));
    }
    Ok(())
}

/// Creates an open invoice for `vendor` (item 1). Koha creates one for any vendor, active
/// or not, and so does the Elzevir.
fn add(
    connection: &Connection,
    actor: Option<i64>,
    vendor: VendorId,
    header: &InvoiceHeader,
) -> Checked<InvoiceOutput> {
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM vendors WHERE id = ?1)",
            [vendor.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !exists {
        return Err(refused(InvoiceChangeRefusal::UnknownVendor(vendor)));
    }
    let invoice = checked(connection, actor, header, None)?;
    connection
        .execute(
            concat!(
                "INSERT INTO invoices (id, vendor_id, number, number_key, shipped_on, billed_on,
                 shipping, shipping_fund_id)
             VALUES (",
                next_id!(invoices),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7)"
            ),
            params![
                vendor.0,
                invoice.number,
                invoice.number_key(),
                invoice.shipped_on.map(|day| day.to_string()),
                invoice.billed_on.map(|day| day.to_string()),
                invoice.shipping.map(Amount::millionths),
                header.shipping_fund.map(|fund| fund.0),
            ],
        )
        .map_err(storage)?;
    Ok(InvoiceOutput::Saved {
        id: InvoiceId(connection.last_insert_rowid()),
        row_version: 1,
    })
}

/// Saves the header of invoice `id`, open or closed, as Koha's page does (item 4).
fn edit(
    connection: &Connection,
    actor: Option<i64>,
    id: InvoiceId,
    current: &Current,
    header: &InvoiceHeader,
) -> Checked<InvoiceOutput> {
    let invoice = checked(connection, actor, header, current.shipping_fund)?;
    connection
        .execute(
            "UPDATE invoices SET number = ?2, number_key = ?3, shipped_on = ?4, billed_on = ?5,
                 shipping = ?6, shipping_fund_id = ?7, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                invoice.number,
                invoice.number_key(),
                invoice.shipped_on.map(|day| day.to_string()),
                invoice.billed_on.map(|day| day.to_string()),
                invoice.shipping.map(Amount::millionths),
                header.shipping_fund.map(|fund| fund.0),
            ],
        )
        .map_err(storage)?;
    saved(connection, id)
}

/// Merges `others` into the invoice `kept` names, at the version read, whose header becomes
/// `header` (item 5). The invoices are of one vendor and all open or all closed; the
/// others' adjustments move to it and the others are deleted. Their received lines move
/// too once lines are received (part 11.5b).
///
/// Koha: `C4::Acquisition::MergeInvoices`, which deletes the others' adjustments with
/// them; here they move, so the funds' totals do not change.
fn merge(
    connection: &Connection,
    actor: Option<i64>,
    kept: (InvoiceId, i64),
    header: &InvoiceHeader,
    others: &[(InvoiceId, i64)],
) -> Checked<InvoiceOutput> {
    if others.len() > MAX_MERGED {
        return Err(refused(InvoiceChangeRefusal::MergeTooMany));
    }
    let (id, row_version) = kept;
    let others: BTreeMap<InvoiceId, i64> = others
        .iter()
        .copied()
        .filter(|(other, _)| *other != id)
        .collect();
    if others.is_empty() {
        return Err(refused(InvoiceChangeRefusal::MergeAlone));
    }
    let mut stays = current(connection, id, row_version)?;
    for (other, version) in &others {
        let merged = current(connection, *other, *version)?;
        if merged.vendor != stays.vendor {
            return Err(refused(InvoiceChangeRefusal::MergeVendors));
        }
        if merged.state.closed_on().is_some() != stays.state.closed_on().is_some() {
            return Err(refused(InvoiceChangeRefusal::MergeStates));
        }
        // A fund the merged invoices already charge stays, as on the invoice itself.
        if merged.shipping_fund.is_some() && merged.shipping_fund == header.shipping_fund {
            stays.shipping_fund = merged.shipping_fund;
        }
    }
    edit(connection, actor, id, &stays, header)?;
    for other in others.keys() {
        crate::order_receipts::move_lines(connection, *other, id)?;
        crate::purchase_files::move_to_invoice(connection, *other, id).map_err(storage)?;
        crate::online_collection::move_payments(connection, *other, id).map_err(storage)?;
        crate::purchase_fields::join_invoice(connection, *other, id)?;
        connection
            .execute(
                "UPDATE invoice_adjustments SET invoice_id = ?1, row_version = row_version + 1
                 WHERE invoice_id = ?2",
                params![id.0, other.0],
            )
            .map_err(storage)?;
        connection
            .execute("DELETE FROM invoices WHERE id = ?1", [other.0])
            .map_err(storage)?;
    }
    saved(connection, id)
}

/// Stores the closing day of invoice `id` (item 4).
fn set_state(
    connection: &Connection,
    id: InvoiceId,
    state: InvoiceState,
) -> Checked<InvoiceOutput> {
    connection
        .execute(
            "UPDATE invoices SET closed_on = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, state.closed_on().map(|day| day.to_string())],
        )
        .map_err(storage)?;
    saved(connection, id)
}

fn saved(connection: &Connection, id: InvoiceId) -> Checked<InvoiceOutput> {
    let row_version = connection
        .query_row(
            "SELECT row_version FROM invoices WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(InvoiceOutput::Saved { id, row_version })
}

/// How many invoices name vendor `vendor`, for the refusal to delete it (item 5).
pub(crate) fn count_for_vendor(
    connection: &Connection,
    vendor: VendorId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM invoices WHERE vendor_id = ?1",
        [vendor.0],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// How many shipping costs and adjustments of invoices charge fund `fund`, for the
/// refusal to delete it (item 5).
pub(crate) fn count_for_fund(
    connection: &Connection,
    fund: FundId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(
        "SELECT (SELECT count(*) FROM invoices WHERE shipping_fund_id = ?1)
              + (SELECT count(*) FROM invoice_adjustments WHERE fund_id = ?1)",
        [fund.0],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(0))
}

const COLUMNS: &str = "id, row_version, vendor_id, number, shipped_on, billed_on, shipping,
    shipping_fund_id, closed_on";

/// The ordering of a vendor's invoices: open ones first, newest shipment first (an invoice
/// without a shipment day last), then by number and id.
const ORDER: &str = "closed_on IS NOT NULL, shipped_on IS NULL, shipped_on DESC, number_key, id";

fn read_invoice_row(row: &Row<'_>) -> Result<StoredInvoice, rusqlite::Error> {
    let shipping = row
        .get::<_, Option<i64>>(6)?
        .map(|millionths| {
            Amount::from_millionths(millionths).map_err(|error| conversion(6, &error))
        })
        .transpose()?;
    Ok(StoredInvoice {
        id: InvoiceId(row.get(0)?),
        row_version: row.get(1)?,
        vendor: VendorId(row.get(2)?),
        invoice: Invoice {
            number: row.get(3)?,
            shipped_on: day(row, 4)?,
            billed_on: day(row, 5)?,
            shipping,
        },
        shipping_fund: row.get::<_, Option<i64>>(7)?.map(FundId),
        state: InvoiceState::of(day(row, 8)?),
    })
}

fn day(row: &Row<'_>, column: usize) -> Result<Option<Date>, rusqlite::Error> {
    row.get::<_, Option<String>>(column)?
        .map(|text| text.parse().map_err(|error| conversion(column, &error)))
        .transpose()
}

fn conversion(column: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.to_string().into())
}

fn read_invoice(
    connection: &Connection,
    id: InvoiceId,
) -> Result<Option<StoredInvoice>, rusqlite::Error> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM invoices WHERE id = ?1"),
            [id.0],
            read_invoice_row,
        )
        .optional()
}

fn read_vendor_invoices(
    connection: &Connection,
    vendor: VendorId,
) -> Result<Vec<StoredInvoice>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM invoices WHERE vendor_id = ?1 ORDER BY {ORDER}"
    ))?;
    statement.query_map([vendor.0], read_invoice_row)?.collect()
}

fn read_same_number(
    connection: &Connection,
    vendor: VendorId,
    number: &str,
    except: Option<InvoiceId>,
) -> Result<Vec<StoredInvoice>, rusqlite::Error> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM invoices WHERE vendor_id = ?1 AND number_key = ?2
             AND id IS NOT ?3
         ORDER BY {ORDER}"
    ))?;
    statement
        .query_map(
            params![vendor.0, number_key(number), except.map(|id| id.0)],
            read_invoice_row,
        )?
        .collect()
}

/// The conditions of a filter, each one passing when its parameter is empty: vendor (1),
/// number (2), shipped from and to (3, 4), billed from and to (5, 6), open or closed (7).
const FILTERED: &str = "(?1 IS NULL OR vendor_id = ?1)
    AND (?2 = '' OR instr(number_key, ?2) > 0)
    AND (?3 IS NULL OR shipped_on >= ?3) AND (?4 IS NULL OR shipped_on <= ?4)
    AND (?5 IS NULL OR billed_on >= ?5) AND (?6 IS NULL OR billed_on <= ?6)
    AND (?7 IS NULL OR (closed_on IS NULL) = ?7)
    AND (?8 IS NULL OR id IN (SELECT value FROM json_each(?8)))";

fn read_found(
    connection: &Connection,
    filter: &InvoiceFilter,
    page: usize,
) -> Result<InvoicePage, rusqlite::Error> {
    let text = |day: Option<Date>| day.map_or(Value::Null, |day| Value::Text(day.to_string()));
    let limit = i64::try_from(INVOICES_PER_PAGE).unwrap_or(i64::MAX);
    let values = [
        filter
            .vendor
            .map_or(Value::Null, |vendor| Value::Integer(vendor.0)),
        Value::Text(number_key(&filter.number)),
        text(filter.shipped.from),
        text(filter.shipped.to),
        text(filter.billed.from),
        text(filter.billed.to),
        filter
            .open
            .map_or(Value::Null, |open| Value::Integer(open.into())),
        filter.found.as_ref().map_or(Value::Null, |found| {
            let ids: Vec<String> = found.iter().map(|id| id.0.to_string()).collect();
            Value::Text(format!("[{}]", ids.join(",")))
        }),
        Value::Integer(limit),
        Value::Integer(
            i64::try_from(page)
                .unwrap_or(i64::MAX)
                .saturating_mul(limit),
        ),
    ];
    let total: i64 = connection.query_row(
        &format!("SELECT count(*) FROM invoices WHERE {FILTERED}"),
        params_from_iter(values.iter().take(8)),
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM invoices WHERE {FILTERED} ORDER BY {ORDER} LIMIT ?9 OFFSET ?10"
    ))?;
    let invoices = statement
        .query_map(params_from_iter(values.iter()), read_invoice_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(InvoicePage {
        invoices,
        total: usize::try_from(total).unwrap_or(0),
    })
}

/// The funds offered for a shipping cost: in an active, unlocked budget and usable by
/// `staff`, or `kept` (item 1).
fn read_fund_choices(
    connection: &Connection,
    staff: StaffId,
    kept: Option<FundId>,
) -> Result<Vec<FundChoice>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT f.id, f.code, f.name, b.description, b.active AND NOT b.locked
         FROM funds f JOIN budgets b ON b.id = f.budget_id
         ORDER BY b.active DESC, b.first_day DESC, b.id, f.code_key",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(FundChoice {
                id: FundId(row.get(0)?),
                code: row.get(1)?,
                name: row.get(2)?,
                budget: row.get(3)?,
                active: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut offered = Vec::new();
    for fund in rows {
        if kept == Some(fund.id)
            || (fund.active
                && crate::funds::may_charge_invoice(connection, fund.id, staff)? == Some(true))
        {
            offered.push(fund);
        }
    }
    Ok(offered)
}

fn unavailable(error: &impl std::fmt::Display) -> InvoicesError {
    InvoicesError::Unavailable(error.to_string())
}

impl Invoices for ElzevirStore {
    fn invoice(&self, id: InvoiceId) -> Result<Option<StoredInvoice>, InvoicesError> {
        self.readers()
            .read(|connection| read_invoice(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn vendor_invoices(&self, vendor: VendorId) -> Result<Vec<StoredInvoice>, InvoicesError> {
        self.readers()
            .read(|connection| read_vendor_invoices(connection, vendor))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn same_number(
        &self,
        vendor: VendorId,
        number: &str,
        except: Option<InvoiceId>,
    ) -> Result<Vec<StoredInvoice>, InvoicesError> {
        self.readers()
            .read(|connection| read_same_number(connection, vendor, number, except))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn invoice_lines(
        &self,
        invoice: InvoiceId,
    ) -> Result<Vec<elzevir_app::order_receipts::InvoiceLine>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::invoice_lines(connection, invoice))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn awaiting_lines(
        &self,
        vendor: VendorId,
    ) -> Result<Vec<elzevir_app::order_receipts::AwaitingLine>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::awaiting_lines(connection, vendor))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn items_on_order(
        &self,
        line: elzevir_app::order_lines::LineId,
    ) -> Result<Vec<elzevir_app::order_receipts::OrderedItem>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::ordered_items(connection, line))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn received_items(
        &self,
        invoice: InvoiceId,
    ) -> Result<Vec<elzevir_app::order_receipts::ReceivedItem>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::received_items(connection, invoice))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn line_suggestion(
        &self,
        line: elzevir_app::order_lines::LineId,
    ) -> Result<Option<elzevir_app::order_receipts::LineSuggestion>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::line_suggestion(connection, line))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn receipt_counts(
        &self,
        invoices: &[InvoiceId],
    ) -> Result<BTreeMap<InvoiceId, elzevir_app::order_receipts::ReceiptCount>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_lines::receipt_counts(connection, invoices))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn adjustments(&self, invoice: InvoiceId) -> Result<Vec<StoredAdjustment>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_adjustments::read_adjustments(connection, invoice))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn budget_invoices(&self, budget: BudgetId) -> Result<Vec<FundInvoiceCost>, InvoicesError> {
        self.readers()
            .read(|connection| crate::invoice_costs::budget_invoices(connection, budget))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn adjustment_reasons(&self) -> Result<Vec<AdjustmentReason>, InvoicesError> {
        self.readers()
            .read(crate::invoice_adjustments::read_reasons)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn find_invoices(
        &self,
        filter: &InvoiceFilter,
        page: usize,
    ) -> Result<InvoicePage, InvoicesError> {
        self.readers()
            .read(|connection| read_found(connection, filter, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn invoice_counts(&self) -> Result<BTreeMap<VendorId, usize>, InvoicesError> {
        self.readers()
            .read(|connection| {
                let mut statement = connection
                    .prepare("SELECT vendor_id, count(*) FROM invoices GROUP BY vendor_id")?;
                statement
                    .query_map([], |row| {
                        let count: i64 = row.get(1)?;
                        Ok((VendorId(row.get(0)?), usize::try_from(count).unwrap_or(0)))
                    })?
                    .collect::<rusqlite::Result<BTreeMap<_, _>>>()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn fund_choices(
        &self,
        staff: StaffId,
        kept: Option<FundId>,
    ) -> Result<Vec<FundChoice>, InvoicesError> {
        self.readers()
            .read(|connection| read_fund_choices(connection, staff, kept))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_invoices(
        &self,
        actor: StaffId,
        command: InvoiceCommand,
    ) -> Result<InvoiceOutput, InvoicesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Invoices(command))
            .map_err(|error| match error {
                SubmitError::Busy => InvoicesError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Invoices(output)) => Ok(output),
            Ok(_) => Err(InvoicesError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Invoices(refusal))) => {
                Err(InvoicesError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
