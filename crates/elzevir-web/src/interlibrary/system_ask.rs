// SPDX-License-Identifier: GPL-3.0-or-later
//! `…/{request}/pedir-pelo-sistema`: partner libraries asked by their own systems for a book
//! or a copy (docs/specs/circulation/interlibrary-loan.md, items 117 to 120).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::partner_mail::PartnerMail;
use elzevir_app::interlibrary::partner_system::{
    AskedOne, MAX_NOTE_CHARS, NotAskedHere, PartnerSystem, PartnerSystems, SystemAnswer, SystemAsk,
    SystemRefusal, SystemSupplier, ask_by_system, checked_note, chosen, suppliers,
};
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{RequestId, RequestRefusal};
use elzevir_web_templates::{I18n, IllChoice, IllSystem, IllSystemPage, Notice};
use jiff::Timestamp;
use jiff::civil::{Date, time};
use jiff::tz::TimeZone;

use super::partner_mail::{described, may_ask, read};
use super::partners;
use super::requests::{HANDLES, Port, address, answered, go, opened};
use super::words;
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The systems the library described; none when they are not here or cannot be read, and then
/// a partner is still asked by e-mail or by hand.
pub(super) async fn systems(state: &AppState) -> Vec<(PartnerId, PartnerSystem)> {
    let (Some(port), Some(_)) = (state.modules.partners(), state.modules.partner_systems()) else {
        return Vec::new();
    };
    partners::with(port, |port| port.systems())
        .await
        .unwrap_or_default()
}

/// Whether one of `partners`, those that supply what a request wants, has a system.
pub(super) async fn has_supplier(state: &AppState, partners: &[IllChoice]) -> bool {
    let has = |system: PartnerId| partners.iter().any(|one| one.id == system.0);
    !partners.is_empty() && systems(state).await.iter().any(|(id, _)| has(*id))
}

/// The session, the requests and the systems, or the answer to who cannot come here.
fn ready(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Port, Arc<dyn PartnerSystems>), Box<Response>> {
    let (session, port) = opened(state, headers, &HANDLES)?;
    match state.modules.partner_systems().cloned() {
        Some(systems) => Ok((session, port, systems)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// `GET …/{request}/pedir-pelo-sistema`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port, _) = match ready(&state, &headers) {
        Ok(ready) => ready,
        Err(response) => return *response,
    };
    let about = match read(&port, &session, RequestId(number)).await {
        Ok(about) => about,
        Err(response) => return *response,
    };
    let partners = suppliers(&about.suppliers, &systems(&state).await);
    if may_ask(&about).is_err() || partners.is_empty() {
        // Its page says where the request is, and the steps that fit.
        return Redirect::to(&address(about.request.row.id)).into_response();
    }
    let typed = Typed {
        row_version: about.request.row_version,
        ..Typed::default()
    };
    page(&state, &session, (&about, &partners), (typed, Vec::new()))
}

/// What a person sent.
#[derive(Default)]
struct Typed {
    note: String,
    partners: Vec<PartnerId>,
    row_version: i64,
}

impl Typed {
    /// The fields of the form; a box for each partner has the same name.
    fn of(pairs: Vec<(String, String)>) -> (Self, String) {
        let mut typed = Self::default();
        let mut csrf = String::new();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => csrf = value,
                "versao" => typed.row_version = value.parse().unwrap_or(0),
                // One that is no number is a partner that is not there.
                "parceira" => typed.partners.push(PartnerId(value.parse().unwrap_or(0))),
                "nota" => typed.note = value,
                _ => {}
            }
        }
        (typed, csrf)
    }
}

/// `POST …/{request}/pedir-pelo-sistema`: asks each partner chosen, and keeps those that
/// confirmed (item 119).
pub(super) async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port, network) = match ready(&state, &headers) {
        Ok(ready) => ready,
        Err(response) => return *response,
    };
    let (typed, csrf) = Typed::of(pairs);
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let request = RequestId(number);
    let about = match read(&port, &session, request).await {
        Ok(about) => about,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let why =
        |refusal: &RequestRefusal| refused(words::refusal(t, about.request.row.direction, refusal));
    if let Err(refusal) = may_ask(&about) {
        let said = vec![why(&refusal)];
        return go(&state, (&headers, &session), &address(request), said);
    }
    let partners = suppliers(&about.suppliers, &systems(&state).await);
    let (ask, asked) = match asking(&state, (&about, &partners), &typed) {
        Ok(asking) => asking,
        Err(refusal) => {
            let said = vec![why(&refusal)];
            return page(&state, &session, (&about, &partners), (typed, said));
        }
    };
    let (actor, on) = (session.identity.id, today(&state));
    let sent = tokio::task::spawn_blocking(move || {
        ask_by_system((&*port, &*network), (actor, request, on), &ask, asked)
    })
    .await;
    let Ok(done) = sent else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let said = done.iter().map(|(name, one)| told(t, name, one)).collect();
    if done.iter().all(|(_, one)| matches!(one, AskedOne::Not(_))) {
        return page(&state, &session, (&about, &partners), (typed, said));
    }
    go(&state, (&headers, &session), &address(request), said)
}

