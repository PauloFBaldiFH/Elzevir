// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a patron's guarantors (docs/specs/circulation/guarantors.md, items 3, 4
//! and 6).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{
    PatronCommand, PatronDesk, PatronDeskError, PatronQuery, PatronRefusal,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use elzevir_domain::guarantor::{Guarantor, GuarantorRefusal, GuarantorView, MAX_GUARANTORS};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacGuarantorView, StaffPatronGuarantors};
use serde::Deserialize;

use crate::opac_account::view_fields;
use crate::patron_form::manages;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// What the page shows: the rows of patrons, the person outside, and the outcome.
struct Shown {
    rows: Vec<(String, String)>,
    outside: (String, String),
    /// The mark of the guarantors as read.
    read: String,
    saved: bool,
    refused: Option<&'static str>,
}

/// What was sent and refused: the guarantors, or what the patron lets them see with the mark
/// it was read with.
enum Typed {
    Guarantors(Shown),
    View(GuarantorView, String),
}

/// `?salvo=1` after a stored change.
#[derive(Deserialize)]
pub(crate) struct Params {
    salvo: Option<String>,
}

/// `GET /equipe/leitores/{id}/fiadores`.
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<Params>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    page(
        &state,
        &session,
        desk,
        PatronId(id),
        None,
        params.salvo.is_some(),
    )
    .await
}

/// The page with the stored guarantors, or with `typed` and its refusal.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    patron: PatronId,
    typed: Option<(Typed, PatronRefusal)>,
    saved: bool,
) -> Response {
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let stored = desk.patron(patron)?;
        if stored.is_some() {
            // The page shows the person and theirs, so it is an opening of the record, which
            // the writer refuses for a patron the account does not see.
            desk.apply(actor, PatronCommand::View(patron))?;
        }
        Ok::<_, PatronDeskError>((stored, desk.relationships()?))
    })
    .await;
    let (stored, mut relationships) = match read {
        Ok(Ok((Some(stored), relationships))) => (stored, relationships),
        Ok(Ok((None, _))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    // A relationship that left the list stays on the links that have it (item 1).
    if !relationships.is_empty() {
        for line in &stored.guarantors.guarantors {
            if !line.relationship.is_empty() && !relationships.contains(&line.relationship) {
                relationships.push(line.relationship.clone());
            }
        }
    }
    let (typed, refused) = match typed {
        Some((typed, refusal)) => (Some(typed), Some(refusal.message_key())),
        None => (None, None),
    };
    let (view, view_read) = match &typed {
        Some(Typed::View(view, read)) => (*view, read.clone()),
        _ => (
            stored.guarantors.view,
            ReadMark::of(&stored.guarantors.view).as_str().to_owned(),
        ),
    };
    let shown = if let Some(Typed::Guarantors(shown)) = typed {
        Shown { refused, ..shown }
    } else {
        let lines = &stored.guarantors.guarantors;
        let rows = lines
            .iter()
            .filter_map(|line| {
                line.cardnumber
                    .clone()
                    .map(|card| (card, line.relationship.clone()))
            })
            .collect();
        let outside = lines
            .iter()
            .find(|line| line.patron.is_none())
            .map(|line| (line.name.clone(), line.relationship.clone()))
            .unwrap_or_default();
        Shown {
            rows,
            outside,
            read: stored.guarantors.mark().as_str().to_owned(),
            saved,
            refused,
        }
    };
    let mut rows = shown.rows;
    rows.resize(MAX_GUARANTORS, (String::new(), String::new()));
    let name = match stored.fields.called() {
        Some(first) => format!("{first} {}", stored.fields.surname),
        None => stored.fields.surname.clone(),
    };
    let mut response = render(&StaffPatronGuarantors {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        id: patron.0,
        name,
        rows: rows
            .into_iter()
            .enumerate()
            .map(|(index, (card, chosen))| (index, card, chosen))
            .collect(),
        outside: shown.outside,
        relationships,
        saved: shown.saved,
        refused: shown.refused,
        view: OpacGuarantorView {
            checkouts: view.checkouts,
            fines: view.fines,
        },
        read: shown.read,
        view_read,
    });
    if refused.is_some() && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The posted rows and outside person, as typed.
fn typed(fields: &[(String, String)]) -> Shown {
    let value = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.trim().to_owned())
            .unwrap_or_default()
    };
    Shown {
        rows: (0..MAX_GUARANTORS)
            .map(|index| {
                (
                    value(&format!("card.{index}")),
                    value(&format!("rel.{index}")),
                )
            })
            .filter(|(card, _)| !card.is_empty())
            .collect(),
        outside: (value("outside_name"), value("outside_rel")),
        read: value("read"),
        saved: false,
        refused: None,
    }
}

