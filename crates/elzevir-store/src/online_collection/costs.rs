// SPDX-License-Identifier: GPL-3.0-or-later
//! What was paid for each package, and how much it was used, on `SQLite`
//! (docs/specs/acquisitions/electronic-resources.md, section 10).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::invoices::InvoiceId;
use elzevir_app::online_collection::costs::{
    COSTED, CostCommand, CostRefusal, CostedTitles, LeftOver, MAX_PAYMENTS, PackageCost,
    PackageUse, Payment, PaymentId,
};
use elzevir_app::online_collection::packages::{Package, PackageId};
use elzevir_app::order_receipts::{invoice_extra, invoice_line_totals};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::cost_per_use::PaidMonths;
use elzevir_domain::acquisitions::counter::{Metric, Month};
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::usage::{kept_month, month};
use super::{Failed, count, count_at, packages, refused, storage, word};
use crate::WriteTx;
use crate::cached::CachedStatements as _;

/// Applies one command inside the writer's transaction (item 58).
pub(super) fn apply(tx: &WriteTx<'_>, command: &CostCommand) -> Result<PackageId, Failed> {
    let connection = tx.connection();
    may_see_invoices(tx)?;
    let package = packages::one(connection, command.package())
        .map_err(storage)?
        .ok_or_else(|| refused(CostRefusal::UnknownPackage))?;
    match command {
        CostCommand::Add {
            invoice,
            number,
            amount,
            months,
            rounding,
            ..
        } => {
            is_free(connection, &package, *invoice, number)?;
            if months.count().is_none() {
                return Err(refused(CostRefusal::BadMonths));
            }
            let amount = taken(connection, *invoice, *amount, *rounding)?;
            connection
                .execute_cached(
                    "INSERT INTO online_package_payments
                         (package_id, invoice_id, amount, first_month, last_month)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        package.id.0,
                        invoice.0,
                        amount.millionths(),
                        kept_month(months.from),
                        kept_month(months.to)
                    ],
                )
                .map_err(storage)?;
        }
        CostCommand::Remove {
            payment, number, ..
        } => {
            let gone = connection
                .execute_cached(
                    "DELETE FROM online_package_payments
                     WHERE id = ?1 AND package_id = ?2
                       AND invoice_id IN (SELECT id FROM invoices WHERE number = ?3)",
                    params![payment.0, package.id.0, number],
                )
                .map_err(storage)?;
            if gone == 0 {
                return Err(refused(CostRefusal::UnknownPayment));
            }
        }
    }
    Ok(package.id)
}

/// Refuses who may not see invoices, whose amounts these are. The command line has no
/// account, and may.
fn may_see_invoices(tx: &WriteTx<'_>) -> Result<(), Failed> {
    let Some(actor) = tx.actor() else {
        return Ok(());
    };
    let may = tx
        .connection()
        .prepare_cached("SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2")
        .and_then(|mut held| held.exists((actor, Permission::Invoices.as_str())))
        .map_err(storage)?;
    if may {
        Ok(())
    } else {
        Err(refused(CostRefusal::InvoicesDenied))
    }
}

