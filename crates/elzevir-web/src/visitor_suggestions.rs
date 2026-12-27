// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions without an account: the titles others asked for and the form of who
//! has none, each where the library offers it (docs/specs/acquisitions/suggestions.md, items
//! 5a and 6a).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::purchase_suggestions::{
    NewSuggestion, PurchaseSuggestions, Suggestion, SuggestionFields, SuggestionRefusal,
    SuggestionSettings, TITLES_ASKED_PER_PAGE, checked_fields,
};
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{OpacTitlesAsked, TitleAsked};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::opac_suggestions::{
    FormPage, TypedSuggestion, draw_form, duplicate, from_record, record_of, refusal_text,
    status_class, status_key,
};
use crate::patron_login::{
    current_patron, form_token, form_token_matches, no_store, with_panel_cookie,
};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// The form of who has no account.
const FORM: &str = "/sugestoes/nova";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/sugestoes", get(titles_asked))
        .route("/sugestoes/nova", get(new_form).post(create))
}

/// Where the record of `id` leads who asks the library to buy it: the same address for
/// everyone, whose page asks who is signed in (item 8).
pub(crate) fn form_address(state: &AppState, id: InstanceId) -> Option<String> {
    let form = if state.inner.i18n.portal().visitor_suggestions {
        FORM
    } else if state.has_accounts() && state.suggestion_settings.is_some() {
        "/conta/sugestoes/nova"
    } else {
        return None;
    };
    Some(format!("{form}?registro={}", id.0))
}

/// Query string of `/sugestoes`.
#[derive(Deserialize)]
struct PageParams {
    pagina: Option<String>,
}

