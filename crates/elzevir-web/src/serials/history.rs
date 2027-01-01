// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's history: the block of its page and the form that edits it
//! (docs/specs/serials/history-and-alerts.md, items 4 and 8).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::{
    Subscription, SubscriptionCommand, SubscriptionId, SubscriptionOutput, SubscriptionRefusal,
    Subscriptions, SubscriptionsError, history_mark,
};
use elzevir_domain::serial::history::{History, HistoryForm, HistoryRefusal};
use elzevir_web_templates::{I18n, StaffSubscriptionHistory, SubscriptionFact};
use jiff::civil::Date;
use serde::Deserialize;

use super::issues::list_text;
use super::subscriptions::{LIST, open};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The history form's address of subscription `id`.
pub(super) fn history_url(id: SubscriptionId) -> String {
    format!("{LIST}/{}/historico", id.0)
}

/// The history of subscription `id`, read off the async runtime; `Ok(None)` when the
/// subscription does not exist.
pub(super) async fn read_history(
    subscriptions: &Arc<dyn Subscriptions>,
    id: SubscriptionId,
) -> Result<Option<History>, ()> {
    let subscriptions = Arc::clone(subscriptions);
    tokio::task::spawn_blocking(move || subscriptions.subscription_history(id))
        .await
        .map_err(drop)?
        .map_err(drop)
}

/// The history's period: "start to end", or "to: current" without an end (item 8).
pub(super) fn period(t: &I18n, history: &History) -> String {
    let Some(start) = history.start else {
        return t.get("subscription-history-no-start");
    };
    let start = shown(t, start);
    match history.end {
        Some(end) => t.get_texts(
            "subscription-history-from-to",
            &[("start", &start), ("end", &shown(t, end))],
        ),
        None => t.get_with("subscription-history-from-current", "start", &start),
    }
}

/// The block of the subscription page (item 8): the period, both lists in full, the
/// notes written and how the lists are kept.
pub(super) fn facts(t: &I18n, history: &History, manual: bool) -> Vec<SubscriptionFact> {
    let fact = |key: &str, value: String| SubscriptionFact {
        label: t.get(key),
        value,
        href: None,
    };
    let mut facts = vec![
        fact("subscription-history-period", period(t, history)),
        fact("subscription-issues-received", list_text(t, &history.held)),
        fact(
            "subscription-issues-missing",
            list_text(t, &history.lists.missing),
        ),
    ];
    for (key, note) in [
        ("subscription-history-staff-note", &history.staff_note),
        ("subscription-history-public-note", &history.public_note),
    ] {
        if let Some(note) = note {
            facts.push(fact(key, note.clone()));
        }
    }
    let kept = if manual {
        "subscription-history-kept-manual"
    } else {
        "subscription-history-kept-receiving"
    };
    facts.push(fact("subscription-history-kept", t.get(kept)));
    facts
}

/// The form as typed, so that a refused form comes back as it was.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    start: String,
    #[serde(default)]
    end: String,
    #[serde(default)]
    received: String,
    #[serde(default)]
    missing: String,
    #[serde(default)]
    staff_note: String,
    #[serde(default)]
    public_note: String,
    /// The mark of the history as the form showed it.
    #[serde(default)]
    read: String,
}

impl Fields {
    fn of(history: &History) -> Self {
        let day = |date: Option<Date>| date.map(|day| day.to_string()).unwrap_or_default();
        Self {
            csrf: String::new(),
            start: day(history.start),
            end: day(history.end),
            received: history.lists.received.clone(),
            missing: history.lists.missing.clone(),
            staff_note: history.staff_note.clone().unwrap_or_default(),
            public_note: history.public_note.clone().unwrap_or_default(),
            read: history_mark(history).as_str().to_owned(),
        }
    }

    /// The form for the rules; a date that does not read is none, so it is refused as
    /// missing when it is the start.
    fn form(&self) -> HistoryForm {
        let day = |text: &str| text.trim().parse::<Date>().ok();
        HistoryForm {
            start: day(&self.start),
            end: day(&self.end),
            received: self.received.clone(),
            missing: self.missing.clone(),
            staff_note: self.staff_note.clone(),
            public_note: self.public_note.clone(),
        }
    }
}

/// Where a refusal shows.
const fn field_of(refusal: HistoryRefusal) -> &'static str {
    match refusal {
        HistoryRefusal::NoStart => "start",
        HistoryRefusal::EndBeforeStart => "end",
        HistoryRefusal::ReceivedTooLong => "received",
        HistoryRefusal::MissingTooLong => "missing",
        HistoryRefusal::StaffNoteTooLong => "staff_note",
        HistoryRefusal::PublicNoteTooLong => "public_note",
    }
}

