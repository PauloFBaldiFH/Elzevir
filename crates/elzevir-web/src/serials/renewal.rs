// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing, closing and reopening a subscription, and the warning that it is about to
//! expire (docs/specs/serials/renewal-and-expiry.md, items 15 to 17).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::purchase_suggestions::{SuggestionField, SuggestionFields, SuggestionRefusal};
use elzevir_app::serial_issues::Issue;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_expiry::expiry_of;
use elzevir_app::subscriptions::{
    Subscription, SubscriptionCommand, SubscriptionId, SubscriptionRefusal, SubscriptionsError,
};
use elzevir_app::suggestion_catalog::renewal_suggestion;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::renewal::{Expiry, RenewalForm, RenewalRefusal};
use elzevir_web_templates::{
    CloseButton, ExpiryWarning, I18n, RenewSuggestionFields, StaffSubscriptionRenew,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::patterns::today;
use super::subscription_form::{branches, date_of, length_fields, length_units, number_of};
use super::subscription_page::{Read, length_text, read};
use super::subscriptions::{LIST, open};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The `feito` value after a renewal.
pub(super) const RENEWED: &str = "renovada";
/// The `feito` value after closing.
pub(super) const CLOSED: &str = "encerrada";
/// The `feito` value after reopening.
pub(super) const REOPENED: &str = "reaberta";

/// The renewal form's address of subscription `id`.
pub(super) fn renew_url(id: SubscriptionId) -> String {
    format!("{LIST}/{}/renovar", id.0)
}

/// The renewal form's address, for staff who may renew an open subscription (item 15).
pub(super) fn renew_link(session: &ActiveSession, subscription: &Subscription) -> Option<String> {
    (!subscription.closed && session.identity.can(Permission::RenewSubscriptions))
        .then(|| renew_url(subscription.id))
}

/// Closing or reopening, for staff who may edit subscriptions (item 15).
pub(super) fn close_button(
    session: &ActiveSession,
    subscription: &Subscription,
) -> Option<CloseButton> {
    session
        .identity
        .can(Permission::EditSubscriptions)
        .then(|| CloseButton {
            url: format!(
                "{LIST}/{}/{}",
                subscription.id.0,
                if subscription.closed {
                    "reabrir"
                } else {
                    "encerrar"
                }
            ),
            row_version: subscription.row_version,
            reopen: subscription.closed,
        })
}

/// What the last change of the page did, in words (item 15).
pub(super) fn done_text(t: &I18n, done: Option<&str>) -> Option<String> {
    let key = match done? {
        RENEWED => "subscription-done-renewed",
        CLOSED => "subscription-done-closed",
        REOPENED => "subscription-done-reopened",
        _ => return None,
    };
    Some(t.get(key))
}

/// The warning that `subscription`, of frequency `rule`, is about to expire or has
/// expired, from `issues`, all of its issues (item 17); none for a closed one or without
/// its frequency.
pub(super) fn warning(
    t: &I18n,
    session: &ActiveSession,
    subscription: &Subscription,
    rule: Option<FrequencyRule>,
    issues: &[Issue],
) -> Option<ExpiryWarning> {
    let expired = match expiry_of(subscription, rule?, issues)? {
        Expiry::Running => return None,
        Expiry::AboutToExpire => false,
        Expiry::Expired => true,
    };
    Some(ExpiryWarning {
        text: warning_text(t, subscription.end_date, expired),
        expired,
        renew_url: renew_link(session, subscription),
    })
}

/// The warning's words for a subscription that ends on `end` and is about to expire, or
/// has when `expired` (item 17).
pub(super) fn warning_text(t: &I18n, end: Option<Date>, expired: bool) -> String {
    let (dated, undated) = if expired {
        (
            "subscription-expiry-expired",
            "subscription-expiry-expired-undated",
        )
    } else {
        (
            "subscription-expiry-soon",
            "subscription-expiry-soon-undated",
        )
    };
    end.map_or_else(
        || t.get(undated),
        |end| t.get_with(dated, "date", &shown(t, end)),
    )
}

/// The renewal form as posted.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    start: String,
    #[serde(default)]
    length: String,
    #[serde(default)]
    length_unit: String,
    #[serde(default)]
    end: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    note: String,
    /// `preview` only asks for the new end date (item 16).
    #[serde(default)]
    intent: String,
}

impl Fields {
    /// The form as `subscription-renew.pl` fills it: the start is the current end date,
    /// or today without one, and the length the current one (item 6).
    fn of(subscription: &Subscription, today: Date) -> Self {
        let (length, length_unit) = length_fields(subscription.draft.terms.length);
        Self {
            row_version: subscription.row_version,
            start: subscription.end_date.unwrap_or(today).to_string(),
            length,
            length_unit: length_unit.to_owned(),
            branch: subscription.draft.branch.0.to_string(),
            ..Self::default()
        }
    }