/// The guarantors `shown` names for `patron`, each card number found among the ones they
/// have or the patrons `actor` sees; `Err` when a card number is no such patron's.
fn guarantors(
    desk: &dyn PatronDesk,
    actor: StaffId,
    patron: PatronId,
    shown: &Shown,
) -> Result<Vec<Guarantor>, PatronDeskError> {
    // One who already answers for the patron stays, whatever branch they are of
    // (docs/specs/operations/staff-profiles.md, item 42b).
    let linked = desk.guarantors(patron)?.guarantors;
    let mut found = Vec::with_capacity(shown.rows.len() + 1);
    for (card, relationship) in &shown.rows {
        let kept = linked
            .iter()
            .find(|line| line.cardnumber.as_deref() == Some(card))
            .and_then(|line| line.patron);
        let guarantor = match (kept, PatronQuery::parse(card)) {
            (Some(kept), _) => Some(kept),
            (None, Some(query)) => desk
                .search(actor, &query)?
                .into_iter()
                .find(|row| row.cardnumber == *card)
                .map(|row| row.id),
            (None, None) => None,
        }
        .ok_or(PatronDeskError::Refused(PatronRefusal::Guarantors(
            GuarantorRefusal::UnknownGuarantor,
        )))?;
        found.push(Guarantor::Patron {
            patron: guarantor,
            relationship: relationship.clone(),
        });
    }
    let (name, relationship) = &shown.outside;
    if !name.is_empty() {
        found.push(Guarantor::Outside {
            name: name.clone(),
            relationship: relationship.clone(),
        });
    }
    Ok(found)
}

/// `POST /equipe/leitores/{id}/fiadores`.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let shown = typed(&fields);
    let actor = session.identity.id;
    let patron = PatronId(id);
    let writer = Arc::clone(&desk);
    let Ok((shown, outcome)) = tokio::task::spawn_blocking(move || {
        let outcome = guarantors(writer.as_ref(), actor, patron, &shown).and_then(|guarantors| {
            let read = ReadMark::sent(&shown.read);
            writer.apply(
                actor,
                PatronCommand::SetGuarantors {
                    patron,
                    guarantors,
                    read,
                },
            )
        });
        (shown, outcome)
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match outcome {
        Ok(_) => Redirect::to(&format!("/equipe/leitores/{id}/fiadores?salvo=1")).into_response(),
        Err(PatronDeskError::Refused(refusal)) => {
            page(
                &state,
                &session,
                desk,
                patron,
                Some((Typed::Guarantors(shown), refusal)),
                false,
            )
            .await
        }
        Err(error) => failed(&error),
    }
}

/// `POST /equipe/leitores/{id}/fiadores/visao`: what the patron lets their guarantors see,
/// set by the staff (guarantors.md, item 13; Koha: `AllowStaffToSetCheckoutsVisibilityForGuarantor`).
pub(crate) async fn set_view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (csrf, view) = view_fields(&fields);
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let patron = PatronId(id);
    let sent = fields.iter().find(|(name, _)| name == "read");
    let sent = sent.map_or_else(String::new, |(_, mark)| mark.clone());
    let command = PatronCommand::SetGuarantorView {
        patron,
        view,
        read: ReadMark::sent(&sent),
    };
    let writer = Arc::clone(&desk);
    let outcome = tokio::task::spawn_blocking(move || writer.apply(actor, command)).await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/leitores/{id}/fiadores?salvo=1#guarantor-view-title"
        ))
        .into_response(),
        Ok(Err(PatronDeskError::Refused(refusal @ PatronRefusal::FormStale))) => {
            let typed = (Typed::View(view, sent), refusal);
            page(&state, &session, desk, patron, Some(typed), false).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