/// What goes and to whom, or why it goes to none.
fn asking(
    state: &AppState,
    (about, partners): (&PartnerMail, &[SystemSupplier]),
    typed: &Typed,
) -> Result<(SystemAsk, Vec<(PartnerId, String)>), RequestRefusal> {
    if typed.row_version != about.request.row_version {
        return Err(RequestRefusal::Stale);
    }
    let asked = chosen(partners, &typed.partners)?
        .into_iter()
        .map(|one| (one.id, one.name.clone()))
        .collect();
    let row = &about.request.row;
    let ask = SystemAsk {
        kind: row.kind,
        work: about.request.details.work.clone(),
        needed_before: row
            .needed_by
            .and_then(|day| end_of(day, &state.inner.config.time_zone)),
        branch: row.branch.clone(),
        note: checked_note(&typed.note)?,
    };
    Ok((ask, asked))
}

/// The last second of `day` in the library.
fn end_of(day: Date, zone: &TimeZone) -> Option<Timestamp> {
    // Only the last day of the calendar may have no hour to say.
    let last = day.to_datetime(time(23, 59, 59, 0));
    Some(last.to_zoned(zone.clone()).ok()?.timestamp())
}

/// What became of one partner.
fn told(t: &I18n, name: &str, one: &AskedOne) -> Notice {
    let said = |key: &str| t.get_with(key, "partner", name);
    match one {
        AskedOne::Asked => ok(said("ill-system-asked")),
        AskedOne::NotKept => refused(said("ill-system-not-kept")),
        AskedOne::NotTried => refused(said("ill-system-not-tried")),
        AskedOne::Not(SystemAnswer::Refused { why, said }) => {
            refused(turned_down(t, "ill-system", name, (*why, said)))
        }
        AskedOne::Not(SystemAnswer::NotReached) => refused(said("ill-system-not-reached")),
        // One that confirmed is never here; were it, looking with the partner is right too.
        AskedOne::Not(SystemAnswer::Unconfirmed | SystemAnswer::Confirmed { .. }) => {
            refused(said("ill-system-unconfirmed"))
        }
    }
}

/// Why a partner's system refused what was asked or told, by the texts that start with
/// `start`, and what it said.
pub(super) fn turned_down(
    t: &I18n,
    start: &str,
    name: &str,
    (why, said): (SystemRefusal, &str),
) -> String {
    let key = |why: &str| format!("{start}-refused-{why}");
    let text = match why {
        SystemRefusal::Account => t.get_with(&key("account"), "partner", name),
        SystemRefusal::Message => t.get_with(&key("message"), "partner", name),
        SystemRefusal::Value => t.get_with(&key("value"), "partner", name),
        SystemRefusal::Action => t.get_with(&key("action"), "partner", name),
        SystemRefusal::Status(status) => {
            let status = status.to_string();
            t.get_texts(&key("status"), &[("partner", name), ("status", &status)])
        }
        SystemRefusal::Other => t.get_with(&key("other"), "partner", name),
    };
    if said.is_empty() {
        text
    } else {
        format!("{text} {}", t.get_with("ill-system-said", "said", said))
    }
}

/// What goes, a line for each thing (item 118).
fn goes(t: &I18n, about: &PartnerMail) -> Vec<String> {
    let row = &about.request.row;
    let line = |label: &str, value: &str| {
        let both = [("label", &*t.get(label)), ("value", value)];
        t.get_texts("notice-partner-request-line", &both)
    };
    let mut goes = vec![line("ill-kind", &words::kind(t, row.kind))];
    let work = described(t, &about.request.details.work);
    goes.extend(work.lines().map(str::to_owned));
    let until = row.needed_by.map(|day| shown(t, day));
    goes.extend(until.map(|day| line("ill-needed-by", &day)));
    goes.push(line("ill-branch", &row.branch));
    goes
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    (about, partners): (&PartnerMail, &[SystemSupplier]),
    (typed, notices): (Typed, Vec<Notice>),
) -> Response {
    let t = &state.inner.i18n;
    let request = &about.request;
    let (mut there, mut left_out) = (Vec::new(), Vec::new());
    for one in partners {
        let key = match one.not_asked {
            None => {
                there.push(IllSystem {
                    id: one.id.0,
                    name: one.name.clone(),
                    ticked: typed.partners.contains(&one.id),
                });
                continue;
            }
            Some(NotAskedHere::NoCode) => "ill-system-no-code",
            Some(NotAskedHere::StillWaits) => "ill-mail-waits",
        };
        left_out.push(t.get_with(key, "partner", &one.name));
    }
    let refused = !notices.is_empty();
    let page = IllSystemPage {
        t,
        csrf: &session.csrf,
        url: format!("{}/pedir-pelo-sistema", address(request.row.id)),
        back: address(request.row.id),
        notices,
        title: request.row.title.clone(),
        about: words::about(t, &request.row),
        row_version: request.row_version,
        goes: goes(t, about),
        partners: there,
        left_out,
        note: typed.note,
        most_note: MAX_NOTE_CHARS,
        warns: refused,
    };
    answered(&page, refused)
}
