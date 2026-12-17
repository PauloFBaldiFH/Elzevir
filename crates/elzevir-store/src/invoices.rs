// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors' invoices on SQLite (docs/specs/acquisitions/receiving.md, items 1 to 5).
//!
//! The rules of one invoice are checked by
//! [`elzevir_domain::acquisitions::invoice::InvoiceDraft::checked`] and
//! [`InvoiceState`]; the vendor, the shipping fund and the version read are checked here, in
//! the command's transaction.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices,
    InvoicesError, StoredInvoice,
};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{Invoice, InvoiceState, number_key};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<InvoiceChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Invoices(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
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
        InvoiceCommand::Delete { id, row_version } => {
            current(connection, *id, *row_version)?;
            connection
                .execute("DELETE FROM invoices WHERE id = ?1", [id.0])
                .map_err(storage)?;
            InvoiceOutput::Deleted(*id)
        }
    };
    Ok(WriteOutput::Invoices(output))
}

/// What a change reads of a stored invoice.
struct Current {
    shipping_fund: Option<FundId>,
    state: InvoiceState,
}

/// Refuses an unknown invoice, or one changed since `row_version` was read.
fn current(connection: &Connection, id: InvoiceId, row_version: i64) -> Checked<Current> {
    let found = connection
        .query_row(
            "SELECT shipping_fund_id, closed_on, row_version FROM invoices WHERE id = ?1",
            [id.0],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?.map(FundId),
                    day(row, 1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((shipping_fund, closed_on, stored_version)) = found else {
        return Err(refused(InvoiceChangeRefusal::Unknown(id)));
    };
    if stored_version != row_version {
        return Err(refused(InvoiceChangeRefusal::Stale));
    }
    Ok(Current {
        shipping_fund,
        state: InvoiceState::of(closed_on),
    })
}

/// The invoice of `header`, checked with its shipping fund, which a new one must be in an
/// active budget that is not locked and one `actor` may use; the fund the invoice already
/// names stays (item 1). The command line, without an actor, needs only an open budget.
fn checked(
    connection: &Connection,
    actor: Option<i64>,
    header: &InvoiceHeader,
    named: Option<FundId>,
) -> Checked<Invoice> {
    let invoice = header.invoice.clone().checked().map_err(refused)?;
    let Some(fund) = header.shipping_fund else {
        return Ok(invoice);
    };
    if named == Some(fund) {
        return Ok(invoice);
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
    Ok(invoice)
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
            "INSERT INTO invoices (vendor_id, number, number_key, shipped_on, billed_on,
                 shipping, shipping_fund_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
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

/// How many invoices charge their shipping cost to fund `fund`, for the refusal to delete
/// it (item 5).
pub(crate) fn count_for_fund(
    connection: &Connection,
    fund: FundId,
) -> Result<usize, rusqlite::Error> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM invoices WHERE shipping_fund_id = ?1",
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
