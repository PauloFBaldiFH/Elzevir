// SPDX-License-Identifier: GPL-3.0-or-later
//! Who chooses and takes the books (docs/specs/circulation/home-delivery.md, item 8).

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::home_delivery::{
    Helper, HomeDeliveryCommand, HomeDeliveryError, HomeDeliveryOutput, HomeDeliveryRefusal,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{HomeDeliveryHelpersPage, HomeHelperRow, Notice};
use serde::Deserialize;

use super::{HELPERS, Port, failed, opened, with, words};
use crate::AppState;
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::patrons::today;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// What a person sent.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Typed {
    csrf: String,
    acao: String,
    carteirinha: String,
    escolhe: Option<String>,
    leva: Option<String>,
    ajudante: Option<i64>,
}

/// `GET /equipe/circulacao/entrega-em-casa/ajudantes`.
pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok((session, port)) => {
            let said = notice(&state, &headers, &session, HELPERS);
            page(&state, (&session, &port), said, None).await
        }
        Err(response) => *response,
    }
}

/// The page, with what was typed and refused.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    notice: Option<Notice>,
    typed: Option<Typed>,
) -> Response {
    let (actor, day) = (session.identity.id, today(state));
    let helpers = match with(port, move |port| port.helpers(actor, day)).await {
        Ok(helpers) => helpers,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let warns = typed.is_some();
    let typed = typed.unwrap_or_default();
    let page = HomeDeliveryHelpersPage {
        t,
        csrf: &session.csrf,
        notice,
        card: typed.carteirinha,
        chooses: typed.escolhe.is_some(),
        delivers: typed.leva.is_some(),
        warns,
        total: counted(t, "at-home-helper-count", helpers.len()),
        rows: helpers.into_iter().map(row).collect(),
    };
    answered(&page, warns)
}

fn row(helper: Helper) -> HomeHelperRow {
    HomeHelperRow {
        id: helper.person.patron.0,
        name: helper.person.name,
        card: helper.card,
        chooses: helper.chooses,
        delivers: helper.delivers,
        visits: helper.visits,
    }
}

/// `POST /equipe/circulacao/entrega-em-casa/ajudantes`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let actor = session.identity.id;
    let (adds, done) = match (typed.acao.as_str(), typed.ajudante) {
        ("salvar", _) => {
            let card = typed.carteirinha.clone();
            let helps = (typed.escolhe.is_some(), typed.leva.is_some());
            let done = with(&port, move |port| {
                let holder = port.holder(actor, &card)?;
                let patron = holder.ok_or(HomeDeliveryRefusal::UnknownPatron)?;
                port.change_home_delivery(
                    actor,
                    HomeDeliveryCommand::Help {
                        patron,
                        chooses: helps.0,
                        delivers: helps.1,
                    },
                )
            });
            (true, done.await)
        }
        ("tirar", Some(helper)) => {
            let command = HomeDeliveryCommand::StopHelping {
                patron: PatronId(helper),
            };
            let done = with(&port, move |port| port.change_home_delivery(actor, command));
            (false, done.await)
        }
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    match done {
        Ok(HomeDeliveryOutput::HelpsNoMore { visits, .. }) => {
            let said = t.get_numbers("at-home-helper-removed", &[("visits", visits)]);
            go(&state, (&headers, &session), HELPERS, ok(said))
        }
        Ok(_) => {
            let said = ok(t.get("at-home-helper-saved"));
            go(&state, (&headers, &session), HELPERS, said)
        }
        Err(HomeDeliveryError::Refused(refusal)) => {
            let said = Some(refused(words::said(t, refusal)));
            page(&state, (&session, &port), said, adds.then_some(typed)).await
        }
        Err(error) => failed(&error),
    }
}
