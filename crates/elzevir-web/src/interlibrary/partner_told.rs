// SPDX-License-Identifier: GPL-3.0-or-later
//! What the partner libraries are told by their systems, with a step or by itself
//! (docs/specs/circulation/interlibrary-loan.md, section 17).

use std::sync::Arc;

use axum::response::Response;
use elzevir_app::interlibrary::partner_system::{CodeState, PartnerSystem, SystemAnswer};
use elzevir_app::interlibrary::partner_told::{
    ToTell, Told, ToldOne, tell_by_system, to_tell, told_with,
};
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::Request;
use elzevir_domain::interlibrary::Step;
use elzevir_web_templates::{I18n, IllTell, IllTells, Notice};

use super::requests::Port;
use super::system_ask;
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::patrons::today;
use crate::session::ActiveSession;

/// The systems by which the partners of a request are told.
pub(super) struct Reached(Vec<(PartnerId, PartnerSystem)>);

impl Reached {
    /// Those there are, when one of the partners of `kept` was asked by its system.
    pub(super) async fn of(state: &AppState, kept: &Request) -> Self {
        let by_system = kept.asks.iter().any(|ask| !ask.system_number.is_empty());
        Self(if by_system {
            system_ask::systems(state).await
        } else {
            Vec::new()
        })
    }

    /// Those of `all` that can go, and the names of the partners whose code has to be typed
    /// again. One whose system was taken off is told in another way.
    fn sorted(&self, all: Vec<ToTell>) -> (Vec<ToTell>, Vec<String>) {
        let (mut there, mut no_code) = (Vec::new(), Vec::new());
        for one in all {
            match self.0.iter().find(|(id, _)| *id == one.partner) {
                Some((_, system)) if system.code == CodeState::Needed => {
                    if !no_code.contains(&one.name) {
                        no_code.push(one.name);
                    }
                }
                Some(_) => there.push(one),
                None => {}
            }
        }
        (there, no_code)
    }

    /// What the box of `step` says, when a partner is told with it (item 132).
    pub(super) fn with(&self, t: &I18n, kept: &Request, step: Step) -> Option<String> {
        let (there, _) = self.sorted(told_with(kept, step));
        let mut names: Vec<&str> = there.iter().map(|one| one.name.as_str()).collect();
        names.dedup();
        (!names.is_empty())
            .then(|| t.get_with("ill-tell-partner-with", "partners", &names.join(", ")))
    }

    /// What can be told by itself, for the page (item 133).
    pub(super) fn section(&self, t: &I18n, kept: &Request) -> Option<IllTells> {
        let (there, no_code) = self.sorted(to_tell(kept));
        (!there.is_empty() || !no_code.is_empty()).then(|| IllTells {
            rows: there
                .iter()
                .map(|one| IllTell {
                    position: one.position,
                    what: one.what.as_str(),
                    label: t.get_with(&key("ill-tell-partner", one.what), "partner", &one.name),
                })
                .collect(),
            no_code: no_code
                .iter()
                .map(|name| t.get_with("ill-system-no-code", "partner", name))
                .collect(),
        })
    }
}

/// The text of `what` that starts with `start`.
fn key(start: &str, what: Told) -> String {
    let what = match what {
        Told::Arrived => "arrived",
        Told::SentBack => "sent-back",
        Told::NoLonger => "no-longer",
        Told::WhereIsIt => "where-is-it",
    };
    format!("{start}-{what}")
}

/// What this library told, in the list of what was said and in the History.
pub(super) fn told(t: &I18n, what: Told) -> String {
    t.get(&key("ill-told", what))
}

/// Tells the partners of `kept`, where it is now, what goes with the step just taken
/// (item 132): a question goes only by itself.
pub(super) async fn with_step(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: &Request,
) -> Result<Vec<Notice>, Response> {
    let (mut there, _) = Reached::of(state, kept).await.sorted(to_tell(kept));
    there.retain(|one| one.what != Told::WhereIsIt);
    tell(state, (session, port), kept, there).await
}

/// Tells the one thing the button of the page is for, when it still is to be told.
pub(super) async fn alone(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: &Request,
    (position, what): (i64, &str),
) -> Result<Vec<Notice>, Response> {
    let (mut there, _) = Reached::of(state, kept).await.sorted(to_tell(kept));
    there.retain(|one| one.position == position && one.what.as_str() == what);
    if there.is_empty() {
        let t = &state.inner.i18n;
        return Ok(vec![refused(t.get("ill-tell-partner-not-now"))]);
    }
    tell(state, (session, port), kept, there).await
}

async fn tell(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: &Request,
    all: Vec<ToTell>,
) -> Result<Vec<Notice>, Response> {
    let (Some(systems), false) = (state.modules.partner_systems().cloned(), all.is_empty()) else {
        return Ok(Vec::new());
    };
    let who = (session.identity.id, kept.row.id, today(state));
    let port = Arc::clone(port);
    let done = tokio::task::spawn_blocking(move || tell_by_system((&*port, &*systems), who, all));
    match done.await {
        Ok(done) => Ok(done
            .iter()
            .map(|(one, became)| outcome(&state.inner.i18n, one, became))
            .collect()),
        Err(error) => Err(super::requests::failed(
            &elzevir_app::interlibrary::requests::RequestError::Unavailable(error.to_string()),
        )),
    }
}

/// What came of telling `one` (item 135).
fn outcome(t: &I18n, one: &ToTell, became: &ToldOne) -> Notice {
    let said = |key: &str| t.get_with(key, "partner", &one.name);
    match became {
        ToldOne::Told => ok(t.get_texts(
            "ill-told-confirmed",
            &[("partner", &one.name), ("what", &told(t, one.what))],
        )),
        ToldOne::NotKept => refused(said("ill-told-not-kept")),
        ToldOne::Not(SystemAnswer::Refused { why, said }) => refused(system_ask::turned_down(
            t,
            "ill-told",
            &one.name,
            (*why, said),
        )),
        ToldOne::Not(SystemAnswer::NotReached) => refused(said("ill-told-not-reached")),
        // One that confirmed is never here; were it, that it may be told again is right too.
        ToldOne::Not(SystemAnswer::Unconfirmed | SystemAnswer::Confirmed { .. }) => {
            refused(said("ill-told-unconfirmed"))
        }
    }
}
