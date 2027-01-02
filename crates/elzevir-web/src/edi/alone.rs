// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying messages with nobody at the page (docs/specs/acquisitions/edifact.md, items 86
//! to 90).
//!
//! Koha: `misc/cronjobs/edi_cron.pl`.

use std::sync::Arc;

use elzevir_app::baskets::{BasketCommand, BasketId};
use elzevir_app::edi::{
    Edi, EdiCommand, EdiConnectionId, EdiError, EdiKind, EdiOutput, LibraryTerms, Picked, ToApply,
    all_do,
};

use super::{apply, words};
use crate::AppState;

/// What was applied at a round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// How many messages were.
    pub messages: u64,
    /// The connections whose messages could not be, because of in whose name it is done.
    pub may_not: Vec<EdiConnectionId>,
}

/// What came of one message.
enum Done {
    Applied,
    /// It waits for somebody to look it over.
    Left,
    MayNot,
}

/// Applies each message that waits, that its connection applies by itself, and that leaves
/// nothing for a person to look over; the others stay as they are (item 87).
///
/// # Errors
///
/// What the library settled, or the messages, could not be read.
pub async fn apply_messages(state: &AppState) -> Result<Applied, EdiError> {
    let Some(port) = state.modules.edi().cloned() else {
        return Ok(Applied::default());
    };
    let Ok(terms) = apply::terms(state).await else {
        return Err(EdiError::Unavailable("the choices".to_owned()));
    };
    let state = state.clone();
    tokio::task::spawn_blocking(move || all(&state, &*port, &terms))
        .await
        .unwrap_or_else(|error| Err(EdiError::Unavailable(error.to_string())))
}

fn all(state: &AppState, port: &dyn Edi, terms: &LibraryTerms) -> Result<Applied, EdiError> {
    let mut applied = Applied::default();
    for one in port.to_apply()? {
        match done(state, port, &one, terms)? {
            Done::Applied => applied.messages += 1,
            Done::Left => {}
            Done::MayNot => {
                if !applied.may_not.contains(&one.connection) {
                    applied.may_not.push(one.connection);
                }
            }
        }
    }
    Ok(applied)
}

/// Applies one, if nothing in it is for a person.
fn done(
    state: &AppState,
    port: &dyn Edi,
    one: &ToApply,
    terms: &LibraryTerms,
) -> Result<Done, EdiError> {
    let Some(command) = command(state, port, one, terms)? else {
        return Ok(Done::Left);
    };
    match port.change_edi(one.in_name_of, command.alone()) {
        Ok(EdiOutput::BasketMade { basket, .. }) if one.orders => {
            order(state, port, one, (basket, terms));
            Ok(Done::Applied)
        }
        Ok(_) => Ok(Done::Applied),
        Err(EdiError::Denied) => Ok(Done::MayNot),
        // Whatever refuses it is told on its page to who looks it over.
        Err(EdiError::Refused(_)) => Ok(Done::Left),
        Err(error @ (EdiError::Busy | EdiError::Unavailable(_))) => Err(error),
    }
}

/// The command that applies a message whole; `None` when something in it is for a person.
fn command(
    state: &AppState,
    port: &dyn Edi,
    one: &ToApply,
    terms: &LibraryTerms,
) -> Result<Option<EdiCommand>, EdiError> {
    let (message, row_version) = (one.message, one.row_version);
    let whole = |lines: usize| Picked {
        lines: (0..lines).collect(),
        ..Picked::default()
    };
    let nothing = Picked::default();
    Ok(match one.kind {
        EdiKind::Response => {
            if !all_do(&port.fates(message)?) {
                return Ok(None);
            }
            port.message(message)?.map(|(_, seen)| EdiCommand::Respond {
                message,
                row_version,
                said: words::said_of_lines(&state.inner.i18n, &seen),
            })
        }
        EdiKind::Quote => (port.quote(message, one.in_name_of, &nothing, terms)?)
            .filter(elzevir_app::edi::QuoteSeen::is_clear)
            .map(|seen| EdiCommand::MakeBasket {
                message,
                row_version,
                picked: whole(seen.lines.len()),
                terms: terms.clone(),
            }),
        EdiKind::Invoice => (port.invoice(message, &nothing, terms)?)
            .filter(elzevir_app::edi::InvoiceSeen::is_clear)
            .map(|seen| EdiCommand::ReceiveInvoice {
                message,
                row_version,
                picked: whole(seen.lines.len()),
                received_on: seen.day.map_or(terms.today, |day| day.min(terms.today)),
                terms: terms.clone(),
            }),
    })
}

/// Closes the basket of a quote and makes its order (item 89). What refuses either leaves the
/// basket for a person, and its page says why.
///
/// Koha: `Koha::EDI::process_quote` (`auto_orders`)
fn order(
    state: &AppState,
    port: &dyn Edi,
    one: &ToApply,
    (basket, terms): (BasketId, &LibraryTerms),
) {
    let Some(baskets) = state.baskets.as_ref().map(Arc::clone) else {
        return;
    };
    let Ok(Some(stored)) = baskets.basket(basket) else {
        return;
    };
    let close = BasketCommand::Close {
        id: basket,
        row_version: stored.row_version,
        today: terms.today,
        group: false,
    };
    if baskets.change_baskets(one.in_name_of, close).is_ok() {
        let order = EdiCommand::Order {
            basket,
            another: false,
        };
        // A closed basket with no order offers to make it, and says what is missing.
        drop(port.change_edi(one.in_name_of, order.alone()));
    }
}