    fn form(&self) -> RenewalForm {
        let unit = super::subscription_form::length_unit_of(&self.length_unit);
        RenewalForm {
            start: date_of(&self.start),
            length: (!self.length.trim().is_empty()).then(|| (unit, number_of(&self.length, 0, 0))),
            end: date_of(&self.end),
        }
    }
}

/// Where a refusal of the renewal shows.
const fn field_of(refusal: RenewalRefusal) -> &'static str {
    match refusal {
        RenewalRefusal::NoStart => "start",
        RenewalRefusal::NoLength
        | RenewalRefusal::NoLengthOrEnd
        | RenewalRefusal::BadLength
        | RenewalRefusal::IrregularNeedsIssues => "length",
        RenewalRefusal::EndBeforeStart => "end",
    }
}

/// Where a refusal of the store shows.
const fn stored_field(refusal: SubscriptionRefusal) -> &'static str {
    match refusal {
        SubscriptionRefusal::Renewal(refusal) => field_of(refusal),
        SubscriptionRefusal::Suggestion(SuggestionRefusal::BadField(SuggestionField::Note)) => {
            "note"
        }
        SubscriptionRefusal::Suggestion(SuggestionRefusal::UnknownBranch) => "branch",
        _ => "form",
    }
}

/// Whether the operator may renew subscriptions, as `opened` checks it.
pub(crate) fn renews(state: &AppState, session: &ActiveSession) -> bool {
    super::subscriptions::sees_subscriptions(state, session)
        && session.identity.can(Permission::RenewSubscriptions)
}

/// The signed-in staff member who may renew, with the subscription read, or the answer
/// that ends the request (items 14 and 16).
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
) -> Result<(ActiveSession, Read), Box<Response>> {
    let (session, ports) = open(state, headers)?;
    if !session.identity.can(Permission::RenewSubscriptions) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::RenewSubscriptions,
        ])));
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    match read(state, ports, id).await {
        Ok(Some(found)) => Ok((session, found)),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(()) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The subscription's frequency rule; irregular when the page could not read it, so the
/// form asks for the end date rather than computing a wrong one.
fn rule_of(found: &Read) -> FrequencyRule {
    found
        .frequency
        .as_ref()
        .map_or(FrequencyRule::Irregular, |frequency| frequency.rule)
}

/// The current terms in words, above the form.
fn current_text(t: &I18n, subscription: &Subscription) -> String {
    let terms = &subscription.draft.terms;
    let end = subscription
        .end_date
        .map_or_else(|| t.get("subscriptions-no-end"), |end| shown(t, end));
    t.get_texts(
        "subscription-renew-current",
        &[
            ("start", &shown(t, terms.start)),
            ("length", &length_text(t, terms.length)),
            ("end", &end),
        ],
    )
}

/// The form page, with what was typed and why it was refused.
fn form_page(
    state: &AppState,
    session: &ActiveSession,
    found: &Read,
    fields: &Fields,
    refusals: BTreeMap<&'static str, String>,
) -> Response {
    let t = &state.inner.i18n;
    let subscription = &found.line.subscription;
    let rule = rule_of(found);
    let irregular = rule == FrequencyRule::Irregular;
    let mut errors = refusals;
    let refused: Vec<String> = errors.remove("form").into_iter().collect();
    let status = if refused.is_empty() && errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    let schedule = subscription.draft.terms.schedule(rule);
    // The end date the renewal will give, computed as the store will (item 16).
    let new_end =
        (!irregular).then(
            || match fields.form().checked(&schedule, subscription.in_unit) {
                Ok(renewal) => renewal.end.map_or_else(
                    || t.get("subscription-renew-no-new-end"),
                    |end| t.get_with("subscription-renew-new-end", "date", &shown(t, end)),
                ),
                Err(_) => t.get("subscription-renew-no-new-end"),
            },
        );
    let suggestion =
        state
            .technical()
            .renewal_adds_suggestion()
            .value
            .then(|| RenewSuggestionFields {
                branches: branches(&found.codes, &fields.branch),
                note: fields.note.clone(),
            });
    let body = render(&StaffSubscriptionRenew {
        t,
        csrf: &session.csrf,
        heading: t.get_with("subscription-renew-title", "title", &found.line.title),
        back: format!("{LIST}/{}", subscription.id.0),
        action: renew_url(subscription.id),
        row_version: fields.row_version,
        current: current_text(t, subscription),
        refused,
        errors,
        start: fields.start.clone(),
        length: fields.length.clone(),
        length_units: length_units(
            t,
            super::subscription_form::length_unit_of(&fields.length_unit),
        ),
        end: irregular.then(|| fields.end.clone()),
        new_end,
        suggestion,
    });
    (status, body).into_response()
}

/// `GET /equipe/periodicos/assinaturas/{id}/renovar` (item 16).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let (session, found) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let subscription = &found.line.subscription;
    if subscription.closed {
        let page = format!("{LIST}/{}", subscription.id.0);
        return Redirect::to(&page).into_response();
    }
    let fields = Fields::of(subscription, today(&state));
    form_page(&state, &session, &found, &fields, BTreeMap::new())
}

