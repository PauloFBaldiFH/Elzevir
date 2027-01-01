// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding any edition of a Work on the OPAC (docs/specs/circulation/any-edition.md): the
//! page of the request, its row on the patron's account, and taking one edition out.

use std::collections::BTreeMap;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::hold_requests::{
    AnyEditionHold, AnyEditionOffer, AnyEditionRefusal, EditionOffered, EditionRemoval,
};
use elzevir_app::holds::{HoldId, HoldRefused, PatronHold, RequestId, Suspension};
use elzevir_app::opac;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold_days::HoldDaysRules;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, OpacAnyEditionForm, OpacAnyEditionLink, OpacEditionChoice, OpacHoldRow,
    OpacRequestEdition, PickupChoice,
};
use serde::Deserialize;

use crate::circulation::now;
use crate::hold_fee_texts::{Reader, before};
use crate::opac_holds::{
    LibraryPickup, Typed, own_branch, patron_takes, read_pickup, refusal_key, row,
};
use crate::opac_rules::{Viewer, viewer};
use crate::patron_login::{current_patron, no_store};
use crate::patrons::shown;
use crate::security::{sending, tokens_match};
use crate::session::Live;
use crate::{AppState, render};

/// The routes of the requests for any edition.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/conta/reservar/{id}/qualquer-edicao",
            get(form).post(place),
        )
        .route("/conta/reservas/{hold}/tirar-edicao", post(take_out))
}

/// The patron's holds, with the holds of a request as one row, where its first one is. `may`
/// says whether the library lets patrons suspend and write notes.
pub(crate) fn rows(t: &I18n, holds: &[PatronHold], may: (bool, bool)) -> Vec<OpacHoldRow> {
    let mut requests: BTreeMap<RequestId, Vec<&PatronHold>> = BTreeMap::new();
    for hold in holds {
        if let Some(request) = hold.request {
            requests.entry(request).or_default().push(hold);
        }
    }
    holds
        .iter()
        .filter_map(|hold| {
            let Some(request) = hold.request else {
                return Some(row(t, hold, may));
            };
            let editions = requests.remove(&request)?;
            Some(request_row(t, hold, &editions, may))
        })
        .collect()
}

/// One request: the edition set aside for it, or the queues it waits in.
fn request_row(
    t: &I18n,
    first: &PatronHold,
    editions: &[&PatronHold],
    may: (bool, bool),
) -> OpacHoldRow {
    if let Some(ready) = editions.iter().find(|hold| hold.found.is_some()) {
        return row(t, ready, may);
    }
    let count = [("count", u64::try_from(editions.len()).unwrap_or(u64::MAX))];
    OpacHoldRow {
        status: match first.suspended {
            None => t.get_numbers("opac-request-waiting", &count),
            Some(Suspension::Indefinite) => t.get_numbers("opac-request-suspended", &count),
            Some(Suspension::Until(day)) => t.get_numbers_and_texts(
                "opac-request-suspended-until",
                &count,
                &[("date", &shown(t, day))],
            ),
        },
        editions: editions
            .iter()
            .map(|hold| OpacRequestEdition {
                hold: hold.id.0,
                label: edition_label(t, &hold.title, hold.date.as_deref()),
                position: t.get_with("holds-position", "position", &hold.priority.to_string()),
            })
            .collect(),
        ..row(t, first, may)
    }
}

/// How a patron tells an edition from the others: its title and its date.
fn edition_label(t: &I18n, title: &str, date: Option<&str>) -> String {
    match date.map(str::trim).filter(|date| !date.is_empty()) {
        Some(date) => t.get_texts(
            "opac-any-edition-edition",
            &[("title", title), ("date", date)],
        ),
        None => title.to_owned(),
    }
}

