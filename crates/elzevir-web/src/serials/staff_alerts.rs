// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alert requests for staff (docs/specs/serials/history-and-alerts.md, item 22):
//! how many patrons asked, on the subscription page, by name for staff with the patrons
//! permission (Koha's `viewalerts.pl`), and the patron page's requests, which those staff
//! may remove.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::serial_alerts::{
    SerialAlertChange, SerialAlertCommand, SerialAlerts, SerialAlertsError,
};
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::{Subscription, SubscriptionId};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{AlertPatronRow, PatronAlertRow, SubscriptionAlerts};
use jiff::Timestamp;
use serde::Deserialize;

use super::subscriptions::{LIST, sees_subscriptions};
use crate::AppState;
use crate::patron_sight::Elsewhere;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// The patron page's removal of a request.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/leitores/{id}/avisos-de-fasciculos", post(remove))
}

/// Whether `session` sees who asked for alerts: the patrons permission (item 22).
fn sees_patrons(session: &ActiveSession) -> bool {
    session.identity.can(Permission::EditPatrons)
}

/// The alerts block of `subscription`'s page: how many asked, and who for staff with the
/// patrons permission. None while it offers no alerts and has no request, or when the
/// requests cannot be read, so the page still draws.
pub(crate) async fn subscription_block(
    state: &AppState,
    session: &ActiveSession,
    subscription: &Subscription,
) -> Option<SubscriptionAlerts> {
    let alerts = Arc::clone(state.serial_alerts.as_ref()?);
    let id = subscription.id;
    // Unreadable requests leave the page without the block.
    let patrons = tokio::task::spawn_blocking(move || alerts.subscription_alerts(id))
        .await
        .ok()?
        .ok()?;
    let offered = subscription.draft.history.offers_alerts;
    if !offered && patrons.is_empty() {
        return None;
    }
    let named = patrons.iter().map(|patron| patron.patron).collect();
    let elsewhere = Elsewhere::among(state, session, named).await.ok()?;
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    // The patron's page needs the circulation permission (interface §18.1).
    let opens = session.identity.can(Permission::OperateDesk);
    Some(SubscriptionAlerts {
        count: t.get_numbers(
            "subscription-alerts-count",
            &[("count", u64::try_from(patrons.len()).unwrap_or(u64::MAX))],
        ),
        offered,
        patrons: sees_patrons(session).then(|| {
            patrons
                .into_iter()
                .map(|patron| {
                    let url = format!("/equipe/leitores/{}", patron.patron.0);
                    let (name, url) = elsewhere.person(patron.patron, patron.name, url);
                    AlertPatronRow {
                        href: url.filter(|_| opens),
                        name,
                        card: elsewhere.card(patron.patron, patron.card),
                        asked_on: shown(t, patron.asked_at.to_zoned(zone.clone()).date()),
                    }
                })
                .collect()
        }),
    })
}

/// The requests of `patron` for the patron page, for staff with the patrons permission;
/// none when they cannot be read, so the page still draws.
pub(crate) async fn patron_rows(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
) -> Vec<PatronAlertRow> {
    let Some(alerts) = state
        .serial_alerts
        .clone()
        .filter(|_| sees_patrons(session))
    else {
        return Vec::new();
    };
    // Unreadable requests leave the page without the list.
    let Ok(Ok(requests)) = tokio::task::spawn_blocking(move || alerts.patron_alerts(patron)).await
    else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    let links = sees_subscriptions(state, session);
    requests
        .into_iter()
        .map(|request| PatronAlertRow {
            subscription: request.subscription.0,
            href: links.then(|| format!("{LIST}/{}#avisos", request.subscription.0)),
            title: request.title,
            library: request.branch,
            asked_on: shown(t, request.asked_at.to_zoned(zone.clone()).date()),
        })
        .collect()
}

/// The fields of "Remove".
#[derive(Deserialize)]
pub(crate) struct RemoveFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    assinatura: String,
}

/// `POST /equipe/leitores/{id}/avisos-de-fasciculos`: removes one request of the patron,
/// as one they no longer want, then shows their page again (item 22). The audit entry
/// names the patron's number and the subscription only.
pub(crate) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<RemoveFields>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(alerts) = state.serial_alerts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !sees_patrons(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(subscription) = fields.assinatura.trim().parse().map(SubscriptionId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let command = SerialAlertCommand {
        patron: PatronId(id),
        change: SerialAlertChange::Stop(subscription),
        at: Timestamp::now(),
    };
    let staff = session.identity.id;
    let sent = tokio::task::spawn_blocking(move || send(&*alerts, command, staff)).await;
    match sent {
        Ok(Ok(())) => Redirect::to(&format!(
            "/equipe/leitores/{id}?secao=avisos#avisos-de-fasciculos"
        ))
        .into_response(),
        // Removing refuses only a patron who is gone.
        Ok(Err(SerialAlertsError::Refused(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Sends `command` as `staff`.
fn send(
    alerts: &dyn SerialAlerts,
    command: SerialAlertCommand,
    staff: elzevir_app::staff::StaffId,
) -> Result<(), SerialAlertsError> {
    alerts.change_alerts(command, Some(staff)).map(drop)
}
