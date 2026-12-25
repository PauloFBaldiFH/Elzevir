// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions about a patron (docs/specs/interface/assistant.md, items 2.12 and 5.6): the
//! search of the panel, which no model sees, and the card, which the conversation only
//! points to.

use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::assistant::{PatronShown, Shown};
use elzevir_app::patrons::{PatronPage, PatronQuery};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{AssistantPatronCard, AssistantPatronList, AssistantPatronRow, I18n};

use super::{Opened, gone, open};
use crate::circulation::money;
use crate::patrons::{full_name, shown as shown_day};
use crate::session::ActiveSession;
use crate::{AppState, patron_situation, render};

/// Patrons the panel shows for one search.
const SHOWN: usize = 6;
/// Longest text searched, in characters.
const MAX_TEXT: usize = 200;

/// Whether this conversation accepts questions about patrons from this person.
pub(super) fn accepted(state: &AppState, opened: &Opened) -> bool {
    refusal(state, opened).is_none()
}

/// Why a question about a patron is not accepted from this person, if it is not.
fn refusal(state: &AppState, opened: &Opened) -> Option<(StatusCode, &'static str)> {
    if !opened.host.patrons() || state.patrons.is_none() || state.loans.is_none() {
        return Some((StatusCode::CONFLICT, "assistant-patrons-off"));
    }
    let may = opened.asker.identity.can(Permission::OperateDesk);
    (!may).then_some((StatusCode::FORBIDDEN, "assistant-failed-patrons"))
}

/// Refuses a question about a patron that this person or this library may not ask.
pub(super) fn check(state: &AppState, opened: &Opened) -> Result<(), Box<Response>> {
    match refusal(state, opened) {
        Some((status, key)) => Err(gone(state, status, key).into()),
        None => Ok(()),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sought {
    busca: String,
}

/// `POST /equipe/ia/assistente/leitores`: the patrons a text names, for the person to
/// choose one. In the body of the request, so that no address holds what was typed.
pub(super) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sought): Form<Sought>,
) -> Response {
    let opened = open(&state, &headers).and_then(|opened| {
        check(&state, &opened)?;
        Ok(opened.asker.identity.id)
    });
    let (desk, actor) = match opened {
        Ok(actor) => (state.patrons.clone(), actor),
        Err(response) => return *response,
    };
    let unavailable = || {
        gone(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "assistant-lost-patrons",
        )
    };
    let Some(desk) = desk else {
        return unavailable();
    };
    let text: String = sought.busca.chars().take(MAX_TEXT).collect();
    let query = PatronQuery::parse(&text);
    let page = match query.clone() {
        None => PatronPage::default(),
        Some(query) => {
            match tokio::task::spawn_blocking(move || desk.search_page(actor, &query, 0)).await {
                Ok(Ok(page)) => page,
                _ => return unavailable(),
            }
        }
    };
    let only = match (&query, page.rows.as_slice(), page.total) {
        (Some(query), [only], 1) => only.cardnumber == query.cardnumber || query.cpf.is_some(),
        _ => false,
    };
    let found = usize::try_from(page.total).unwrap_or(usize::MAX);
    render(&AssistantPatronList {
        t: &state.inner.i18n,
        only,
        more: found.saturating_sub(SHOWN),
        rows: page
            .rows
            .into_iter()
            .take(SHOWN)
            .map(|row| AssistantPatronRow {
                id: row.id.0,
                name: full_name(&row.surname, row.first_name.as_deref()),
                cardnumber: row.cardnumber,
                category: row.category_name,
            })
            .collect(),
    })
}

/// `GET /equipe/ia/assistente/leitor/{n}`: a card of this conversation, as it was read.
pub(super) async fn card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<u64>,
) -> Response {
    let find = || {
        let opened = open(&state, &headers)?;
        check(&state, &opened)?;
        let (talk, _) = opened.talk(&state)?;
        Ok::<_, Box<Response>>(talk.and_then(|talk| talk.card(number)))
    };
    match find() {
        Ok(Some(html)) => axum::response::Html(html).into_response(),
        Ok(None) => gone(&state, StatusCode::NOT_FOUND, "assistant-patron-gone"),
        Err(response) => *response,
    }
}

/// The patrons a turn read, the last reading of each.
pub(super) fn read(shown: &[Shown]) -> Vec<PatronShown> {
    let mut patrons: Vec<PatronShown> = Vec::new();
    for one in shown {
        if let Shown::Patron(patron) = one {
            patrons.retain(|other| other.id != patron.id);
            patrons.push((**patron).clone());
        }
    }
    patrons
}

/// The card, with the reasons in the words of the patron's record.
pub(super) async fn draw(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronShown,
) -> Option<String> {
    let t = &state.inner.i18n;
    let (situation, restrictions) = (&patron.situation, &patron.restrictions);
    let situation = patron_situation::shown(state, session, situation, restrictions).await;
    let html = askama::Template::render(&AssistantPatronCard {
        t,
        href: format!("/equipe/leitores/{}", patron.id.0),
        name: full_name(&patron.surname, patron.first_name.as_deref()),
        numbers: numbers(t, &patron),
        cardnumber: patron.cardnumber,
        category: patron.category,
        situation,
        read_at: crate::patrons::clock(t, patron.read_at.time()),
    });
    html.ok()
}

/// What the model received in numbers, in words, and what is owed.
fn numbers(t: &I18n, patron: &PatronShown) -> Vec<String> {
    let of = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let numbers = &patron.numbers;
    let day = |key: &str, day| t.get_with(key, "date", &shown_day(t, day));
    let mut lines = vec![t.get_numbers(
        "assistant-patron-loans",
        &[
            ("loans", of(numbers.loans)),
            ("overdue", of(numbers.overdue)),
        ],
    )];
    lines.extend(
        numbers
            .next_due
            .map(|next| day("assistant-patron-next-due", next)),
    );
    if numbers.holds > 0 {
        lines.push(t.get_numbers(
            "assistant-patron-holds",
            &[
                ("holds", of(numbers.holds)),
                ("ready", of(numbers.holds_ready)),
            ],
        ));
    }
    if patron.owed.0 > 0 {
        lines.push(t.get_with("patron-owes", "amount", &money(t, patron.owed)));
    }
    lines.extend(
        numbers
            .enrolment_ends
            .map(|end| day("assistant-patron-enrolment", end)),
    );
    lines
}