/// The way to the request from the hold form of the record `id`, when it is offered.
pub(crate) fn link(
    state: &AppState,
    patron: &PatronIdentity,
    id: InstanceId,
) -> Option<OpacAnyEditionLink> {
    // A failure here takes only the offer away: the form of the one edition still serves.
    let offer = state
        .loans
        .as_ref()?
        .any_edition_offer(patron.id, id, &now(state))
        .ok()?
        .ok()?;
    Some(OpacAnyEditionLink {
        url: format!("/conta/reservar/{}/qualquer-edicao", id.0),
        editions: u64::try_from(offer.serving.len()).unwrap_or(u64::MAX),
    })
}

/// What the page needs about the record it was opened from.
struct Asked {
    /// The record that stands, after a merge.
    id: InstanceId,
    title: String,
    offer: Result<AnyEditionOffer, AnyEditionRefusal>,
    pickups: Vec<PickupChoice>,
    /// The patron's own branch, when the library chooses where holds are picked up.
    library_pickup: Option<LibraryPickup>,
    /// What the library lets and makes the patron say about the days.
    days: HoldDaysRules,
    /// Whether the library lets the patron write a note.
    notes: bool,
}

fn read(
    state: &AppState,
    patron: PatronId,
    viewer: Viewer,
    id: InstanceId,
    (days, notes): (HoldDaysRules, bool),
) -> Result<Option<Asked>, ()> {
    let Some(desk) = &state.loans else {
        return Ok(None);
    };
    let catalog = &*state.inner.opac.catalog;
    let sight = crate::opac_rules::sight_of(state, viewer);
    let Some(page) = opac::standing_record(catalog, id, sight).map_err(drop)? else {
        return Ok(None);
    };
    let id = page.instance.id;
    let offer = desk
        .any_edition_offer(patron, id, &now(state))
        .map_err(drop)?;
    let home = state
        .accounts
        .as_ref()
        .and_then(|accounts| accounts.account(patron).ok().flatten())
        .map(|account| account.branch_name);
    let serve = |branch: BranchId| {
        offer
            .as_ref()
            .is_ok_and(|offer| offer.pickups.contains(&branch))
    };
    let pickups = catalog
        .codes()
        .map_err(drop)?
        .branches
        .into_iter()
        .filter(|branch| serve(branch.id))
        .map(|branch| PickupChoice {
            selected: home.as_deref() == Some(branch.name.as_str()),
            id: branch.id.0,
            name: branch.name,
            // The branches closed to the patron are not offered at all.
            closed: false,
        })
        .collect();
    Ok(Some(Asked {
        id,
        title: page.instance.title,
        offer,
        pickups,
        library_pickup: None,
        days,
        notes,
    }))
}

