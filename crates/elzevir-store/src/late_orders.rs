// SPDX-License-Identifier: GPL-3.0-or-later
//! Late order lines and their claims on SQLite (docs/specs/acquisitions/late-orders.md,
//! items 1, 6, 9, 13 and 14). The store reads every line that can be claimed; the pure rule
//! of `elzevir_domain::acquisitions::late_order` picks the late ones. Changing a line's
//! expected date lives here rather than with the other line changes, as the one change a
//! closed basket's line takes from the late list.

use std::collections::BTreeMap;

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::late_orders::{
    ClaimRecorded, DeliveryChange, LateOrderCommand, LateOrderOutput, LateOrderRefusal, LateOrders,
    LateOrdersError, LineDetails, OrderClaim, WaitingLine,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::late_order::LineWait;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::baskets::{Manager, closed_day, day};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LateOrderRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::LateOrders(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The columns the late rule and the list read of a line, joined to its basket, vendor and
/// record; a line can be claimed when its basket is closed, it is ordered or partly
/// received, and copies are still to come (item 9).
const WAITING: &str = "SELECT l.id, l.basket_id, b.name, b.vendor_id, v.name, i.title,
        b.closed_on, l.status, l.quantity, l.received, l.delivery_on, p.delivery_days,
        l.row_version,
        (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
         WHERE c.work_id = i.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
        i.publisher, i.date,
        (SELECT value FROM instance_identifiers
         WHERE instance_id = i.id AND kind = ?1 ORDER BY position LIMIT 1),
        b.created_on, br.name, bu.description, f.name, l.note, l.vendor_note, l.retail,
        l.list_price, l.currency
     FROM order_lines l
     JOIN baskets b ON b.id = l.basket_id
     JOIN vendors v ON v.id = b.vendor_id
     JOIN funds f ON f.id = l.fund_id
     JOIN budgets bu ON bu.id = f.budget_id
     LEFT JOIN branches br ON br.id = b.managing_branch_id
     LEFT JOIN vendor_purchasing p ON p.vendor_id = v.id
     LEFT JOIN instances i ON i.id = l.instance_id
     WHERE b.closed_on IS NOT NULL AND l.status IN ('ordered', 'partial')
       AND l.received < l.quantity";

pub(crate) fn conversion(at: usize, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        at,
        Type::Text,
        format!("unknown line status {text}").into(),
    )
}

/// A stored price; the table's checks keep it in range.
fn amount(row: &Row<'_>, at: usize) -> Result<Amount, rusqlite::Error> {
    Amount::from_millionths(row.get(at)?).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(at, Type::Integer, "a price out of range".into())
    })
}

fn waiting_line(row: &Row<'_>) -> Result<WaitingLine, rusqlite::Error> {
    let status: String = row.get(7)?;
    Ok(WaitingLine {
        line: LineId(row.get(0)?),
        row_version: row.get(12)?,
        basket: BasketId(row.get(1)?),
        basket_name: row.get(2)?,
        vendor: VendorId(row.get(3)?),
        vendor_name: row.get(4)?,
        title: row.get(5)?,
        wait: LineWait {
            closed_on: closed_day(row, 6)?,
            status: LineStatus::from_name(&status).ok_or_else(|| conversion(7, &status))?,
            quantity: row.get(8)?,
            received: row.get(9)?,
            delivery_on: closed_day(row, 10)?,
            delivery_days: row.get(11)?,
        },
        claims: Vec::new(),
        details: LineDetails {
            author: row.get(13)?,
            publisher: row.get(14)?,
            published: row.get(15)?,
            isbn: row.get(16)?,
            basket_created_on: day(row, 17)?,
            branch: row.get(18)?,
            budget: row.get(19)?,
            fund: row.get(20)?,
            note: row.get(21)?,
            vendor_note: row.get(22)?,
            retail: amount(row, 23)?,
            list_price: amount(row, 24)?,
            currency: row.get(25)?,
        },
    })
}

/// Every line that can be claimed, by number, with the days of its claims (item 9).
pub(crate) fn waiting(connection: &Connection) -> Result<Vec<WaitingLine>, rusqlite::Error> {
    let mut claims: BTreeMap<i64, Vec<Date>> = BTreeMap::new();
    let mut statement =
        connection.prepare("SELECT line_id, claimed_on FROM order_line_claims ORDER BY id")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, day(row, 1)?)))?;
    for row in rows {
        let (line, claimed_on) = row?;
        claims.entry(line).or_default().push(claimed_on);
    }
    let mut statement = connection.prepare(&format!("{WAITING} ORDER BY l.id"))?;
    statement
        .query_map([i64::from(IdentifierKind::Isbn.code())], waiting_line)?
        .map(|line| {
            let mut line = line?;
            line.claims = claims.remove(&line.line.0).unwrap_or_default();
            line.claims.sort();
            Ok(line)
        })
        .collect()
}

/// The line `id` as the claim reads it: its vendor and whether it can still be claimed.
fn line_state(connection: &Connection, id: LineId) -> Checked<Option<(VendorId, bool)>> {
    connection
        .query_row(
            "SELECT b.vendor_id, b.closed_on IS NOT NULL AND l.status IN ('ordered', 'partial')
                 AND l.received < l.quantity
             FROM order_lines l JOIN baskets b ON b.id = l.basket_id WHERE l.id = ?1",
            [id.0],
            |row| Ok((VendorId(row.get(0)?), row.get(1)?)),
        )
        .optional()
        .map_err(storage)
}

