// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alerts on the OPAC (docs/specs/serials/history-and-alerts.md, items 20 and
//! 21): the button of each subscription that offers them, the confirmation page and the
//! patron's list in their account. Every write is the patron's own.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::serial_alerts::{
    SerialAlertChange, SerialAlertCommand, SerialAlertRefusal, SerialAlerts, SerialAlertsError,
};
use elzevir_app::subscriptions::{Subscription, SubscriptionId, Subscriptions};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{AlertOffer, OpacSerialAlertAsk, OpacSerialAlertRow, OpacSerialAlerts};
use jiff::Timestamp;
use serde::Deserialize;

use crate::circulation::refused;
use crate::own_lists::answered;
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// The patron's alerts (item 21).
const ALERTS: &str = "/conta/avisos-de-fasciculos";
/// The confirmation page, and where it posts (item 20).
const ASK: &str = "/conta/avisos-de-fasciculos/pedir";
/// Where "Stop telling me" posts.
const STOP: &str = "/conta/avisos-de-fasciculos/parar";

/// The alert pages of the patron's account.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(ALERTS, get(page))
        .route(ASK, get(confirm).post(ask))
        .route(STOP, post(stop))
}

/// Who reads a page with subscriptions, as far as their alert buttons go.
#[derive(Clone)]
pub(crate) enum Reader {
    /// The OPAC has no accounts or the server keeps no alerts: no buttons.
    Nobody,
    /// Nobody is signed in.
    Visitor,
    /// A signed-in patron and their form token.
    Patron(PatronId, String),
}

impl Reader {
    /// The reader of this request.
    pub(crate) fn of(state: &AppState, headers: &HeaderMap) -> Self {
        if state.accounts.is_none() || state.serial_alerts.is_none() {
            return Self::Nobody;
        }
        current_patron(state, headers).map_or(Self::Visitor, |session| {
            Self::Patron(session.identity.id, session.csrf)
        })
    }

    /// Whether the page shows this reader's own data, so that no cache keeps it.
    pub(crate) const fn signed_in(&self) -> bool {
        matches!(self, Self::Patron(..))
    }
}

/// The alert buttons of one page: its reader and the subscriptions they asked for.
pub(crate) struct Offers {
    reader: Reader,
    asked: BTreeSet<SubscriptionId>,
}

impl Offers {
    /// The buttons for `reader` among `subscriptions`; the patron's requests are read only
    /// when one of them offers alerts. Unreadable requests show "Tell me" for each, as the
    /// confirmation page then says what the patron has.
    pub(crate) fn read<'a>(
        state: &AppState,
        reader: Reader,
        mut subscriptions: impl Iterator<Item = &'a Subscription>,
    ) -> Self {
        let offered = subscriptions.any(|subscription| subscription.draft.history.offers_alerts);
        let asked = match (&reader, &state.serial_alerts) {
            (Reader::Patron(patron, _), Some(alerts)) if offered => alerts
                .patron_alerts(*patron)
                .map(|requests| {
                    requests
                        .into_iter()
                        .map(|request| request.subscription)
                        .collect()
                })
                .unwrap_or_default(),
            _ => BTreeSet::new(),
        };
        Self { reader, asked }
    }

    /// The button of `subscription` on the page at `back`, when it offers alerts.
    pub(crate) fn offer(&self, subscription: &Subscription, back: &str) -> Option<AlertOffer> {
        if !subscription.draft.history.offers_alerts {
            return None;
        }
        let url = ask_url(subscription.id, back);
        match &self.reader {
            Reader::Nobody => None,
            Reader::Visitor => Some(AlertOffer::SignIn { url }),
            Reader::Patron(_, csrf) if self.asked.contains(&subscription.id) => {
                Some(AlertOffer::Asked {
                    subscription: subscription.id.0,
                    back: back.to_owned(),
                    csrf: csrf.clone(),
                })
            }
            Reader::Patron(..) => Some(AlertOffer::Ask { url }),
        }
    }
}

/// The confirmation page of `subscription`, which leads back to `back`.
fn ask_url(subscription: SubscriptionId, back: &str) -> String {
    let query = serde_urlencoded::to_string([
        ("assinatura", subscription.0.to_string()),
        ("voltar", back.to_owned()),
    ])
    .unwrap_or_default();
    format!("{ASK}?{query}")
}

