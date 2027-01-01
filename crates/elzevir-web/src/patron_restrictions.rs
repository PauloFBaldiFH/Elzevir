// SPDX-License-Identifier: GPL-3.0-or-later
//! The restrictions the staff place on a patron: the page that lists, places and lifts
//! them, and the register of their types (docs/specs/circulation/suspension.md, items 14
//! to 24).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::restrictions::{
    LiftManualRestriction, RestrictPatron, RestrictionId, RestrictionRefusal,
    RestrictionTypeChange, RestrictionTypeId, StaffRestrictionCommand,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, Notice, RestrictionTyped, StaffPatronRestrictions, StaffRestrictionTypes,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{
    Opened, back_office, now, ok, open, refusal_notices, refused, unavailable,
};
use crate::patron_situation::restriction_rows;
use crate::patrons::{failed, full_name};
use crate::security::{sending, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The desks, for who operates the desk and manages restrictions (item 22).
fn restricting(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if opened.0.identity.can(Permission::ManageRestrictions) {
        Ok(opened)
    } else {
        Err(Box::new(crate::refusal::lacks(&[
            Permission::ManageRestrictions,
        ])))
    }
}

/// What the page says besides the restrictions: the outcome of a change, and what was typed
/// in a form that was refused.
#[derive(Default)]
struct Said {
    notices: Vec<Notice>,
    lifting: Option<(i64, String)>,
    typed: RestrictionTyped,
}

/// The change that went through, in the address the page opens again at.
#[derive(Deserialize)]
pub(crate) struct Params {
    feito: Option<String>,
}

/// `GET /equipe/leitores/{id}/restricoes`.
pub(crate) async fn restrictions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<Params>,
) -> Response {
    let (session, patrons, loans) = match restricting(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let done = match params.feito.as_deref() {
        Some("restrita") => Some("restrictions-placed"),
        Some("retirada") => Some("restrictions-lifted"),
        _ => None,
    };
    let said = Said {
        notices: done.map(|key| ok(t.get(key))).into_iter().collect(),
        ..Said::default()
    };
    page(&state, &session, (patrons, loans), PatronId(id), said).await
}

/// The page of `patron`, whose opening is logged as one of the record is.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    (patrons, loans): (Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    patron: PatronId,
    said: Said,
) -> Response {
    let actor = session.identity.id;
    let today = now(state).date();
    let read = tokio::task::spawn_blocking(move || {
        let Some(stored) = patrons.patron(patron)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(patron))?;
        let held = loans.restrictions(patron, today).map_err(unavailable)?;
        let types = loans.restriction_types().map_err(unavailable)?;
        Ok(Some((stored, held, types)))
    })
    .await;
    let (stored, held, types) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let refusal = said.notices.iter().any(|notice| notice.refused);
    let names = if crate::suspension_reason::names_a_rule(&held) {
        crate::circulation_rules::names(state).await
    } else {
        None
    }
    .unwrap_or_default();
    let mut response = render(&StaffPatronRestrictions {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        id: patron.0,
        name: full_name(&stored.fields.surname, stored.fields.called()),
        notices: said.notices,
        restrictions: restriction_rows(&state.inner.i18n, &held, &names),
        lifting: said.lifting,
        types: types
            .into_iter()
            .map(|kind| (kind.id.0, kind.name))
            .collect(),
        keeps_types: session.identity.can(Permission::CirculationBackOffice),
        typed: RestrictionTyped {
            send: sending(&said.typed.send),
            ..said.typed
        },
        first_end: today
            .tomorrow()
            .map(|day| day.to_string())
            .unwrap_or_default(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Sends `command`; the notices of a refusal, or the answer of a failure.
async fn send(
    loans: &Arc<dyn LoanDesk>,
    actor: StaffId,
    command: StaffRestrictionCommand,
    t: &I18n,
) -> Result<Result<(), Vec<Notice>>, Response> {
    let writer = Arc::clone(loans);
    let done = tokio::task::spawn_blocking(move || {
        writer.circulate(actor, CirculationCommand::StaffRestriction(command))
    })
    .await;
    match done {
        // The same form sent twice: the restriction is already there.
        Ok(
            Ok(_)
            | Err(CirculationDeskError::Refused(CirculationRefusal::Restriction(
                RestrictionRefusal::AlreadySent,
            ))),
        ) => Ok(Ok(())),
        Ok(Err(CirculationDeskError::Refused(refusal))) => Ok(Err(refusal_notices(t, &refusal))),
        Ok(Err(CirculationDeskError::Busy)) => Ok(Err(vec![refused(t.get("circulation-busy"))])),
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            Err(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

/// The form of a new restriction.
#[derive(Deserialize)]
pub(crate) struct PlaceForm {
    csrf: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    until: String,
    #[serde(default)]
    patron_text: String,
    #[serde(default)]
    send: String,
}

impl PlaceForm {
    /// The type and the end as chosen, each `None` when left empty; an error for a value no
    /// browser sends.
    fn chosen(&self) -> Result<(Option<RestrictionTypeId>, Option<Date>), ()> {
        let kind = match self.kind.trim() {
            "" => None,
            kind => Some(RestrictionTypeId(kind.parse().map_err(|_| ())?)),
        };
        let until = match self.until.trim() {
            "" => None,
            until => Some(until.parse().map_err(|_| ())?),
        };
        Ok((kind, until))
    }
}

/// `POST /equipe/leitores/{id}/restricoes/nova` (item 15).
///
/// Koha: `members/mod_debarment.pl`
pub(crate) async fn place(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<PlaceForm>,
) -> Response {
    let (session, patrons, loans) = match restricting(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok((kind, until)) = form.chosen() else {
        return (StatusCode::BAD_REQUEST, "unknown type or day").into_response();
    };
    let patron = PatronId(id);
    let command = StaffRestrictionCommand::Place(RestrictPatron {
        patron,
        kind,
        reason: form.reason.clone(),
        patron_text: (!form.patron_text.trim().is_empty()).then(|| form.patron_text.clone()),
        until,
        at: now(&state),
        send: SendId::parse(&form.send),
    });
    match send(&loans, session.identity.id, command, &state.inner.i18n).await {
        Ok(Ok(())) => Redirect::to(&format!("/equipe/leitores/{id}/restricoes?feito=restrita"))
            .into_response(),
        Ok(Err(notices)) => {
            let said = Said {
                notices,
                typed: RestrictionTyped {
                    kind: kind.map(|kind| kind.0),
                    reason: form.reason,
                    until: form.until,
                    patron_text: form.patron_text,
                    send: form.send,
                },
                ..Said::default()
            };
            page(&state, &session, (patrons, loans), patron, said).await
        }
        Err(response) => response,
    }
}

/// The form that lifts one restriction.
#[derive(Deserialize)]
pub(crate) struct LiftForm {
    csrf: String,
    #[serde(default)]
    reason: String,
}

/// `POST /equipe/leitores/{id}/restricoes/{restriction}/retirar` (item 18).
pub(crate) async fn lift(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, restriction)): Path<(i64, i64)>,
    Form(form): Form<LiftForm>,
) -> Response {
    let (session, patrons, loans) = match restricting(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let command = StaffRestrictionCommand::Lift(LiftManualRestriction {
        patron,
        restriction: RestrictionId(restriction),
        reason: form.reason.clone(),
    });
    match send(&loans, session.identity.id, command, &state.inner.i18n).await {
        Ok(Ok(())) => Redirect::to(&format!("/equipe/leitores/{id}/restricoes?feito=retirada"))
            .into_response(),
        Ok(Err(notices)) => {
            let said = Said {
                notices,
                lifting: Some((restriction, form.reason)),
                ..Said::default()
            };
            page(&state, &session, (patrons, loans), patron, said).await
        }
        Err(response) => response,
    }
}

/// The register of types, with the notices of the last change (item 24).
async fn types_page(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(types)) = tokio::task::spawn_blocking(move || loans.restriction_types()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffRestrictionTypes {
        t,
        csrf: &session.csrf,
        notices,
        total: t.get_numbers(
            "restriction-types-total",
            &[("count", u64::try_from(types.len()).unwrap_or(u64::MAX))],
        ),
        types: types
            .into_iter()
            .map(|kind| (kind.id.0, kind.name))
            .collect(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/restricoes`.
pub(crate) async fn types(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match back_office(&state, &headers) {
        Ok((session, _, loans)) => types_page(&state, &session, loans, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A type added, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct TypeForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

/// `POST /equipe/circulacao/restricoes`.
pub(crate) async fn change_type(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<TypeForm>,
) -> Response {
    let (session, _, loans) = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let change = match (form.id.map(RestrictionTypeId), form.remove.is_some()) {
        (Some(id), true) => RestrictionTypeChange::Remove { id },
        (Some(id), false) => RestrictionTypeChange::Rename {
            id,
            name: form.name,
        },
        (None, false) => RestrictionTypeChange::Add { name: form.name },
        (None, true) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let t = &state.inner.i18n;
    let command = StaffRestrictionCommand::ChangeType(change);
    let notices = match send(&loans, session.identity.id, command, t).await {
        Ok(Ok(())) => vec![ok(t.get("restriction-types-saved"))],
        Ok(Err(notices)) => notices,
        Err(response) => return response,
    };
    types_page(&state, &session, loans, notices).await
}
