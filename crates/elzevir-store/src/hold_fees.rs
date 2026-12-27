// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of holds, charged to the patron's account
//! (docs/specs/circulation/hold-fees.md).

use elzevir_data::RuleKind;
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::hold::{HoldItem, HoldTarget};
use elzevir_domain::hold_fee::{
    HoldFeeDue, HoldFeeMoment, HoldFees, TitleQueue, fee_due, rule_fee,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{Fee, add_fee};
use crate::course_rules::current_policy;
use crate::holds::{NewHold, hold_patron};

/// What a hold of the patron on the title would cost now.
pub(crate) fn preview(
    connection: &Connection,
    patron: PatronId,
    instance: InstanceId,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<HoldFees>> {
    let ways = (policy.hold_fee_mode().value, policy.title_hold_fee().value);
    let who = (patron, HoldPlacer::Patron);
    let queue = title_queue(connection, patron, instance.0)?;
    crate::holds::with_facts(connection, who, instance, (today, policy), |facts| {
        elzevir_domain::hold_fee::hold_fees(facts, ways, queue)
    })
    .map(Option::flatten)
}

/// Whether an Item of the title is not on loan, and whether somebody besides `patron` has a
/// hold on it.
///
/// Koha: `Koha::Hold::_should_charge_not_always_mode`.
pub(crate) fn title_queue(
    connection: &Connection,
    patron: PatronId,
    instance: i64,
) -> rusqlite::Result<TitleQueue> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM items i
                         WHERE i.instance_id = ?1
                           AND NOT EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)),
                EXISTS (SELECT 1 FROM holds h WHERE h.instance_id = ?1 AND h.patron_id <> ?2)",
        params![instance, patron.0],
        |row| {
            Ok(TitleQueue {
                not_on_loan: row.get(0)?,
                others_wait: row.get(1)?,
            })
        },
    )
}

/// The fee `amount` of the hold just placed, charged when that is the moment, or what the patron
/// will pay at the checkout. `home` is the patron's own branch.
///
/// Koha: `C4::Reserves::AddReserve` (`should_charge('placement')`).
pub(crate) fn at_placement(
    connection: &Connection,
    hold: &NewHold<'_>,
    (amount, home): (Money, BranchId),
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<(HoldFeeDue, Money)>> {
    let queue = title_queue(connection, hold.patron, hold.instance.0)?;
    let Some(due) = fee_due(policy.hold_fee_mode().value, queue) else {
        return Ok(None);
    };
    if due == HoldFeeDue::Now {
        charge(connection, hold, (amount, home))?;
    }
    Ok(Some((due, amount)))
}

/// Writes the fee `amount` of `hold` in the patron's account.
pub(crate) fn charge(
    connection: &Connection,
    hold: &NewHold<'_>,
    (amount, home): (Money, BranchId),
) -> rusqlite::Result<()> {
    let item = match hold.target {
        HoldTarget::Item(item) => Some(item.0),
        HoldTarget::Record => None,
    };
    let fee = Fee {
        patron: hold.patron,
        kind: DebitType::Reserve,
        amount,
        item,
        branch: Some(home),
        note: title_of(connection, hold.instance.0)?,
    };
    add_fee(connection, &fee, &hold.at.to_string())?;
    Ok(())
}

/// Charges the fee of the hold that this checkout answered, when the library charges it
/// then: the fee of the Item lent.
///
/// Koha: `Koha::Hold::fill` (`should_charge('collection')`).
pub(crate) fn at_checkout(
    connection: &Connection,
    rules: &[CirculationRule],
    (patron, item): (PatronId, &HoldItem),
    policy: &CirculationPolicy,
    (branch, today, at): (BranchId, Date, &str),
) -> rusqlite::Result<Option<Money>> {
    if policy.hold_fee_mode().value != HoldFeeMoment::Collected {
        return Ok(None);
    }
    let Some(holder) = hold_patron(connection, patron, (today, policy))? else {
        return Ok(None);
    };
    let Some(amount) = rule_fee(rules, RuleKind::HoldFee, &holder, item) else {
        return Ok(None);
    };
    let fee = Fee {
        patron,
        kind: DebitType::Reserve,
        amount,
        item: Some(item.id.0),
        branch: Some(branch),
        note: None,
    };
    add_fee(connection, &fee, at)?;
    Ok(Some(amount))
}

/// Charges the patron of a hold that waited past its last day, before the hold ends.
///
/// Koha: `Koha::Hold::cancel` with `charge_cancel_fee`, which
/// `C4::Reserves::CancelExpiredReserves` gives for a waiting hold.
pub(crate) fn of_expired(
    connection: &Connection,
    (rules, policy): (&[CirculationRule], &CirculationPolicy),
    hold: i64,
    (today, at): (Date, &str),
) -> rusqlite::Result<()> {
    let waiting = connection
        .query_row(
            "SELECT h.patron_id, h.item_id, i.policy_id, h.pickup_id, i.home_branch,
                    i.holding_branch
             FROM holds h JOIN items i ON i.id = h.item_id
             WHERE h.id = ?1 AND h.found = 'W'",
            [hold],
            |row| {
                Ok((
                    PatronId(row.get(0)?),
                    HoldItem {
                        id: ItemId(row.get(1)?),
                        home: BranchId(row.get(4)?),
                        holding: BranchId(row.get(5)?),
                        policy: current_policy(
                            connection,
                            ItemId(row.get(1)?),
                            PolicyId(row.get(2)?),
                            today,
                        )?,
                    },
                    BranchId(row.get(3)?),
                ))
            },
        )
        .optional()?;
    let Some((patron, item, branch)) = waiting else {
        return Ok(());
    };
    let Some(holder) = hold_patron(connection, patron, (today, policy))? else {
        return Ok(());
    };
    let Some(amount) = rule_fee(rules, RuleKind::ExpireReservesCharge, &holder, &item) else {
        return Ok(());
    };
    let fee = Fee {
        patron,
        kind: DebitType::ReserveExpired,
        amount,
        item: Some(item.id.0),
        branch: Some(branch),
        note: None,
    };
    add_fee(connection, &fee, at).map(drop)
}

/// The title of the Instance, to say what a fee with no Item is for.
fn title_of(connection: &Connection, instance: i64) -> rusqlite::Result<Option<String>> {
    connection.query_row(
        "SELECT title FROM instances WHERE id = ?1",
        [instance],
        |row| row.get(0),
    )
}
