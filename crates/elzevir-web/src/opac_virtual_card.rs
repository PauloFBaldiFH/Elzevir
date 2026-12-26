// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's card on a telephone (docs/specs/opac/virtual-card.md) and what their loans
//! would have cost (docs/specs/opac/patron-account.md, item 72a).

use std::fmt::Write as _;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_domain::card_design::QR_QUIET_ZONE;
use elzevir_domain::opac_policy::SavingsPages;
use elzevir_domain::patron::{PatronId, is_expired};
use elzevir_domain::symbology::{CardDrawing, QUIET_ZONE};
use elzevir_web_templates::{CardImage, OpacVirtualCard};

use crate::opac_reading_history::kept_from;
use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// The address of the card.
pub(crate) const PAGE: &str = "/conta/cartao";
/// Height of the bars, in modules.
const BARS: u32 = 60;

/// The route of the card.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PAGE, get(card))
}

/// `GET /conta/cartao`.
///
/// Koha: `opac/opac-virtual-card.pl`.
async fn card(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Ok(offers) = crate::policy_in_force::read_opac(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(accounts) = state
        .accounts
        .clone()
        .filter(|_| offers.virtual_card().value)
    else {
        return no_store(crate::opac::not_found(&state));
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar?voltar=/conta/cartao").into_response();
    };
    let patron = session.identity.id;
    let account = match tokio::task::spawn_blocking(move || accounts.account(patron)).await {
        Ok(Ok(Some(account))) => account,
        // The patron was removed while signed in.
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let code = offers.virtual_card_code().value.draw(&account.cardnumber);
    no_store(render(&OpacVirtualCard {
        t,
        code: code.as_ref().map(image),
        name: account.name,
        cardnumber: account.cardnumber,
        branch_name: account.branch_name,
        expires: shown(t, account.expires),
        ended: is_expired(account.expires, today(&state)),
    }))
}

/// `drawing` with its quiet zone, a module a unit.
fn image(drawing: &CardDrawing) -> CardImage {
    let mut path = String::new();
    let mut dark = |x: u32, y: u32, width: u32, height: u32| {
        // Writing to a `String` never fails.
        let _infallible = write!(path, "M{x} {y}h{width}v{height}h-{width}z");
    };
    match drawing {
        CardDrawing::Bars(widths) => {
            let mut x = QUIET_ZONE;
            for (place, width) in widths.iter().enumerate() {
                let width = u32::from(*width);
                if place % 2 == 0 {
                    dark(x, 0, width, BARS);
                }
                x += width;
            }
            CardImage {
                width: x + QUIET_ZONE,
                height: BARS,
                path,
                square: false,
            }
        }
        CardDrawing::Squares(code) => {
            for (row, column, length) in code.runs() {
                dark(column + QR_QUIET_ZONE, row + QR_QUIET_ZONE, length, 1);
            }
            let side = code.side + 2 * QR_QUIET_ZONE;
            CardImage {
                width: side,
                height: side,
                path,
                square: true,
            }
        }
    }
}

/// What the loans of `patron` would have cost, for a page the library chose; nothing where
/// it did not, when the sum is zero, or when it cannot be read: the page serves without it.
pub(crate) async fn savings(
    state: &AppState,
    patron: PatronId,
    on: fn(SavingsPages) -> bool,
) -> Option<String> {
    let offers = crate::policy_in_force::read_opac(state).await.ok()?;
    let accounts = state
        .accounts
        .clone()
        .filter(|_| on(offers.savings().value))?;
    let from = kept_from(today(state), state.inner.config.reading_history_days);
    let sum = tokio::task::spawn_blocking(move || accounts.savings(patron, from))
        .await
        .ok()?
        .ok()?;
    let t = &state.inner.i18n;
    (sum.0 > 0).then(|| {
        let amount = crate::circulation::money(t, sum);
        t.get_with("opac-savings", "amount", &amount)
    })
}