/// Refuses an invoice that is not there, or is not the one the person read; one of another
/// vendor than the package's; and one that pays for it already.
fn is_free(
    connection: &Connection,
    package: &Package,
    invoice: InvoiceId,
    number: &str,
) -> Result<(), Failed> {
    let kept: Option<(String, i64)> = connection
        .query_row_cached(
            "SELECT number, vendor_id FROM invoices WHERE id = ?1",
            [invoice.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((_, vendor)) = kept.filter(|(kept, _)| kept == number) else {
        return Err(refused(CostRefusal::UnknownInvoice));
    };
    if package.details.vendor.map(|vendor| vendor.0) != Some(vendor) {
        return Err(refused(CostRefusal::OtherVendor));
    }
    let payments = payments(connection, package.id).map_err(storage)?;
    if payments.iter().any(|one| one.invoice == invoice) {
        return Err(refused(CostRefusal::Twice));
    }
    if u64::try_from(payments.len()).unwrap_or(u64::MAX) >= MAX_PAYMENTS {
        return Err(refused(CostRefusal::TooMany));
    }
    Ok(())
}

/// What the package takes of the invoice: `asked`, or all that no package has of it.
fn taken(
    connection: &Connection,
    invoice: InvoiceId,
    asked: Option<Amount>,
    rounding: PriceRounding,
) -> Result<Amount, Failed> {
    let left = total(connection, invoice, rounding).map_err(storage)?
        - Balance::from_millionths(i128::from(
            connection
                .query_row_cached(
                    "SELECT coalesce(sum(amount), 0) FROM online_package_payments
                     WHERE invoice_id = ?1",
                    [invoice.0],
                    |row| row.get::<_, i64>(0),
                )
                .map_err(storage)?,
        ));
    let over = || refused(CostRefusal::OverInvoice(LeftOver(left.millionths().max(0))));
    let amount = match asked {
        Some(asked) => asked,
        None => i64::try_from(left.millionths())
            .ok()
            .and_then(|left| Amount::from_millionths(left).ok())
            .ok_or_else(over)?,
    };
    if amount == Amount::ZERO || Balance::from(amount) > left {
        return Err(over());
    }
    Ok(amount)
}

/// All that the invoice charges, with tax: its lines, its shipping cost, and its adjustments,
/// as its page says it (receiving.md, invoices item 9).
fn total(
    connection: &Connection,
    invoice: InvoiceId,
    rounding: PriceRounding,
) -> rusqlite::Result<Balance> {
    let shipping = connection.query_row_cached(
        "SELECT shipping FROM invoices WHERE id = ?1",
        [invoice.0],
        |row| amount(row, 0),
    )?;
    let lines = crate::invoice_lines::invoice_lines(connection, invoice)?;
    let adjustments = crate::invoice_adjustments::read_adjustments(connection, invoice)?;
    Ok(invoice_line_totals(&lines, rounding).all.tax_included
        + invoice_extra(shipping, &adjustments))
}

fn amount(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Amount>> {
    row.get::<_, Option<i64>>(at)?
        .map(|kept| {
            Amount::from_millionths(kept)
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(at, kept))
        })
        .transpose()
}

/// What pays for the package, the last months first.
fn payments(connection: &Connection, id: PackageId) -> rusqlite::Result<Vec<Payment>> {
    connection
        .prepare_cached(
            "SELECT p.id, p.invoice_id, i.number, p.amount, p.first_month, p.last_month
             FROM online_package_payments p JOIN invoices i ON i.id = p.invoice_id
             WHERE p.package_id = ?1
             ORDER BY p.last_month DESC, p.first_month DESC, p.id DESC",
        )?
        .query_map([id.0], |row| {
            Ok(Payment {
                id: PaymentId(row.get(0)?),
                invoice: InvoiceId(row.get(1)?),
                number: row.get(2)?,
                amount: amount(row, 3)?.unwrap_or(Amount::ZERO),
                months: PaidMonths {
                    from: month(row, 4)?,
                    to: month(row, 5)?,
                },
            })
        })?
        .collect()
}

/// What was paid for the package and how much it was used; `None` when there is none.
pub(super) fn cost(
    connection: &Connection,
    id: PackageId,
) -> rusqlite::Result<Option<PackageCost>> {
    let Some(package) = packages::one(connection, id)? else {
        return Ok(None);
    };
    let mut cost = PackageCost {
        payments: payments(connection, id)?,
        ..PackageCost::default()
    };
    let Some(platform) = package.details.platform else {
        cost.titles = CostedTitles::NoPlatform;
        return Ok(Some(cost));
    };
    let listed = count(
        connection,
        "SELECT EXISTS (SELECT 1 FROM online_titles WHERE package_id = ?1)",
        id.0,
    )?;
    let packages = count(
        connection,
        "SELECT count(*) FROM online_packages WHERE platform_id = ?1",
        platform.0,
    )?;
    cost.titles = match (listed, packages) {
        (0, 1) => CostedTitles::WholePlatform,
        (0, _) => CostedTitles::NoList,
        _ => CostedTitles::Listed,
    };
    if cost.titles == CostedTitles::NoList {
        return Ok(Some(cost));
    }
    cost.reported = reported(connection, platform.0)?;
    cost.uses = uses(
        connection,
        platform.0,
        (cost.titles == CostedTitles::Listed).then_some(id),
    )?;
    Ok(Some(cost))
}

/// The months there are of each report of the platform.
fn reported(
    connection: &Connection,
    platform: i64,
) -> rusqlite::Result<BTreeMap<String, BTreeSet<Month>>> {
    let mut reported: BTreeMap<String, BTreeSet<Month>> = BTreeMap::new();
    let mut statement = connection
        .prepare_cached("SELECT report, month FROM online_usage_months WHERE platform_id = ?1")?;
    let mut rows = statement.query([platform])?;
    while let Some(row) = rows.next()? {
        reported
            .entry(row.get(0)?)
            .or_default()
            .insert(month(row, 1)?);
    }
    Ok(reported)
}

/// How much the titles of the platform were used, or only those with a number of the list of
/// the package `listed`, those that left it too (item 57).
fn uses(
    connection: &Connection,
    platform: i64,
    listed: Option<PackageId>,
) -> rusqlite::Result<Vec<PackageUse>> {
    let [items, titles] = COSTED.map(Metric::name);
    connection
        .prepare_cached(
            "WITH numbers (number) AS MATERIALIZED (
                 SELECT print_number FROM online_titles
                 WHERE package_id = ?2 AND print_number <> ''
                 UNION
                 SELECT online_number FROM online_titles
                 WHERE package_id = ?2 AND online_number <> ''),
             counted (id) AS MATERIALIZED (
                 SELECT t.id FROM online_usage_titles t
                 WHERE t.platform_id = ?1
                   AND (?2 IS NULL
                        OR upper(replace(replace(t.online_issn, '-', ''), ' ', ''))
                           IN (SELECT number FROM numbers)
                        OR upper(replace(replace(t.print_issn, '-', ''), ' ', ''))
                           IN (SELECT number FROM numbers)
                        OR upper(replace(replace(t.isbn, '-', ''), ' ', ''))
                           IN (SELECT number FROM numbers)))
             SELECT m.report, u.metric, m.month, sum(u.uses)
             FROM online_usage_months m
             JOIN online_usage u ON u.load_id = m.load_id AND u.month = m.month
             WHERE m.platform_id = ?1 AND u.metric IN (?3, ?4)
               AND u.title_id IN (SELECT id FROM counted)
             GROUP BY m.report, u.metric, m.month",
        )?
        .query_map(
            params![platform, listed.map(|one| one.0), items, titles],
            |row| {
                Ok(PackageUse {
                    report: row.get(0)?,
                    metric: word(row, 1, Metric::named)?,
                    month: month(row, 2)?,
                    uses: count_at(row, 3)?,
                })
            },
        )?
        .collect()
}

/// How many packages the invoice pays for (item 59).
pub(crate) fn packages_paid_by(
    connection: &Connection,
    invoice: InvoiceId,
) -> rusqlite::Result<u32> {
    connection.query_row(
        "SELECT count(DISTINCT package_id) FROM online_package_payments WHERE invoice_id = ?1",
        [invoice.0],
        |row| row.get(0),
    )
}

/// Gives to the invoice `to` what `from`, merged into it, pays for (item 59).
pub(crate) fn move_payments(
    connection: &Connection,
    from: InvoiceId,
    to: InvoiceId,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE online_package_payments SET invoice_id = ?2 WHERE invoice_id = ?1",
        params![from.0, to.0],
    )?;
    Ok(())
}