/// `value` when the patron may be sent back to it: a record page, its issues page or the
/// account's alerts; else the account's alerts, so that the parameter cannot lead away.
fn back_path(value: Option<&str>) -> String {
    let ours = value.filter(|path| {
        *path == ALERTS
            || path.strip_prefix("/record/").is_some_and(|rest| {
                let number = rest.strip_suffix("/issues").unwrap_or(rest);
                !number.is_empty()
                    && number.len() <= 19
                    && number.bytes().all(|b| b.is_ascii_digit())
            })
    });
    ours.unwrap_or(ALERTS).to_owned()
}

/// The ports of the alert pages and the signed-in patron, or the answer that ends the
/// request: 404 while the OPAC has no accounts or the server keeps no subscriptions, the
/// sign-in page that comes back to `here` without a session.
fn open(state: &AppState, headers: &HeaderMap, here: &str) -> Result<Opened, Box<Response>> {
    let ports = match (&state.accounts, &state.serial_alerts, &state.subscriptions) {
        (Some(_), Some(alerts), Some(subscriptions)) => Ports {
            alerts: Arc::clone(alerts),
            subscriptions: Arc::clone(subscriptions),
        },
        _ => return Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(sign_in_then(here)));
    };
    Ok((session, ports))
}

/// The signed-in patron and the ports.
type Opened = (Live<PatronIdentity>, Ports);

/// What the alert pages read and write.
#[derive(Clone)]
struct Ports {
    alerts: Arc<dyn SerialAlerts>,
    subscriptions: Arc<dyn Subscriptions>,
}

/// Query string and form of the confirmation page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct AskParams {
    /// The subscription.
    #[serde(default)]
    assinatura: Option<String>,
    /// Where the patron goes back to.
    #[serde(default)]
    voltar: Option<String>,
    /// The form token, on a post.
    #[serde(default)]
    csrf: Option<String>,
}

impl AskParams {
    /// The subscription asked for.
    fn subscription(&self) -> Option<SubscriptionId> {
        self.assinatura
            .as_deref()
            .and_then(|value| value.trim().parse().ok())
            .map(SubscriptionId)
    }
}

/// What the confirmation page shows of a subscription.
struct Asking {
    title: String,
    library: String,
    instance: i64,
    offered: bool,
    asked: bool,
}

/// The subscription and whether the patron asked for it; `None` when it does not exist or
/// the OPAC does not show its record (item 13).
fn asking(
    state: &AppState,
    ports: &Ports,
    patron: PatronId,
    id: SubscriptionId,
) -> Result<Option<Asking>, ()> {
    let Some(subscription) = ports.subscriptions.subscription(id).map_err(drop)? else {
        return Ok(None);
    };
    let instance = subscription.draft.instance;
    let shown = state
        .inner
        .opac
        .catalog
        .instance(instance)
        .map_err(drop)?
        .is_some_and(|instance| !instance.opac_hidden);
    let heading = ports.subscriptions.heading(instance).map_err(drop)?;
    let (true, Some(heading)) = (shown, heading) else {
        return Ok(None);
    };
    let codes = state.inner.opac.catalog.codes().map_err(drop)?;
    let asked = ports
        .alerts
        .patron_alerts(patron)
        .map_err(drop)?
        .iter()
        .any(|request| request.subscription == id);
    Ok(Some(Asking {
        title: heading.title,
        library: codes.branch(subscription.draft.branch).to_owned(),
        instance: instance.0,
        offered: subscription.draft.history.offers_alerts,
        asked,
    }))
}

/// The confirmation page of `params` with `refusal`; 404 for a subscription the OPAC does
/// not show.
async fn ask_page(
    state: &AppState,
    (session, ports): &Opened,
    params: &AskParams,
    refusal: Option<SerialAlertRefusal>,
) -> Response {
    let Some(id) = params.subscription() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let reading = (state.clone(), ports.clone(), session.identity.id);
    let read =
        tokio::task::spawn_blocking(move || asking(&reading.0, &reading.1, reading.2, id)).await;
    let found = match read {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(())) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    // A subscription that stopped offering alerts says so, as the command would refuse it.
    let refusal = refusal
        .or_else(|| (!found.offered && !found.asked).then_some(SerialAlertRefusal::NotOffered(id)));
    let page = render(&OpacSerialAlertAsk {
        t,
        csrf: &session.csrf,
        notice: refusal.map(|reason| refused(t.get(reason.message_key()))),
        subscription: id.0,
        title: found.title,
        library: found.library,
        record_url: format!("/record/{}", found.instance),
        back: back_path(params.voltar.as_deref()),
        asked: found.asked,
        offered: found.offered,
    });
    answered(page, refusal.is_some())
}