/// The suggestion the renewal adds, when the setting is on (item 10); `Err` with the
/// answer when the record cannot be read.
async fn suggestion_of(
    state: &AppState,
    found: &Read,
    fields: &Fields,
) -> Result<Option<Box<SuggestionFields>>, Response> {
    if !state.technical().renewal_adds_suggestion().value {
        return Ok(None);
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let instance = found.line.subscription.draft.instance;
    let view = match tokio::task::spawn_blocking(move || catalog.instance(instance)).await {
        Ok(Ok(Some(view))) => view,
        Ok(Ok(None)) => return Err(StatusCode::NOT_FOUND.into_response()),
        _ => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let branch = fields.branch.trim().parse().ok().map(BranchId);
    let note = Some(fields.note.trim().to_owned()).filter(|note| !note.is_empty());
    Ok(Some(Box::new(renewal_suggestion(&view, branch, note))))
}

/// `POST /equipe/periodicos/assinaturas/{id}/renovar`: renews the subscription and goes
/// back to its page, or shows the form again as typed with every reason it was refused;
/// `intent=preview` only shows the new end date (item 16).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, found) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if fields.intent == "preview" {
        return form_page(&state, &session, &found, &fields, BTreeMap::new());
    }
    let t = &state.inner.i18n;
    let subscription = &found.line.subscription;
    let form = fields.form();
    let schedule = subscription.draft.terms.schedule(rule_of(&found));
    if let Err(refused) = form.clone().checked(&schedule, subscription.in_unit) {
        let mut errors = BTreeMap::new();
        for refusal in refused {
            errors
                .entry(field_of(refusal))
                .or_insert_with(|| t.get(refusal.message_key()));
        }
        return form_page(&state, &session, &found, &fields, errors);
    }
    let suggestion = match suggestion_of(&state, &found, &fields).await {
        Ok(suggestion) => suggestion,
        Err(response) => return response,
    };
    let Some(subscriptions) = state.subscriptions.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = subscription.id;
    let command = SubscriptionCommand::Renew {
        id,
        row_version: fields.row_version,
        form,
        today: today(&state),
        suggestion,
    };
    let actor = session.identity.id;
    let outcome = tokio::task::spawn_blocking(move || subscriptions.change(actor, command)).await;
    let refusal = match outcome {
        Ok(Ok(_)) => {
            let page = format!("{LIST}/{}?feito={RENEWED}", id.0);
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
    let errors = BTreeMap::from([(stored_field(refusal), t.get(refusal.message_key()))]);
    form_page(&state, &session, &found, &fields, errors)
}

/// The fields of the close and reopen buttons.
#[derive(Deserialize)]
pub(crate) struct StateFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
}

/// Closes or reopens subscription `id` and goes back to its page (items 12, 13 and 15).
async fn change_state(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
    fields: &StateFields,
    reopen: bool,
) -> Response {
    let (session, ports) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::EditSubscriptions)
        || !tokens_match(&session.csrf, &fields.csrf)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let row_version = fields.row_version;
    let (command, done) = if reopen {
        (SubscriptionCommand::Reopen { id, row_version }, REOPENED)
    } else {
        (SubscriptionCommand::Close { id, row_version }, CLOSED)
    };
    let subscriptions = ports.subscriptions;
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || subscriptions.change(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!("{LIST}/{}?feito={done}", id.0)).into_response(),
        Ok(Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        // A change made meanwhile: the page shows the subscription as it is now.
        Ok(Err(SubscriptionsError::Refused(refusal))) => {
            let message = state.inner.i18n.get(refusal.message_key());
            super::subscription_page::refused_page(state, &session, id, message).await
        }
        Ok(Err(SubscriptionsError::Busy)) => {
            (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `POST /equipe/periodicos/assinaturas/{id}/encerrar` (item 12).
pub(crate) async fn close(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<StateFields>,
) -> Response {
    change_state(&state, &headers, &id, &fields, false).await
}

/// `POST /equipe/periodicos/assinaturas/{id}/reabrir` (item 13).
pub(crate) async fn reopen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<StateFields>,
) -> Response {
    change_state(&state, &headers, &id, &fields, true).await
}