/// Records a claim (items 10, 13 and 14): every line must be the vendor's, and each that
/// can still be claimed gets one claim dated `today`; the others are named and left.
///
/// Koha: `Koha::Acquisition::Order::claim`
fn claim(connection: &Connection, claim: OrderClaim) -> Checked<ClaimRecorded> {
    let claim = claim.checked().map_err(refused)?;
    let vendor_exists: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM vendors WHERE id = ?1)",
            [claim.vendor.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !vendor_exists {
        return Err(refused(LateOrderRefusal::UnknownVendor));
    }
    let mut states = Vec::with_capacity(claim.lines.len());
    for line in &claim.lines {
        let (vendor, claimable) =
            line_state(connection, *line)?.ok_or(refused(LateOrderRefusal::UnknownLine(*line)))?;
        if vendor != claim.vendor {
            return Err(refused(LateOrderRefusal::OtherVendor(*line)));
        }
        states.push((*line, claimable));
    }
    let mut recorded = ClaimRecorded::default();
    for (line, claimable) in states {
        if claimable {
            connection
                .execute(
                    "INSERT INTO order_line_claims (line_id, claimed_on) VALUES (?1, ?2)",
                    params![line.0, claim.today.to_string()],
                )
                .map_err(storage)?;
            recorded.claimed.push(line);
        } else {
            recorded.kept.push(line);
        }
    }
    Ok(recorded)
}

/// Saves a waiting line's expected date, or clears it (item 6): the line must be the one
/// read, still waiting for copies, and in a basket the staff member may manage.
///
/// Koha: `acqui/moddeliverydate.pl`
fn change_delivery(
    connection: &Connection,
    manager: Option<&Manager>,
    change: DeliveryChange,
) -> Checked<LateOrderOutput> {
    let line = change.line;
    let found = connection
        .query_row(
            "SELECT l.row_version, l.basket_id, b.creator_id,
                 b.closed_on IS NOT NULL AND l.status IN ('ordered', 'partial')
                 AND l.received < l.quantity
             FROM order_lines l JOIN baskets b ON b.id = l.basket_id WHERE l.id = ?1",
            [line.0],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    BasketId(row.get(1)?),
                    row.get::<_, Option<i64>>(2)?.map(StaffId),
                    row.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((row_version, basket, creator, waiting)) = found else {
        return Err(refused(LateOrderRefusal::UnknownLine(line)));
    };
    if row_version != change.row_version {
        return Err(refused(LateOrderRefusal::Stale(line)));
    }
    if !waiting {
        return Err(refused(LateOrderRefusal::NotWaiting(line)));
    }
    if let Some(manager) = manager
        && !manager.manages(connection, basket, creator)?
    {
        return Err(refused(LateOrderRefusal::NotYours(line)));
    }
    connection
        .execute(
            "UPDATE order_lines SET delivery_on = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![line.0, change.delivery_on.map(|day| day.to_string())],
        )
        .map_err(storage)?;
    Ok(LateOrderOutput::DeliveryChanged {
        line,
        row_version: row_version + 1,
    })
}

/// Applies a late order command in the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &LateOrderCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match command {
        LateOrderCommand::Claim(order_claim) => {
            let recorded = claim(tx.connection(), order_claim.clone())?;
            Ok(WriteOutput::LateOrders(LateOrderOutput::Claimed(recorded)))
        }
        LateOrderCommand::ChangeDelivery(change) => {
            let connection = tx.connection();
            let manager = Manager::read(connection, tx.actor())?;
            let output = change_delivery(connection, manager.as_ref(), *change)?;
            Ok(WriteOutput::LateOrders(output))
        }
        LateOrderCommand::MigrateKoha(lines) => Ok(WriteOutput::LateOrders(
            crate::koha_order_claims::migrate(tx.connection(), lines)?,
        )),
    }
}

fn unavailable(error: &impl std::fmt::Display) -> LateOrdersError {
    LateOrdersError::Unavailable(error.to_string())
}

impl LateOrders for ElzevirStore {
    fn waiting_lines(&self) -> Result<Vec<WaitingLine>, LateOrdersError> {
        self.readers()
            .read(waiting)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn claims_of(&self, line: LineId) -> Result<Vec<Date>, LateOrdersError> {
        self.readers()
            .read(|connection| {
                let mut statement = connection.prepare(
                    "SELECT claimed_on FROM order_line_claims WHERE line_id = ?1
                     ORDER BY claimed_on, id",
                )?;
                statement
                    .query_map([line.0], |row| day(row, 0))?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn claim_text(&self) -> Result<Option<NoticeText>, LateOrdersError> {
        self.readers()
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT subject, body FROM notice_texts WHERE kind = ?1",
                        [NoticeTextKind::OrderClaim.as_str()],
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

    fn change_late_orders(
        &self,
        actor: StaffId,
        command: LateOrderCommand,
    ) -> Result<LateOrderOutput, LateOrdersError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::LateOrders(command))
            .map_err(|error| match error {
                SubmitError::Busy => LateOrdersError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::LateOrders(output)) => Ok(output),
            Ok(_) => Err(LateOrdersError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::LateOrders(refusal))) => {
                Err(LateOrdersError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
