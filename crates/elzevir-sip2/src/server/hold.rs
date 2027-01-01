// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold made, cancelled or changed at the terminal (`15`)
//! (docs/specs/circulation/sip2.md, items 33 and 33a).
//!
//! Koha: `C4::SIP::Sip::MsgType::handle_hold`, `C4::SIP::ILS::add_hold`, `cancel_hold`,
//! `alter_hold` and `C4::SIP::ILS::Transaction::Hold`.

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::holds::{
    HoldCancellation, HoldCancellationRequest, HoldLevel, HoldPickupChange, HoldRefused,
    HoldRequest, PatronHold,
};
use elzevir_app::self_check::SelfCheckItem;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::{Found, HoldRefusal};
use elzevir_domain::policy::MoneyLimit;
use jiff::Zoned;
use jiff::civil::Date;

use super::circulation::{circulate, item_by};
use super::patron::{FoundPatron, find};
use super::{Session, Unavailable};
use crate::request::Hold;
use crate::response::{HeldItem, HoldResponse, Response};

/// Whether it was done, with what the screen says either way.
type Outcome = Result<Option<String>, Option<String>>;

/// `15`.
pub(crate) fn hold(
    session: &Session<'_>,
    asked: &Hold,
    now: &Zoned,
) -> Result<Response, Unavailable> {
    let mut response = HoldResponse {
        now: now.datetime(),
        available: false,
        patron_id: asked.patron.clone().unwrap_or_default(),
        hold: None,
        institution: session.terminal.institution.clone(),
        screen_message: None,
    };
    let refused = |mut response: HoldResponse, message: String| {
        response.screen_message = Some(message);
        Ok(Response::Hold(response))
    };
    let changes = asked.mode == "*";
    let Some(found) = find(session, asked.patron.as_deref(), now)? else {
        let message = if changes {
            format!("Invalid patron barcode: '{}'.", response.patron_id)
        } else {
            "Invalid patron barcode.".to_owned()
        };
        return refused(response, message);
    };
    // The barcode comes in `AB`, or in `AJ` when there is no `AB`.
    let barcode = (asked.item.as_deref())
        .filter(|item| !item.is_empty())
        .or(asked.title.as_deref());
    let Some(item) = item_by(session, barcode)? else {
        let message = if changes {
            "No such outstanding hold."
        } else {
            "No such item."
        };
        return refused(response, message.to_owned());
    };
    response.available = waits_for(&found, &item);
    let until = (asked.expires.as_deref()).and_then(day_wanted);
    // Whether the library, which chooses the pickup branch, chose another than the one asked.
    let mut moved = false;
    let outcome = match asked.mode.as_str() {
        "+" => {
            let (outcome, elsewhere) = place(session, asked, (&found, &item, until), now)?;
            moved = elsewhere;
            outcome
        }
        "-" => cancel(session, (&found, &item), now)?,
        "*" => change(session, asked, (&found, &item), now)?,
        _ => Err(Some(
            "System error. Please contact library staff.".to_owned(),
        )),
    };
    response.screen_message = match outcome {
        Ok(message) => {
            response
                .patron_id
                .clone_from(&found.patron.fields.cardnumber);
            response.hold = Some(HeldItem {
                expires: until.filter(|_| asked.mode == "+"),
                pickup: asked.pickup.clone().filter(|_| !moved),
                item_id: item.barcode,
                title: item.title,
            });
            message
        }
        Err(message) => message,
    };
    Ok(Response::Hold(response))
}

/// Whether `item` waits on the hold shelf, or travels there, for the patron.
///
/// Koha: `C4::SIP::ILS::Item::available`.
fn waits_for(found: &FoundPatron, item: &SelfCheckItem) -> bool {
    found
        .holds
        .iter()
        .any(|hold| hold.found.is_some() && hold.barcode.as_deref() == Some(item.barcode.as_str()))
}

/// The day of a date and time of the message.
fn day_wanted(sent: &str) -> Option<Date> {
    let digits = sent.get(..8)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Date::new(
        digits.get(..4)?.parse().ok()?,
        digits.get(4..6)?.parse().ok()?,
        digits.get(6..8)?.parse().ok()?,
    )
    .ok()
}

/// The branch `BS` names, or the one given when it names none.
fn pickup(
    session: &Session<'_>,
    asked: &Hold,
    otherwise: BranchId,
) -> Result<Option<BranchId>, Unavailable> {
    match asked.pickup.as_deref().map(str::trim) {
        None | Some("") => Ok(Some(otherwise)),
        Some(name) => session
            .desk
            .self_check
            .branch_named(name)
            .map_err(|_| Unavailable),
    }
}

