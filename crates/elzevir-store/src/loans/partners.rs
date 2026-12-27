// SPDX-License-Identifier: GPL-3.0-or-later
//! What the checkout does with our book that goes to a partner library
//! (docs/specs/circulation/interlibrary-loan.md, items 42 and 43).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::loans::{CheckoutRefusal, MovementKind, checked_barcode};
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::checkout::{Alert, BranchesApart, CheckoutFacts, FamilyDebt, check_checkout};
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use rusqlite::{Connection, params};

use super::{
    Borrower, Confirmation, confirmed, find_item, held_for, holder, item_hold, leaves,
    past_the_rules, refused, return_first, storage,
};
use crate::CommandFailed;
use crate::circulation_rules::read_rules;

/// Our book, as it leaves the desk.
pub(crate) struct ToPartner<'a> {
    pub(crate) barcode: &'a str,
    pub(crate) desk: BranchId,
    pub(crate) at: &'a Zoned,
    pub(crate) agreed: Confirmation<'a>,
}

/// Takes the Item off its shelf by the rules any borrower goes by, and says which one it is
/// and what the desk is told of it.
/// What the rules ask of the person, the limits, the debts, the age and the enrolment, is not
/// asked of a library, and no fee is charged.
///
/// Koha: `C4::Circulation::CanBookBeIssued` and `AddIssue`, for a patron of the category
/// `ILLPartnerCode`; the oracle says that the Item answers it as it answers anybody.
pub(crate) fn send(
    connection: &Connection,
    asked: &ToPartner<'_>,
    policy: &CirculationPolicy,
) -> Result<(ItemId, Vec<Alert>), CommandFailed<WriteRefusal>> {
    let (desk, at) = (asked.desk, asked.at);
    let barcode =
        checked_barcode(asked.barcode).ok_or_else(|| refused(CheckoutRefusal::UnknownBarcode))?;
    let mut item = find_item(connection, barcode, at.date())
        .map_err(storage)?
        .ok_or_else(|| refused(CheckoutRefusal::UnknownBarcode))?;
    let who = Borrower {
        patron: None,
        on_site: false,
    };
    item.facts.on_loan = holder(connection, &item, who, (desk, at), policy).map_err(storage)?;
    let rules = read_rules(connection).map_err(storage)?;
    let (_, answered) =
        item_hold(connection, (&rules, at.date(), policy), &item).map_err(storage)?;
    let apart = match asked.agreed.actor {
        Some(actor) => crate::items_apart::limits(connection, actor)?,
        None => None,
    };
    let facts = CheckoutFacts {
        suspended: None,
        overdue: 0,
        expired_on: None,
        owed: Money(0),
        family: FamilyDebt::default(),
        item: item.facts,
        too_many: None,
        held_for_another: answered.map(held_for),
        title_on_loan: false,
        younger_than: None,
        previous_loan: None,
        parts: crate::catalog::item_parts(connection, ItemId(item.id))?,
        apart: apart.map(|origin| BranchesApart {
            desk,
            item: item.places().branch(policy.item_branch().value),
            patron: desk,
            origin,
        }),
    };
    let excepted = crate::policy_exceptions::at(connection, policy, Some(desk), None)
        .map_err(storage)?
        .checkout();
    let mut check = check_checkout(&facts, &excepted);
    past_the_rules(&mut check, None)?;
    let check = confirmed(connection, asked.agreed, check)?;
    return_first(
        connection,
        (barcode, None),
        (desk, at),
        item.facts.on_loan,
        policy,
    )?;
    // Koha: `AddIssue` ends the transfer of an Item it lends.
    connection
        .execute(
            "UPDATE transfers SET arrived_at = ?2 WHERE item_id = ?1 AND arrived_at IS NULL",
            params![item.id, at.to_string()],
        )
        .map_err(storage)?;
    let used = (MovementKind::Checkout, item.id, desk.0);
    let (exception, actor) = (asked.agreed.exception, asked.agreed.actor);
    crate::desk_exceptions::note(connection, exception, used, &at.to_string(), actor)
        .map_err(storage)?;
    leaves(connection, (item.id, item.facts.lost), (desk, at), policy).map_err(storage)?;
    Ok((ItemId(item.id), check.alerts))
}
