// SPDX-License-Identifier: GPL-3.0-or-later
//! What the circulation policies say of their lost Items (docs/specs/circulation/lost-items.md,
//! item 4a).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::loss_charges::{LossCharge, LossChargeChange, checked};
use elzevir_domain::catalog::{Money, PolicyId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// What `policy` says; nothing when it has no row.
pub(crate) fn read(connection: &Connection, policy: PolicyId) -> rusqlite::Result<LossCharge> {
    Ok(connection
        .prepare_cached(
            "SELECT default_price_cents, fee_note FROM policy_loss_charges WHERE policy_id = ?1",
        )?
        .query_row([policy.0], |row| {
            Ok(LossCharge {
                default_price: row.get::<_, Option<i64>>(0)?.map(Money),
                fee_note: row.get(1)?,
            })
        })
        .optional()?
        .unwrap_or_default())
}

/// The price the Item's own policy gives. A course that lends the Item by another policy does
/// not change what it is worth (docs/specs/circulation/course-reserves.md, item 6).
pub(crate) fn price_of_item(connection: &Connection, item: i64) -> rusqlite::Result<Option<Money>> {
    let own = connection
        .prepare_cached("SELECT policy_id FROM items WHERE id = ?1")?
        .query_row([item], |row| row.get(0).map(PolicyId))?;
    Ok(read(connection, own)?.default_price)
}

/// What replacing the Item costs: its `own` price, or the one its policy gives when it has none
/// (docs/specs/circulation/lost-items.md, item 4a).
pub(crate) fn price(
    connection: &Connection,
    policy: PolicyId,
    own: Option<Money>,
) -> rusqlite::Result<Option<Money>> {
    match own.filter(|price| price.0 != 0) {
        Some(price) => Ok(Some(price)),
        None => Ok(read(connection, policy)?.default_price),
    }
}

/// Writes what `policy` says, or takes its row out when it says nothing.
pub(crate) fn write(
    connection: &Connection,
    policy: PolicyId,
    charge: &LossCharge,
) -> rusqlite::Result<()> {
    if charge.is_empty() {
        connection.execute(
            "DELETE FROM policy_loss_charges WHERE policy_id = ?1",
            [policy.0],
        )?;
        return Ok(());
    }
    connection.execute(
        "INSERT INTO policy_loss_charges (policy_id, default_price_cents, fee_note)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (policy_id) DO UPDATE SET default_price_cents = excluded.default_price_cents,
                                               fee_note = excluded.fee_note",
        params![
            policy.0,
            charge.default_price.map(|price| price.0),
            charge.fee_note
        ],
    )?;
    Ok(())
}

/// Applies `circ.set_loss_charge`.
pub(crate) fn set(
    connection: &Connection,
    change: &LossChargeChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal| CommandFailed::Rejected(WriteRefusal::Circulation(refusal));
    let values = checked(change).map_err(|refusal| refused(refusal.into()))?;
    let known: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM circulation_policies WHERE id = ?1)",
            [change.policy.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if !known {
        return Err(refused(CirculationRefusal::UnknownPolicy));
    }
    write(connection, change.policy, &values).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(CirculationOutput::LossChargeSet))
}
