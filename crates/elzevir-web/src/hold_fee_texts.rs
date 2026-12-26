// SPDX-License-Identifier: GPL-3.0-or-later
//! What a hold costs, said before it is placed and after
//! (docs/specs/circulation/hold-fees.md, items 9 to 12).

use elzevir_app::loans::LoanDesk;
use elzevir_domain::catalog::{InstanceId, ItemId, Money};
use elzevir_domain::hold_fee::{HoldFeeDue, HoldFees};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::I18n;
use jiff::civil::Date;

use crate::circulation::money;

/// Who reads the text.
#[derive(Clone, Copy)]
pub(crate) enum Reader {
    /// The patron, in the OPAC.
    Patron,
    /// The staff, at the desk.
    Staff,
}

/// The fee of a hold on the title, before it is placed.
pub(crate) fn of_title(t: &I18n, reader: Reader, fees: Option<&HoldFees>) -> Option<String> {
    let fees = fees?;
    Some(before(t, reader, (fees.due, fees.title?)))
}

/// A fee and when it is paid, before the hold is placed.
pub(crate) fn before(t: &I18n, reader: Reader, (due, amount): (HoldFeeDue, Money)) -> String {
    let key = match (reader, due) {
        (Reader::Patron, HoldFeeDue::Now) => "opac-hold-fee-now",
        (Reader::Patron, HoldFeeDue::AtPickup) => "opac-hold-fee-at-pickup",
        (Reader::Staff, HoldFeeDue::Now) => "hold-fee-now",
        (Reader::Staff, HoldFeeDue::AtPickup) => "hold-fee-at-pickup",
    };
    t.get_with(key, "amount", &money(t, amount))
}

/// The label of an Item with the fee of its own hold.
pub(crate) fn with_fee(t: &I18n, label: String, item: ItemId, fees: Option<&HoldFees>) -> String {
    let fee = fees.and_then(|fees| fees.items.iter().find(|(id, _)| *id == item));
    match fee {
        Some((_, amount)) => {
            let fee = t.get_with("hold-fee-of-item", "amount", &money(t, *amount));
            format!("{label} · {fee}")
        }
        None => label,
    }
}

/// What the staff read of the fee after the hold was placed.
pub(crate) fn placed(t: &I18n, (due, amount): (HoldFeeDue, Money)) -> String {
    let key = match due {
        HoldFeeDue::Now => "hold-fee-charged",
        HoldFeeDue::AtPickup => "hold-fee-due-at-pickup",
    };
    t.get_with(key, "amount", &money(t, amount))
}

/// The fee of a hold on each title for the patron. A title whose fee cannot be read says
/// nothing here; the answer to the hold still does.
pub(crate) fn of_titles(
    t: &I18n,
    desk: &dyn LoanDesk,
    (reader, patron, today): (Reader, PatronId, Date),
    titles: &[InstanceId],
) -> Vec<Option<String>> {
    titles
        .iter()
        .map(|title| {
            let fees = desk.hold_fees(patron, *title, today).unwrap_or(None);
            of_title(t, reader, fees.as_ref())
        })
        .collect()
}