/// The signed-in staff member who may edit subscriptions, with the subscription and its
/// history, or the answer that ends the request (item 4).
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
) -> Result<(ActiveSession, Arc<dyn Subscriptions>, Subscription, History), Box<Response>> {
    let (session, ports) = open(state, headers)?;
    if !session.identity.can(Permission::EditSubscriptions) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::EditSubscriptions,
        ])));
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let subscriptions = ports.subscriptions;
    let read = Arc::clone(&subscriptions);
    let found = tokio::task::spawn_blocking(move || {
        Ok::<_, SubscriptionsError>((read.subscription(id)?, read.subscription_history(id)?))
    })
    .await;
    match found {
        Ok(Ok((Some(subscription), Some(history)))) => {
            Ok((session, subscriptions, subscription, history))
        }
        Ok(Ok(_)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The form page, with what was typed and why it was refused.
fn form_page(
    state: &AppState,
    session: &ActiveSession,
    subscription: &Subscription,
    title: &str,
    fields: &Fields,
    refusals: BTreeMap<&'static str, String>,
) -> Response {
    let t = &state.inner.i18n;
    let mut errors = refusals;
    let refused: Vec<String> = errors.remove("form").into_iter().collect();
    let status = if refused.is_empty() && errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    let manual = subscription.draft.history.manual;
    let body = render(&StaffSubscriptionHistory {
        t,
        csrf: &session.csrf,
        heading: t.get_with("subscription-history-title", "title", title),
        back: format!("{LIST}/{}", subscription.id.0),
        action: history_url(subscription.id),
        intro: t.get(if manual {
            "subscription-history-intro-manual"
        } else {
            "subscription-history-intro-receiving"
        }),
        refused,
        errors,
        read: fields.read.clone(),
        start: fields.start.clone(),
        end: fields.end.clone(),
        received: fields.received.clone(),
        missing: fields.missing.clone(),
        staff_note: fields.staff_note.clone(),
        public_note: fields.public_note.clone(),
    });
    (status, body).into_response()
}

/// The title the form names: the subscription's Instance.
async fn title_of(subscriptions: &Arc<dyn Subscriptions>, subscription: &Subscription) -> String {
    let subscriptions = Arc::clone(subscriptions);
    let instance = subscription.draft.instance;
    tokio::task::spawn_blocking(move || subscriptions.heading(instance))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .map(|heading| heading.title)
        // The heading only names the page; the form works without it.
        .unwrap_or_default()
}

/// `GET /equipe/periodicos/assinaturas/{id}/historico` (item 4).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let (session, subscriptions, subscription, history) = match opened(&state, &headers, &id).await
    {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let title = title_of(&subscriptions, &subscription).await;
    form_page(
        &state,
        &session,
        &subscription,
        &title,
        &Fields::of(&history),
        BTreeMap::new(),
    )
}

/// `POST /equipe/periodicos/assinaturas/{id}/historico`: saves the history, or shows the
/// form again as typed with why it was refused (item 4).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, subscriptions, subscription, _) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let form = fields.form();
    if let Err(refused) = form.clone().checked() {
        let mut errors = BTreeMap::new();
        for refusal in refused {
            errors
                .entry(field_of(refusal))
                .or_insert_with(|| t.get(refusal.message_key()));
        }
        let title = title_of(&subscriptions, &subscription).await;
        return form_page(&state, &session, &subscription, &title, &fields, errors);
    }
    let command = SubscriptionCommand::EditHistory {
        id: subscription.id,
        form: Box::new(form),
        read: ReadMark::sent(&fields.read),
    };
    let writer = Arc::clone(&subscriptions);
    let actor = session.identity.id;
    let outcome = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let refusal = match outcome {
        Ok(Ok(SubscriptionOutput::HistorySaved)) => {
            let page = format!("{LIST}/{}#historico", subscription.id.0);
            return Redirect::to(&page).into_response();
        }
        Ok(Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown))) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Ok(Err(SubscriptionsError::Refused(refusal))) => refusal,
        Ok(Err(SubscriptionsError::Busy)) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response();
        }
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let field = match refusal {
        SubscriptionRefusal::History(refusal) => field_of(refusal),
        _ => "form",
    };
    let errors = BTreeMap::from([(field, t.get(refusal.message_key()))]);
    let title = title_of(&subscriptions, &subscription).await;
    form_page(&state, &session, &subscription, &title, &fields, errors)
}