/// `GET /sugestoes`: the titles asked for, never by whom (item 6a).
///
/// Koha: `opac/opac-suggestions.pl` with `suggested_by_anyone`.
async fn titles_asked(State(state): State<AppState>, Query(params): Query<PageParams>) -> Response {
    let port = state.suggestions.clone();
    let Some(port) = port.filter(|_| state.inner.i18n.portal().others_suggestions) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let page = params.pagina.and_then(|page| page.parse().ok());
    let page = page.unwrap_or(1).max(1);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let (total, found) = port.all(page).map_err(drop)?;
        let arrived = |suggestion: &Suggestion| -> Result<Option<i64>, ()> {
            let Some(id) = suggestion
                .instance
                .filter(|_| suggestion.status == SuggestionStatus::Available)
            else {
                return Ok(None);
            };
            let record = elzevir_app::opac::record(&*catalog, id, OpacSight::Public);
            Ok(record.map_err(drop)?.map(|_| id.0))
        };
        let found = found
            .into_iter()
            .map(|suggestion| Ok((arrived(&suggestion)?, suggestion)))
            .collect::<Result<Vec<_>, ()>>()?;
        Ok::<_, ()>((total, found))
    });
    let Ok(Ok((total, found))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let at = |page: u32| format!("/sugestoes?pagina={page}");
    let last = total.div_ceil(u64::from(TITLES_ASKED_PER_PAGE));
    let rows = found
        .into_iter()
        .map(|(record, suggestion)| TitleAsked {
            by: [
                suggestion.fields.author,
                suggestion.fields.publisher,
                suggestion.fields.year.map(|year| year.to_string()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
            title: suggestion.fields.title,
            suggested_on: shown(t, suggestion.suggested_on),
            status: t.get(status_key(suggestion.status)),
            status_class: status_class(suggestion.status),
            record,
        })
        .collect();
    no_store(render(&OpacTitlesAsked {
        t,
        total: t.get_numbers("titles-asked-total", &[("titles", total)]),
        rows,
        suggest_url: if t.portal().visitor_suggestions {
            Some(FORM)
        } else {
            state.has_accounts().then_some("/conta/sugestoes/nova")
        },
        previous: (page > 1).then(|| at(page - 1)),
        next: (u64::from(page) < last).then(|| at(page.saturating_add(1))),
    }))
}

/// What the form needs, or the answer that ends the request: 404 where the library hears
/// only patrons, and the patron's own form for who is signed in and may suggest.
struct Visitor {
    port: Arc<dyn PurchaseSuggestions>,
    settings: Arc<SuggestionSettings>,
}

async fn visitor(
    state: &AppState,
    headers: &HeaderMap,
    record: Option<InstanceId>,
) -> Result<Visitor, Response> {
    let offered = state.inner.i18n.portal().visitor_suggestions;
    let (true, Some(port), Some(settings)) = (
        offered,
        state.suggestions.clone(),
        state.suggestion_settings.clone(),
    ) else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    if let Some(session) = current_patron(state, headers) {
        let reading = Arc::clone(&port);
        let patron = session.identity.id;
        let Ok(Ok(standing)) = tokio::task::spawn_blocking(move || reading.standing(patron)).await
        else {
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        };
        // A patron of a category without suggestions suggests as anyone does, as in Koha.
        if standing.is_some_and(|standing| settings.admits(standing.category)) {
            let from = record.map_or_else(String::new, |id| format!("?registro={}", id.0));
            let own = format!("/conta/sugestoes/nova{from}");
            return Err(Redirect::to(&own).into_response());
        }
    }
    Ok(Visitor { port, settings })
}

impl Visitor {
    async fn page(&self, state: &AppState, page: FormPage) -> Response {
        let token = form_token();
        let port = Arc::clone(&self.port);
        let csrf = token.clone().unwrap_or_default();
        let drawn = draw_form(state, port, &self.settings.form, (&csrf, true), page).await;
        with_panel_cookie(state, drawn, token.as_deref())
    }
}

/// Query string of the form.
#[derive(Deserialize)]
struct FormParams {
    registro: Option<String>,
    /// `enviada` after a suggestion was sent.
    aviso: Option<String>,
}

/// `GET /sugestoes/nova` (items 5a, 7 and 8).
async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<FormParams>,
) -> Response {
    let Ok(record) = record_of(params.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let visitor = match visitor(&state, &headers, record).await {
        Ok(visitor) => visitor,
        Err(response) => return response,
    };
    let fields = match record {
        Some(id) => match from_record(&state, None, id).await {
            Ok(fields) => fields,
            Err(response) => return response,
        },
        None => SuggestionFields::default(),
    };
    let sent = params.aviso.as_deref() == Some("enviada");
    let page = FormPage {
        fields,
        record,
        notice: sent.then(|| ok(state.inner.i18n.get("visitor-suggestion-sent"))),
        duplicate: None,
        status: StatusCode::OK,
    };
    visitor.page(&state, page).await
}

/// `POST /sugestoes/nova`: the checks of item 9, without the limits of a patron, and the
/// limit of the day the writer checks.
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<TypedSuggestion>,
) -> Response {
    let Ok(record) = record_of(form.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let visitor = match visitor(&state, &headers, record).await {
        Ok(visitor) => visitor,
        Err(response) => return response,
    };
    if !form_token_matches(&headers, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !form.site.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let t = &state.inner.i18n;
    let refused_page = |fields: SuggestionFields, refusal: SuggestionRefusal| {
        let text = match refusal {
            // Whoever asked for it first may be another person.
            SuggestionRefusal::Identical(_) => t.get("suggestion-error-asked-already"),
            refusal => refusal_text(t, refusal),
        };
        FormPage {
            fields,
            record,
            notice: Some(refused(text)),
            duplicate: None,
            status: StatusCode::UNPROCESSABLE_ENTITY,
        }
    };
    let (typed, unreadable) = form.typed();
    if let Some(refusal) = unreadable {
        return visitor.page(&state, refused_page(typed, refusal)).await;
    }
    let shown_fields = &visitor.settings.form;
    let checked = checked_fields(typed.clone()).and_then(|f| shown_fields.reader_fields(f));
    let fields = match checked {
        Ok(fields) => fields,
        Err(refusal) => return visitor.page(&state, refused_page(typed, refusal)).await,
    };
    if record.is_none() && form.confirmar.is_none() {
        match duplicate(&state, &fields).await {
            Ok(None) => {}
            Ok(found) => {
                let page = FormPage {
                    fields,
                    record,
                    notice: None,
                    duplicate: found,
                    status: StatusCode::OK,
                };
                return visitor.page(&state, page).await;
            }
            Err(response) => return response,
        }
    }
    let new = NewSuggestion {
        patron: None,
        fields: fields.clone(),
        instance: record,
        today: today(&state),
        limits: Some(visitor.settings.limits),
        cost: SuggestionCost::default(),
    };
    let port = Arc::clone(&visitor.port);
    match tokio::task::spawn_blocking(move || port.create(None, new)).await {
        Ok(Ok(Ok(_))) => Redirect::to("/sugestoes/nova?aviso=enviada").into_response(),
        Ok(Ok(Err(refusal))) => visitor.page(&state, refused_page(fields, refusal)).await,
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