async fn opened(
    state: &AppState,
    patron: PatronId,
    viewer: Viewer,
    id: i64,
) -> Result<Asked, Response> {
    let policy = crate::policy_in_force::read(state)
        .await
        .map_err(IntoResponse::into_response)?;
    let takes = patron_takes(&policy);
    let worker = state.clone();
    let chooses = policy.patrons_choose_pickup().value;
    let read = move || {
        let mut asked = read(&worker, patron, viewer, InstanceId(id), takes)?;
        if let Some(asked) = asked.as_mut().filter(|_| !chooses) {
            asked.library_pickup = Some(own_branch(&worker, patron)?);
        }
        Ok::<_, ()>(asked)
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some(asked))) => Ok(asked),
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Err(())) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The page; `refused` is what the command answered, said over what the page itself found.
fn page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    asked: Asked,
    refused: Option<&HoldRefused>,
    Written { typed, unwanted }: Written,
) -> Response {
    let t = &state.inner.i18n;
    let note = asked.notes.then(|| typed.note.clone());
    let send = sending(&typed.send);
    let (first_day, last_day) = typed.fields(asked.days);
    let line = |edition: &EditionOffered| {
        t.get_numbers_and_texts(
            "opac-any-edition-line",
            &[("count", u64::from(edition.waiting))],
            &[(
                "edition",
                &edition_label(t, &edition.title, edition.date.as_deref()),
            )],
        )
    };
    let (serving, left_out, reason) = match &asked.offer {
        Ok(offer) => (
            offer
                .serving
                .iter()
                .map(|edition| OpacEditionChoice {
                    id: edition.instance.0,
                    label: line(edition),
                    material: crate::icons::material_badges(edition.material),
                    wanted: !unwanted.contains(&edition.instance),
                })
                .collect(),
            offer
                .left_out
                .iter()
                .map(|(edition, why)| {
                    t.get_texts(
                        "opac-any-edition-left",
                        &[
                            (
                                "edition",
                                &edition_label(t, &edition.title, edition.date.as_deref()),
                            ),
                            ("reason", &t.get(refusal_key(&HoldRefused::Rules(*why)))),
                        ],
                    )
                })
                .collect(),
            None,
        ),
        Err(refusal) => (
            Vec::new(),
            Vec::new(),
            Some(refusal_key(&HoldRefused::AnyEdition(*refusal))),
        ),
    };
    let fee = asked.offer.as_ref().ok().and_then(|offer| offer.fee);
    let error = refused.map(refusal_key).or(reason);
    let status = if error.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = no_store(render(&OpacAnyEditionForm {
        t,
        csrf: &session.csrf,
        send,
        action: format!("/conta/reservar/{}/qualquer-edicao", asked.id.0),
        back: format!("/conta/reservar/{}", asked.id.0),
        title: asked.title,
        serving,
        left_out,
        fee: fee.map(|fee| before(t, Reader::Patron, fee)),
        library_pickup: asked.library_pickup.map(|own| own.name),
        pickups: asked.pickups,
        error: error.map(|key| t.get(key)),
        today: now(state).date().to_string(),
        first_day,
        last_day,
        note,
    }));
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// `GET /conta/reservar/{id}/qualquer-edicao`: which editions of the Work serve, and where
/// they are picked up (item 2).
async fn form(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match opened(&state, session.identity.id, viewer(&state, &headers), id).await {
        // While the library does not take these requests, nothing of them shows (item 1).
        Ok(asked) if asked.offer == Err(AnyEditionRefusal::Off) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(asked) => page(&state, &session, asked, None, Written::default()),
        Err(response) => response,
    }
}

/// Fields of the page. A checkbox left unmarked sends nothing, so the page says which
/// editions it offered: one cataloged since is not taken for one the patron refused.
#[derive(Default)]
struct Fields {
    csrf: String,
    /// The branch asked for; empty where the library chooses it.
    pickup: String,
    written: Written,
}

/// What the patron had written, kept when the request was refused.
#[derive(Default)]
struct Written {
    /// The days and the note, as in the hold form.
    typed: Typed,
    /// The editions they do not want.
    unwanted: Vec<InstanceId>,
}

/// Reads the page's form; `None` when a field is unknown or no number.
fn fields(form: Vec<(String, String)>) -> Option<Fields> {
    let mut read = Fields::default();
    let (mut first, mut last) = (String::new(), String::new());
    let (mut note, mut send) = (String::new(), String::new());
    let mut unwanted = Vec::new();
    let mut wanted = Vec::new();
    for (name, value) in form {
        match name.as_str() {
            "csrf" => read.csrf = value,
            "pickup" => read.pickup = value,
            "offered" => unwanted.push(InstanceId(value.parse().ok()?)),
            "edition" => wanted.push(InstanceId(value.parse().ok()?)),
            "first_day" => first = value,
            "last_day" => last = value,
            "note" => note = value,
            "send" => send = value,
            _ => return None,
        }
    }
    unwanted.retain(|offered| !wanted.contains(offered));
    read.written = Written {
        typed: Typed::new(&first, &last, (note, send)),
        unwanted,
    };
    Some(read)
}

/// `POST /conta/reservar/{id}/qualquer-edicao`: the patron asks for any edition.
async fn place(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let Some(form) = fields(form) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let asked = match opened(&state, session.identity.id, viewer(&state, &headers), id).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    let written = form.written;
    let Some((from, until)) = written.typed.read() else {
        return (StatusCode::BAD_REQUEST, "invalid date").into_response();
    };
    let Ok(chosen) = read_pickup(&form.pickup) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // The library's branch, whatever a form left open says. The writer decides it again.
    let Some(pickup) = asked.library_pickup.as_ref().map(|own| own.id).or(chosen) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let work = match &asked.offer {
        Ok(offer) => offer.work,
        Err(AnyEditionRefusal::Off) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return page(&state, &session, asked, None, written),
    };
    let command = CirculationCommand::HoldAnyEdition(
        AnyEditionHold {
            patron: session.identity.id,
            work,
            pickup,
            from,
            until,
            note: Some(written.typed.note.clone()),
            at: now(&state),
            by_patron: true,
            without: written.unwanted.clone(),
            send: None,
        }
        .sent_by(written.typed.sending().as_ref()),
    );
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        // The same form sent twice: the request is already there.
        Ok(
            Ok(_)
            | Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::AlreadySent))),
        ) => Redirect::to("/conta?aviso=pedido#holds-title").into_response(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
            page(&state, &session, asked, Some(&refusal), written)
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Fields of a button that only needs the token.
#[derive(Deserialize)]
struct Token {
    csrf: String,
}

/// `POST /conta/reservas/{hold}/tirar-edicao`: the patron takes one edition out of their
/// request, which goes on with the others (item 14).
async fn take_out(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<Token>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let command = CirculationCommand::TakeEditionOut(EditionRemoval {
        patron: session.identity.id,
        hold: HoldId(hold),
    });
    let code = match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => "edicao_tirada",
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::SetAside)))) => {
            "reserva_separada"
        }
        // Someone else's hold, one already gone, or one of no request: nothing to tell.
        Ok(Err(CirculationDeskError::Refused(_))) => return Redirect::to("/conta").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    Redirect::to(&format!("/conta?aviso={code}#holds-title")).into_response()
}