/// `GET /conta/avisos-de-fasciculos/pedir?assinatura=…&voltar=…`: asks the patron to
/// confirm, after signing in (item 20). Koha: `opac-alert-subscribe.pl`.
pub(crate) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<AskParams>,
) -> Response {
    let Some(id) = params.subscription() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let here = ask_url(id, &back_path(params.voltar.as_deref()));
    let opened = match open(&state, &headers, &here) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    ask_page(&state, &opened, &params, None).await
}

/// Sends `change` as the patron of `session`.
async fn send(
    ports: &Ports,
    session: &Live<PatronIdentity>,
    change: SerialAlertChange,
) -> Result<(), SerialAlertsError> {
    let command = SerialAlertCommand {
        patron: session.identity.id,
        change,
        at: Timestamp::now(),
    };
    let alerts = Arc::clone(&ports.alerts);
    tokio::task::spawn_blocking(move || alerts.change_alerts(command, None))
        .await
        .unwrap_or_else(|error| Err(SerialAlertsError::Unavailable(error.to_string())))
        .map(drop)
}

/// The session and ports of a posted form, or the answer that ends it: as [`open`], and
/// 403 for a form without the patron's token, 400 without a subscription.
fn posted(
    state: &AppState,
    headers: &HeaderMap,
    params: &AskParams,
) -> Result<(Opened, SubscriptionId), Box<Response>> {
    let opened = open(state, headers, ALERTS)?;
    if !tokens_match(params.csrf.as_deref().unwrap_or(""), &opened.0.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let Some(id) = params.subscription() else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    Ok((opened, id))
}

/// `POST /conta/avisos-de-fasciculos/pedir`: makes the request, then goes back to the
/// page the patron came from (items 20 and 23); a refusal shows on the confirmation page.
pub(crate) async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(params): Form<AskParams>,
) -> Response {
    let (opened, id) = match posted(&state, &headers, &params) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    match send(&opened.1, &opened.0, SerialAlertChange::Ask(id)).await {
        Ok(()) => Redirect::to(&back_path(params.voltar.as_deref())).into_response(),
        Err(SerialAlertsError::Refused(refusal)) => {
            ask_page(&state, &opened, &params, Some(refusal)).await
        }
        Err(SerialAlertsError::Busy | SerialAlertsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// `POST /conta/avisos-de-fasciculos/parar`: stops the request, then goes back to the
/// page the patron came from (items 20, 21 and 23). Stopping a request that is gone
/// changes nothing.
pub(crate) async fn stop(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(params): Form<AskParams>,
) -> Response {
    let (opened, id) = match posted(&state, &headers, &params) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    match send(&opened.1, &opened.0, SerialAlertChange::Stop(id)).await {
        Ok(()) => Redirect::to(&back_path(params.voltar.as_deref())).into_response(),
        // Stopping refuses only a patron who is gone.
        Err(SerialAlertsError::Refused(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(SerialAlertsError::Busy | SerialAlertsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// `GET /conta/avisos-de-fasciculos`: the patron's requests, newest first, each with
/// "Stop telling me" (item 21). Koha: `opac-alert-subscriptions.pl`.
pub(crate) async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, ports) = match open(&state, &headers, ALERTS) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let patron = session.identity.id;
    let alerts = Arc::clone(&ports.alerts);
    let Ok(Ok(requests)) = tokio::task::spawn_blocking(move || alerts.patron_alerts(patron)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    no_store(render(&OpacSerialAlerts {
        t,
        csrf: &session.csrf,
        notice: None,
        rows: requests
            .into_iter()
            .map(|request| OpacSerialAlertRow {
                subscription: request.subscription.0,
                record_url: format!("/record/{}", request.instance.0),
                title: request.title,
                library: request.branch,
                asked_on: shown(t, request.asked_at.to_zoned(zone.clone()).date()),
            })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_pages_are_places_to_go_back_to() {
        for ours in [
            "/record/7",
            "/record/7/issues",
            "/conta/avisos-de-fasciculos",
        ] {
            assert_eq!(back_path(Some(ours)), ours);
        }
        for other in [
            "https://example.org/",
            "//example.org/record/7",
            "/record/",
            "/record/7/edit",
            "/record/x",
            "/record/7/issues/",
            "/conta/sair",
            "",
        ] {
            assert_eq!(back_path(Some(other)), ALERTS, "{other}");
        }
        assert_eq!(back_path(None), ALERTS);
    }

    #[test]
    fn the_confirmation_page_keeps_the_way_back() {
        assert_eq!(
            ask_url(SubscriptionId(5), "/record/7/issues"),
            "/conta/avisos-de-fasciculos/pedir?assinatura=5&voltar=%2Frecord%2F7%2Fissues"
        );
    }
}
