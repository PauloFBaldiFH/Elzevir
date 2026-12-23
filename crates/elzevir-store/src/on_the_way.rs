// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of a title that were ordered and did not come yet, as the OPAC counts them
//! (docs/specs/acquisitions/orders.md, item 24a). They are read from the order lines each
//! time: no record keeps that it is on order.

use std::collections::BTreeMap;

use elzevir_app::order_line_items::ON_ORDER;
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, params};

use crate::StoreError;

/// The copies each line still waits for (`copies`), of the lines sent to a vendor. The Items
/// made on ordering are left out, since the OPAC lists them as on order; so are the lines
/// that pay for a subscription, whose issues the serials work counts. `?1` is their status.
///
/// Koha: `Koha::Acquisition::Orders::filter_by_active`.
const WAITING: &str = "
    SELECT l.instance_id AS record,
           l.quantity - l.received - (
               SELECT count(*) FROM order_line_items li JOIN items it ON it.id = li.item_id
               WHERE li.line_id = l.id AND it.not_for_loan = ?1) AS copies
    FROM order_lines l JOIN baskets b ON b.id = l.basket_id
    WHERE (l.status IN ('ordered', 'partial') OR (l.status = 'new' AND b.standing = 1))
      AND NOT EXISTS (SELECT 1 FROM order_line_subscriptions s WHERE s.line_id = l.id)";

/// How many copies of each of `records` are on the way, while the library shows them.
pub(crate) fn shown(
    connection: &Connection,
    records: &[InstanceId],
) -> rusqlite::Result<BTreeMap<InstanceId, u64>> {
    let mut found = BTreeMap::new();
    let on: bool = connection.query_row(
        "SELECT opac_on_order FROM catalog_settings WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    if !on {
        return Ok(found);
    }
    let mut count = connection.prepare_cached(&format!(
        "SELECT coalesce(sum(copies), 0) FROM ({WAITING} AND l.instance_id = ?2) WHERE copies > 0"
    ))?;
    for &record in records {
        let copies: i64 = count.query_row(params![ON_ORDER, record.0], |row| row.get(0))?;
        if let Ok(copies @ 1..) = u64::try_from(copies) {
            found.insert(record, copies);
        }
    }
    Ok(found)
}

/// How many titles of the OPAC have copies on the way.
pub(crate) fn titles(connection: &Connection) -> rusqlite::Result<u64> {
    let titles: i64 = connection.query_row(
        &format!(
            "SELECT count(DISTINCT record) FROM ({WAITING})
             WHERE copies > 0 AND record IS NOT NULL
               AND record NOT IN (SELECT id FROM opac_hidden_instances)"
        ),
        [ON_ORDER],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(titles).unwrap_or(0))
}

/// Adds the choice of showing them, off as in Koha.
pub(crate) fn add_choice(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'opac_on_order')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN opac_on_order INTEGER NOT NULL DEFAULT 0
                 CHECK (opac_on_order IN (0, 1));",
        )?;
    }
    Ok(())
}