/// `15+`: always on the title. The hold a debt over the limit would refuse to the patron on
/// the OPAC is placed, and the screen says what they owe. What the library decided for the
/// patron's own holds holds here too: a card out of date, who chooses the pickup branch and a
/// branch with the title on the shelf (item 33b).
fn place(
    session: &Session<'_>,
    asked: &Hold,
    (found, item, until): (&FoundPatron, &SelfCheckItem, Option<Date>),
    now: &Zoned,
) -> Result<(Outcome, bool), Unavailable> {
    let policy = (session.desk.policy)
        .circulation_policy()
        .map_err(|_| Unavailable)?;
    let warning = match policy.hold_debt_limit().value {
        MoneyLimit::Above(limit) if found.owed > limit => {
            Some("Excessive fees blocking placement of hold.".to_owned())
        }
        MoneyLimit::Above(_) | MoneyLimit::NoLimit => None,
    };
    let Some(pickup) = pickup(session, asked, found.patron.fields.branch)? else {
        return Ok((Err(Some("No such pickup location.".to_owned())), false));
    };
    let command = CirculationCommand::PlaceHoldAtTerminal(HoldRequest {
        patron: found.patron.id,
        barcode: item.barcode.clone(),
        level: HoldLevel::Record,
        pickup,
        from: None,
        until,
        note: None,
        at: now.clone(),
        send: None,
        by_patron: false,
        exception: None,
    });
    let outcome = match circulate(session, command)? {
        Ok(CirculationOutput::HoldPlaced(placed)) if placed.pickup != pickup => {
            let chosen = "The library chooses where this hold is picked up.";
            let said = warning.map_or_else(|| chosen.to_owned(), |owed| format!("{owed} {chosen}"));
            return Ok((Ok(Some(said)), true));
        }
        Ok(CirculationOutput::HoldPlaced(_)) => Ok(warning),
        // Koha has no words for these: it places the hold.
        Err(CirculationRefusal::Hold(HoldRefused::Rules(HoldRefusal::Expired))) => Err(Some(
            "Card out of date. Please see library staff.".to_owned(),
        )),
        Err(CirculationRefusal::Hold(HoldRefused::Rules(HoldRefusal::TitleAtPickup))) => Err(Some(
            "This title is on the shelf at that pickup location.".to_owned(),
        )),
        // Koha says nothing of a hold the rules refuse.
        Ok(_) | Err(_) => Err(warning),
    };
    Ok((outcome, false))
}

/// The patron's hold that `item` tells: the one on that very Item or waiting with it, else
/// the one on its title.
fn told_by<'a>(found: &'a FoundPatron, item: &SelfCheckItem) -> Option<&'a PatronHold> {
    let mut on_title = None;
    for hold in &found.holds {
        if hold.instance != item.instance {
            continue;
        }
        match hold.barcode.as_deref() {
            Some(barcode) if barcode == item.barcode => return Some(hold),
            Some(_) => {}
            None => on_title = on_title.or(Some(hold)),
        }
    }
    on_title
}

/// `15-`.
fn cancel(
    session: &Session<'_>,
    (found, item): (&FoundPatron, &SelfCheckItem),
    now: &Zoned,
) -> Result<Outcome, Unavailable> {
    let failed = || Err(Some("Error with transaction drop_hold: ".to_owned()));
    let Some(hold) = told_by(found, item) else {
        return Ok(failed());
    };
    let asks = (session.policy()?.terminal_asks_to_cancel().value).asks(hold.found);
    let command = if asks {
        CirculationCommand::RequestHoldCancellation(HoldCancellationRequest {
            at_terminal: true,
            patron: found.patron.id,
            hold: hold.id,
            at: now.clone(),
        })
    } else {
        CirculationCommand::CancelHold(HoldCancellation {
            patron: found.patron.id,
            hold: hold.id,
            at: now.clone(),
            by_patron: false,
            reason: None,
        })
    };
    Ok(match circulate(session, command)? {
        Ok(CirculationOutput::HoldCancellationRequested) => {
            Ok(Some("Hold Cancellation Requested.".to_owned()))
        }
        Ok(_) => Ok(Some("Hold Cancelled.".to_owned())),
        Err(_) => failed(),
    })
}

/// `15*`: another pickup branch, where the library lets patrons change it.
fn change(
    session: &Session<'_>,
    asked: &Hold,
    (found, item): (&FoundPatron, &SelfCheckItem),
    now: &Zoned,
) -> Result<Outcome, Unavailable> {
    let refused = |message: &str| Ok(Err(Some(message.to_owned())));
    let Some(hold) = told_by(found, item) else {
        return refused("No such outstanding hold.");
    };
    if asked
        .pickup
        .as_deref()
        .is_none_or(|name| name.trim().is_empty())
    {
        return refused("Nothing to change.");
    }
    if hold.found == Some(Found::Waiting) || !hold.pickup_may_change {
        return refused("The pickup location of this hold cannot be changed.");
    }
    let Some(pickup) = pickup(session, asked, found.patron.fields.branch)? else {
        return refused("No such pickup location.");
    };
    let command = CirculationCommand::ChangeHoldPickup(HoldPickupChange {
        patron: found.patron.id,
        hold: hold.id,
        pickup,
        at: now.clone(),
    });
    Ok(match circulate(session, command)? {
        Ok(_) => Ok(Some("Hold updated.".to_owned())),
        Err(_) => Err(Some(
            "The pickup location of this hold cannot be changed.".to_owned(),
        )),
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn the_last_day_wanted_is_the_day_of_the_field() {
        assert_eq!(day_wanted("20261231    235900"), Some(date(2026, 12, 31)));
        assert_eq!(day_wanted("20261231"), Some(date(2026, 12, 31)));
        for none in [
            "",
            "2026",
            "20261331    235900",
            "+0261231",
            "\u{e9}20261231",
        ] {
            assert_eq!(day_wanted(none), None, "{none:?}");
        }
    }
}
