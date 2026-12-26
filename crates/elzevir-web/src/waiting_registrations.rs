// SPDX-License-Identifier: GPL-3.0-or-later
//! The registrations patrons made on the OPAC that wait for the staff: their part of the
//! staff list, their count, and accepting one
//! (docs/specs/opac/patron-account.md, items 40a to 40c; task W2-24).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{PatronCommand, PatronDeskError};
use elzevir_app::self_registration::{WAITING_PAGE, WaitingPage};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_web_templates::{PendingChip, RegistrationView, RegistrationsView};
use serde::Deserialize;

use crate::AppState;
use crate::circulation::refused;
use crate::desk_registration::{after_saving, opens_record, patron_url};
use crate::patron_form::manages;
use crate::patrons::{failed, full_name, open, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The staff list of what patrons sent and that waits (item 51).
pub(crate) const LIST: &str = "/equipe/leitores/alteracoes";

/// The registrations of one page of the list; `None` while the library does not take
/// registrations on the OPAC, and for who does not edit patrons (items 40a and 51).
///
/// # Errors
/// The answer when storage fails.
pub(crate) async fn view(
    state: &AppState,
    session: &ActiveSession,
    page: usize,
) -> Result<Option<RegistrationsView>, Response> {
    if !manages(session) {
        return Ok(None);
    }
    let (Some(registration), Some(desk), Some(waiting)) = (
        state.registration.clone(),
        state.patrons.clone(),
        crate::patron_registration::waiting_category(state).await,
    ) else {
        return Ok(None);
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let first = registration
            .patrons
            .waiting_patrons(actor, waiting, offset(page))
            .ok()?;
        let last = pages(first.total);
        // A page past the end shows the last one.
        let (found, page) = if page > last {
            let found = registration
                .patrons
                .waiting_patrons(actor, waiting, offset(last))
                .ok()?;
            (found, last)
        } else {
            (first, page)
        };
        Some((found, page, desk.categories().ok()?))
    })
    .await;
    let Ok(Some((found, page, categories))) = read else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    // Accepting a registration is a change of category.
    let categories = crate::enrolment_fee::charged_on_change(state, categories)
        .await
        .into_iter()
        .filter(|category| category.id != waiting)
        .map(|category| {
            let t = &state.inner.i18n;
            let name = crate::enrolment_fee::beside(t, category.name, category.fee);
            (category.id.0, name)
        })
        .collect();
    Ok(Some(section(state, session, found, page, categories)))
}

fn section(
    state: &AppState,
    session: &ActiveSession,
    found: WaitingPage,
    page: usize,
    categories: Vec<(i64, String)>,
) -> RegistrationsView {
    let t = &state.inner.i18n;
    let opens_record = opens_record(state, session);
    let first = u64::try_from(offset(page)).unwrap_or(u64::MAX);
    let listed = u64::try_from(found.rows.len()).unwrap_or(u64::MAX);
    let summary = match (found.total, found.total > listed) {
        (0, _) => t.get("registrations-none"),
        (total, false) => t.get_numbers("registrations-found", &[("count", total)]),
        (total, true) => t.get_numbers(
            "registrations-found-page",
            &[
                ("first", first.saturating_add(1)),
                ("last", first.saturating_add(listed)),
                ("total", total),
            ],
        ),
    };
    RegistrationsView {
        summary,
        page,
        previous_url: (page > 1).then(|| page_url(page - 1)),
        next_url: (page < pages(found.total)).then(|| page_url(page + 1)),
        rows: found
            .rows
            .into_iter()
            .map(|row| RegistrationView {
                id: row.patron.0,
                url: patron_url(row.patron, opens_record),
                name: full_name(&row.surname, row.first_name.as_deref()),
                cardnumber: row.cardnumber,
                branch: row.branch,
                enrolled: shown(t, row.enrolled),
            })
            .collect(),
        categories,
    }
}

/// How many patrons are skipped before `page`, counted from 1.
fn offset(page: usize) -> usize {
    page.saturating_sub(1).saturating_mul(WAITING_PAGE)
}

/// How many pages `total` registrations fill, at least one.
fn pages(total: u64) -> usize {
    usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(WAITING_PAGE)
        .max(1)
}

fn page_url(page: usize) -> String {
    if page > 1 {
        format!("{LIST}?pagina={page}")
    } else {
        LIST.to_owned()
    }
}

/// How many registrations wait, as the list shows them; `None` when they cannot be read or
/// the library does not take them (item 40b).
pub(crate) async fn opening_count(state: &AppState, session: &ActiveSession) -> Option<u64> {
    let registration = state.registration.clone()?;
    let waiting = crate::patron_registration::waiting_category(state).await?;
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || registration.patrons.waiting_count(actor, waiting).ok())
        .await
        .ok()
        .flatten()
}

/// The counts of the list on the Patrons card of the staff home, for those who may open it
/// (interface §22 item 14); a count of zero, or one that cannot be read, is left out.
pub(crate) async fn home_chips(state: &AppState, session: &ActiveSession) -> Vec<PendingChip> {
    if !crate::patron_details::reviews_requests(state, session) {
        return Vec::new();
    }
    let edits = crate::staff_bar::manages_patrons(state, session);
    let erases = crate::patron_erasure::answers(state, session);
    let actor = session.identity.id;
    let work = match state.pending.clone() {
        Some(reader) => tokio::task::spawn_blocking(move || reader.patrons_work(actor).ok())
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let registrations = if edits {
        opening_count(state, session).await
    } else {
        None
    };
    [
        ("hub-pending-self-registrations", registrations),
        (
            "hub-pending-detail-requests",
            work.filter(|_| edits).map(|work| work.detail_requests),
        ),
        (
            "hub-pending-erasure-requests",
            work.filter(|_| erases).map(|work| work.erasure_requests),
        ),
    ]
    .into_iter()
    .filter_map(|(key, count)| Some((key, count.filter(|count| *count > 0)?)))
    .map(|(key, count)| PendingChip {
        module: "hub-patrons",
        text: state.inner.i18n.get_numbers(key, &[("count", count)]),
        href: Some(LIST.to_owned()),
    })
    .collect()
}

/// The form of one registration.
#[derive(Deserialize)]
pub(crate) struct AcceptForm {
    csrf: String,
    /// The category chosen.
    category: Option<i64>,
    /// The page of the list the form was on.
    pagina: Option<usize>,
}

/// `POST /equipe/leitores/{id}/autocadastro`: accepts the registration into the category
/// chosen and opens the patron (item 40c).
pub(crate) async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AcceptForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(waiting) = crate::patron_registration::waiting_category(&state).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(category) = form.category else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let patron = PatronId(id);
    let command = EnrolmentCommand::AcceptRegistration {
        patron,
        waiting,
        category: PatronCategoryId(category),
    };
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || desk.apply(actor, PatronCommand::Enrolment(command)))
            .await;
    match outcome {
        Ok(Ok(_)) => after_saving(&state, &session, patron),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            crate::patron_details::list(
                &state,
                &headers,
                form.pagina.unwrap_or(1),
                vec![refused(state.inner.i18n.get(refusal.message_key()))],
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_holds_fifty_and_there_is_always_one() {
        assert_eq!([pages(0), pages(50), pages(51)], [1, 1, 2]);
        assert_eq!([offset(0), offset(1), offset(3)], [0, 0, 100]);
        assert_eq!(page_url(1), LIST);
        assert_eq!(page_url(2), "/equipe/leitores/alteracoes?pagina=2");
    }
}
