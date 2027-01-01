// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/categorias/{id}/renovacao`: how the patrons of a category renew their
//! own enrolment (docs/specs/circulation/self-renewal.md, items 1 to 3).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronRefusal,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::self_renewal::{BadSelfRenewal, MAX_DAYS, SelfRenewal};
use elzevir_web_templates::{SelfRenewalForm, StaffSelfRenewal};
use serde::Deserialize;

use crate::patron_account::typed_amount;
use crate::patron_form::manages;
use crate::patrons::{failed, open, shown_limit};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/leitores/categorias/{id}/renovacao",
        get(form).post(save),
    )
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct SavedParams {
    /// Whether the form was just saved.
    #[serde(default)]
    saved: Option<String>,
}

/// The fields of the form, as typed.
#[derive(Deserialize)]
pub(crate) struct RuleFields {
    csrf: String,
    oferece: Option<String>,
    #[serde(default)]
    antes: String,
    #[serde(default)]
    depois: String,
    #[serde(default)]
    divida: String,
    #[serde(default)]
    perguntas: String,
    #[serde(default)]
    recusa: String,
    /// The mark of what the form showed.
    #[serde(default)]
    read: String,
}

impl RuleFields {
    /// The rule the fields ask for; its limits are the domain's.
    fn rule(&self) -> Result<SelfRenewal, PatronRefusal> {
        let bad = |bad| PatronRefusal::BadSelfRenewal(bad);
        let days = |text: &str| match text.trim() {
            "" => Ok(None),
            days => days
                .parse::<u32>()
                .map(Some)
                .map_err(|_| bad(BadSelfRenewal::Days)),
        };
        let debt = match self.divida.trim() {
            "" => None,
            amount => Some(typed_amount(amount).ok_or(bad(BadSelfRenewal::Debt))?),
        };
        SelfRenewal {
            offered: self.oferece.is_some(),
            days_before: days(&self.antes)?,
            days_after: days(&self.depois)?.unwrap_or(0),
            debt,
            questions: self.perguntas.lines().map(str::to_owned).collect(),
            refusal: self.recusa.clone(),
        }
        .checked()
        .map_err(bad)
    }

    fn typed(&self) -> SelfRenewalForm {
        SelfRenewalForm {
            offered: self.oferece.is_some(),
            before: self.antes.clone(),
            after: self.depois.clone(),
            debt: self.divida.clone(),
            questions: self.perguntas.clone(),
            refusal: self.recusa.clone(),
        }
    }
}

/// The stored rule, as the form shows it.
fn stored(rule: &SelfRenewal) -> SelfRenewalForm {
    SelfRenewalForm {
        offered: rule.offered,
        before: rule
            .days_before
            .map_or_else(String::new, |days| days.to_string()),
        after: if rule.days_after == 0 {
            String::new()
        } else {
            rule.days_after.to_string()
        },
        debt: shown_limit(rule.debt.filter(|debt| *debt > Money(0))),
        questions: rule.questions.join("\n"),
        refusal: rule.refusal.clone(),
    }
}

/// What the page says over the form.
enum Said {
    Nothing,
    Saved,
    Refused(PatronRefusal),
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    category: PatronCategoryId,
    (typed, said): (Option<&RuleFields>, Said),
) -> Response {
    let categories = match tokio::task::spawn_blocking(move || desk.categories()).await {
        Ok(Ok(categories)) => categories,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(found) = categories.into_iter().find(|one| one.id == category) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The days an empty field stands for (item 1); the page works without them.
    let warned = match state.circulation_settings.clone() {
        Some(settings) => tokio::task::spawn_blocking(move || settings.policy_in_force())
            .await
            .ok()
            .and_then(Result::ok)
            .map(|policy| policy.notify_borrower_departure().value),
        None => None,
    };
    let t = &state.inner.i18n;
    let refused = match said {
        Said::Refused(refusal) => Some(refusal.message_key()),
        Said::Nothing | Said::Saved => None,
    };
    let (form, read) = match typed {
        Some(fields) => (fields.typed(), fields.read.clone()),
        None => (
            stored(&found.self_renewal),
            ReadMark::of(&found.self_renewal).as_str().to_owned(),
        ),
    };
    let mut response = render(&StaffSelfRenewal {
        t,
        csrf: &session.csrf,
        id: category.0,
        name: found.name,
        read,
        form,
        max_days: MAX_DAYS,
        before_hint: warned
            .map(|days| t.get_numbers("self-renewal-before-hint", &[("count", u64::from(days))])),
        saved: matches!(said, Said::Saved),
        refused,
    });
    if refused.is_some() {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/leitores/categorias/{id}/renovacao`.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<SavedParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let said = if params.saved.is_some() {
        Said::Saved
    } else {
        Said::Nothing
    };
    page(&state, &session, desk, PatronCategoryId(id), (None, said)).await
}

/// `POST /equipe/leitores/categorias/{id}/renovacao`.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<RuleFields>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let category = PatronCategoryId(id);
    let refused = |refusal| (Some(&fields), Said::Refused(refusal));
    let rule = match fields.rule() {
        Ok(rule) => rule,
        Err(refusal) => return page(&state, &session, desk, category, refused(refusal)).await,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    let command = PatronCommand::ChangeCategory(CategoryChange::SetSelfRenewal {
        category,
        rule,
        read: ReadMark::sent(&fields.read),
    });
    match tokio::task::spawn_blocking(move || writer.apply(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/leitores/categorias/{id}/renovacao?saved=1"
        ))
        .into_response(),
        Ok(Err(PatronDeskError::Refused(PatronRefusal::UnknownCategory))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            page(&state, &session, desk, category, refused(refusal)).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
