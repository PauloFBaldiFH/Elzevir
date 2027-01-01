// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own ended holds on the OPAC account
//! (docs/specs/opac/patron-account.md, items 75 to 77): shown only while the patron keeps
//! a reading history, a page at a time, never stored by a cache.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_account::{EndedHold, EndedHoldsPage, HoldEnd};
use elzevir_web_templates::{HistoryLoan, I18n, OpacEndedHolds};
use serde::Deserialize;

use crate::opac_reading_history::kept_from;
use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// Query string of `/conta/reservas/historico`.
#[derive(Deserialize)]
pub(crate) struct EndedHoldsParams {
    /// The page, from 1; anything else reads as the first.
    pagina: Option<String>,
}

/// `GET /conta/reservas/historico` (spec, items 75 to 77). Without the patron's consent
/// the page does not exist.
///
/// Koha: `opac/opac-holdshistory.pl`.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<EndedHoldsParams>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let patron = session.identity.id;
    let page = params
        .pagina
        .as_deref()
        .and_then(|page| page.parse().ok())
        .unwrap_or(1);
    let from = kept_from(today(&state), state.inner.config.reading_history_days);
    let read = tokio::task::spawn_blocking(move || accounts.ended_holds(patron, page, from)).await;
    match read {
        Ok(Ok(Some(holds))) => no_store(render(&view(&state.inner.i18n, &holds))),
        // No consent now, or the patron is gone: as any address the OPAC does not have.
        Ok(Ok(None)) => no_store(crate::opac::not_found(&state)),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The address of `page`.
fn url(page: usize) -> String {
    format!("/conta/reservas/historico?pagina={page}")
}

fn view<'a>(t: &'a I18n, holds: &EndedHoldsPage) -> OpacEndedHolds<'a> {
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let pages = holds.pages();
    let page = holds.page;
    OpacEndedHolds {
        t,
        count: t.get_numbers("opac-ended-holds-count", &[("count", number(holds.total))]),
        page_text: t.get_numbers(
            "opac-history-page",
            &[("page", number(page)), ("pages", number(pages))],
        ),
        first: (page - 1)
            .saturating_mul(elzevir_app::patron_account::HISTORY_PAGE)
            .saturating_add(1),
        holds: holds.holds.iter().map(|hold| line(t, hold)).collect(),
        previous: (page > 1).then(|| url(page - 1)),
        next: (page < pages).then(|| url(page + 1)),
    }
}

/// How `end` reads (item 76).
fn end_text(t: &I18n, end: &HoldEnd) -> String {
    match end {
        HoldEnd::PickedUp => t.get("opac-ended-holds-picked-up"),
        HoldEnd::Cancelled(None) => t.get("opac-ended-holds-cancelled"),
        HoldEnd::Cancelled(Some(reason)) => {
            t.get_with("opac-ended-holds-cancelled-for", "reason", reason)
        }
    }
}

fn line(t: &I18n, hold: &EndedHold) -> HistoryLoan {
    HistoryLoan {
        title: hold.title.as_deref().map_or_else(
            || t.get("opac-history-untitled"),
            |title| crate::hold_volume_form::titled(title, hold.volume.as_deref()),
        ),
        author: hold.author.clone(),
        url: hold.record.map(|record| format!("/record/{}", record.0)),
        dates: t.get_texts(
            "opac-ended-holds-line",
            &[
                ("placed", &shown(t, hold.placed)),
                ("ended", &shown(t, hold.ended)),
                ("branch", &hold.pickup),
                ("end", &end_text(t, &hold.end)),
            ],
        ),
    }
}
