// SPDX-License-Identifier: GPL-3.0-or-later
//! What this library tells a partner by its system of what it was asked for
//! (docs/specs/circulation/interlibrary-loan.md, section 17), in the words of the library.
//! Those of the standard are in `elzevir_sources::iso18626` (ADR 0040, item 8).

use elzevir_domain::interlibrary::{RequestState, Step, after};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::partner_answers::{News, Said};
use super::partner_system::{PartnerSystems, SystemAnswer};
use super::partners::PartnerId;
use super::requests::{AskMade, Request, RequestCommand, RequestId, Requests};
use crate::staff::StaffId;

/// What a partner is told (item 131).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Told {
    /// The book, or the copy, arrived.
    Arrived,
    /// The book is on its way back.
    SentBack,
    /// It is no longer needed.
    NoLonger,
    /// Nothing: it is asked where the request is.
    WhereIsIt,
}

impl Told {
    /// Every one.
    pub const ALL: [Self; 4] = [
        Self::Arrived,
        Self::SentBack,
        Self::NoLonger,
        Self::WhereIsIt,
    ];

    /// Its name where it is stored, beside those of [`News`].
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arrived => "told_arrived",
            Self::SentBack => "told_sent_back",
            Self::NoLonger => "told_no_longer",
            Self::WhereIsIt => "told_where_is_it",
        }
    }

    /// The one stored as `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|told| told.as_str() == name)
    }
}

/// Something a partner can be told now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToTell {
    /// Which of the times a partner was asked it is about.
    pub position: i64,
    /// The partner.
    pub partner: PartnerId,
    /// Its name.
    pub name: String,
    /// The number the request went by.
    pub number: String,
    /// The number the partner gave it; empty when it gave none.
    pub reference: String,
    /// What it is told.
    pub what: Told,
}

/// What the partners of `request` can be told where it is, the first one asked first.
#[must_use]
pub fn to_tell(request: &Request) -> Vec<ToTell> {
    told_at(request, request.row.state)
}

/// What the partners of `request` are told once `step` is taken, unless whoever takes it does
/// not want it (item 132).
#[must_use]
pub fn told_with(request: &Request, step: Step) -> Vec<ToTell> {
    let row = &request.row;
    let is_one = match step {
        Step::Receive | Step::SendBack | Step::Deliver => true,
        // Only a person knows where a book that was here is.
        Step::Cancel => row.state != RequestState::Received,
        _ => false,
    };
    match after((row.direction, row.kind), row.state, step) {
        Some(state) if is_one => told_at(request, state),
        _ => Vec::new(),
    }
}

/// What the partners can be told were `request` in `state`.
fn told_at(request: &Request, state: RequestState) -> Vec<ToTell> {
    let with = with(request, state);
    (request.asks.iter())
        .filter(|ask| !ask.system_number.is_empty() && !is_over(request, ask))
        .filter_map(|ask| {
            let is_with = with == Some(ask.position);
            let what = what(request, (ask, is_with), state)?;
            let again = |one: &Said| *one == Said::Us(what) && what != Told::WhereIsIt;
            (!said_of(request, ask).any(again)).then(|| ToTell {
                position: ask.position,
                partner: ask.id,
                name: ask.partner.clone(),
                number: ask.system_number.clone(),
                reference: if is_with && !request.reference.is_empty() {
                    request.reference.clone()
                } else {
                    ask.reference.clone()
                },
                what,
            })
        })
        .collect()
}

/// What was said of the time `ask` was made.
fn said_of<'a>(request: &'a Request, ask: &AskMade) -> impl Iterator<Item = &'a Said> {
    let position = ask.position;
    (request.messages.iter())
        .filter(move |one| one.position == position)
        .map(|one| &one.said)
}

/// Whether the request ended there: the partner cannot, or was told that it is over.
fn is_over(request: &Request, ask: &AskMade) -> bool {
    // One that cannot always says why, so no reason is no answer.
    let refused = matches!(ask.answer, Some((_, false))) && !ask.reason.is_empty();
    refused
        || said_of(request, ask)
            // One that did not agree goes on with it, whatever was said before.
            .take_while(|one| **one != Said::Partner(News::CancelRefused))
            .any(|one| {
                matches!(
                    one,
                    Said::Us(Told::NoLonger | Told::SentBack)
                        | Said::Partner(
                            News::Cannot | News::AskAgain | News::CancelAgreed | News::Completed
                        )
                )
            })
}

/// Which of the times a partner was asked the request in `state` is with: the last one that
/// was promised by its partner, or the only one that waits when what it asked for arrives.
fn with(request: &Request, state: RequestState) -> Option<i64> {
    let promised = request.asks.iter().rev().find(|ask| {
        matches!(ask.answer, Some((_, true)))
            && request.row.partner.as_ref() == Some(&ask.partner)
            && !is_over(request, ask)
    });
    if let Some(ask) = promised {
        return Some(ask.position);
    }
    let mut waiting = request.waiting();
    match (state, waiting.next(), waiting.next()) {
        (RequestState::Received | RequestState::Delivered, Some(only), None) => Some(only.position),
        _ => None,
    }
}

fn what(request: &Request, (ask, is_with): (&AskMade, bool), state: RequestState) -> Option<Told> {
    match state {
        RequestState::Received | RequestState::Delivered if is_with => Some(Told::Arrived),
        RequestState::SentBack if is_with => Some(Told::SentBack),
        RequestState::Cancelled if is_with && request.arrived.is_some() => Some(Told::SentBack),
        RequestState::Promised if is_with => Some(Told::WhereIsIt),
        RequestState::Sent if ask.answer.is_none() => Some(Told::WhereIsIt),
        // Taken up again, those asked before still have it.
        RequestState::Approved
        | RequestState::Sent
        | RequestState::Promised
        | RequestState::Received
        | RequestState::SentBack
        | RequestState::Delivered
        | RequestState::Cancelled => Some(Told::NoLonger),
        RequestState::Asked
        | RequestState::Refused
        | RequestState::AtPartner
        | RequestState::CameBack => None,
    }
}

/// What became of something that was told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToldOne {
    /// The partner confirmed it, and it is kept.
    Told,
    /// It confirmed it, and that could not be kept.
    NotKept,
    /// It did not take it, or may not have.
    Not(SystemAnswer),
}

/// Tells each of `all` to its partner, and keeps what was confirmed. Blocking, so that
/// whoever closes the page meanwhile does not leave one told and not kept.
pub fn tell_by_system(
    (port, systems): (&dyn Requests, &dyn PartnerSystems),
    (actor, request, on): (StaffId, RequestId, Date),
    all: Vec<ToTell>,
) -> Vec<(ToTell, ToldOne)> {
    let told = |one: ToTell| {
        let became = match systems.tell_system(&one) {
            SystemAnswer::Confirmed { .. } => {
                let command = RequestCommand::TellPartner {
                    request,
                    position: one.position,
                    partner: one.partner,
                    what: one.what,
                    on,
                };
                match port.write_request(actor, command) {
                    Ok(_) => ToldOne::Told,
                    // It can be told again, which does no harm.
                    Err(_) => ToldOne::NotKept,
                }
            }
            answer => ToldOne::Not(answer),
        };
        (one, became)
    };
    all.into_iter().map(told).collect()
}