#[cfg(test)]
mod tests {
    use elzevir_app::holds::GivingUp;
    use elzevir_domain::hold::Found;

    use super::*;

    fn hold(id: i64, request: Option<i64>, date: &str) -> PatronHold {
        PatronHold {
            comes_from: None,
            volume: None,
            id: HoldId(id),
            instance: InstanceId(id),
            title: "Dom Casmurro".to_owned(),
            barcode: None,
            pickup: "Central".to_owned(),
            placed_on: "2026-12-01".parse().unwrap(),
            priority: 3,
            found: None,
            expires_on: None,
            suspended: None,
            giving_up: GivingUp::Cancel,
            asked_to_cancel: false,
            pickup_may_change: false,
            starts_on: None,
            note: None,
            date: Some(date.to_owned()),
            request: request.map(RequestId),
        }
    }

    #[test]
    fn a_request_is_one_row_until_an_edition_is_set_aside() {
        let t = I18n::english().unwrap();
        let mut holds = [
            hold(1, None, "1998"),
            hold(2, Some(7), "2005"),
            hold(3, None, "1970"),
            hold(4, Some(7), "2019"),
        ];
        let shown = rows(&t, &holds, (true, true));
        assert_eq!(
            shown.iter().map(|row| row.id).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        let request = &shown[1];
        assert_eq!(request.status, "Any of 2 editions, the first to come free");
        let editions: Vec<_> = request
            .editions
            .iter()
            .map(|edition| (edition.hold, edition.label.as_str()))
            .collect();
        assert_eq!(
            editions,
            [(2, "Dom Casmurro (2005)"), (4, "Dom Casmurro (2019)")]
        );

        holds[3].found = Some(Found::Waiting);
        let shown = rows(&t, &holds, (true, true));
        assert_eq!(
            shown.iter().map(|row| row.id).collect::<Vec<_>>(),
            [1, 4, 3]
        );
        assert!(shown[1].editions.is_empty());
    }
}
