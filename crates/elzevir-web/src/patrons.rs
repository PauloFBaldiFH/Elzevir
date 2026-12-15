// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons behind the wall: search, record and categories
//! (docs/specs/circulation/patrons.md, items 10 to 14; interface §18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronQuery, PatronRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_web_templates::{CategoryLine, I18n, StaffPatronCategories, StaffPatrons};
use jiff::civil::Date;
use serde::Deserialize;

use crate::patron_account::typed_amount;
use crate::patron_card::{ZoomScreen, patron_line, zoom};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const CATEGORIES: &str = "/equipe/leitores/categorias";

/// The session and the desk, or the response that stops the request.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
    allowed: impl Fn(&ActiveSession) -> bool,
) -> Result<(ActiveSession, Arc<dyn PatronDesk>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !allowed(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let Some(desk) = state.patrons.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, desk))
}

pub(crate) fn sees_patrons(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Circulation) || session.identity.can(Permission::Patrons)
}

pub(crate) fn failed(error: &PatronDeskError) -> Response {
    match error {
        PatronDeskError::Refused(PatronRefusal::UnknownPatron) => {
            StatusCode::NOT_FOUND.into_response()
        }
        PatronDeskError::Refused(refusal) => {
            (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response()
        }
        PatronDeskError::Busy | PatronDeskError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// A date as the language writes it.
pub(crate) fn shown(t: &I18n, day: Date) -> String {
    if t.lang().starts_with("pt") {
        day.strftime("%d/%m/%Y").to_string()
    } else {
        day.to_string()
    }
}

/// Today in the library's time zone.
pub(crate) fn today(state: &AppState) -> Date {
    jiff::Timestamp::now()
        .to_zoned(state.inner.config.time_zone.clone())
        .date()
}

pub(crate) fn full_name(surname: &str, first_name: Option<&str>) -> String {
    match first_name {
        Some(first) => format!("{surname}, {first}"),
        None => surname.to_owned(),
    }
}

/// Query string of the search.
#[derive(Deserialize)]
pub(crate) struct SearchParams {
    #[serde(default)]
    q: String,
    /// `1` after a patron was anonymized.
    anonimizado: Option<String>,
}

/// `GET /equipe/leitores`: the search. A card number found alone opens its record.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, sees_patrons) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let query = PatronQuery::parse(&params.q);
    let rows = match query.clone() {
        None => Vec::new(),
        Some(query) => match tokio::task::spawn_blocking(move || desk.search(&query)).await {
            Ok(Ok(rows)) => rows,
            Ok(Err(error)) => return failed(&error),
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
    };
    if let (Some(query), [only]) = (&query, rows.as_slice())
        && only.cardnumber == query.cardnumber
    {
        return Redirect::to(&format!("/equipe/leitores/{}", only.id.0)).into_response();
    }
    let can_manage = session.identity.can(Permission::Patrons);
    let detail_requests = match state.details.clone().filter(|_| can_manage) {
        Some(details) => match tokio::task::spawn_blocking(move || details.waiting()).await {
            Ok(Ok(waiting)) => waiting.len() as u64,
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => 0,
    };
    let keeps = crate::card_batches::keeps_card_batches(&state, &session);
    let ids = || rows.iter().map(|row| row.id.0);
    let card_batch_url = keeps.then(|| crate::card_batch_ways::choose_url(ids()));
    let card_print_url = keeps.then(|| crate::card_print::listed_url(ids()));
    let t = &state.inner.i18n;
    let now = jiff::Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
    render(&StaffPatrons {
        t,
        query: &params.q,
        searched: query.is_some(),
        rows: rows
            .into_iter()
            .map(|row| patron_line(t, row, &now))
            .collect(),
        zoom: zoom(&headers, ZoomScreen::PatronList),
        can_manage,
        anonymized: params.anonimizado.as_deref() == Some("1"),
        detail_requests,
        card_batch_url,
        card_print_url,
    })
}

/// Query string of the categories page.
#[derive(Deserialize)]
pub(crate) struct CategoriesParams {
    saved: Option<String>,
}

impl CategoriesParams {
    /// Whether the page follows a stored change.
    pub(crate) const fn saved(&self) -> bool {
        self.saved.is_some()
    }
}

/// `GET /equipe/leitores/categorias`.
pub(crate) async fn categories(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<CategoriesParams>,
) -> Response {
    match open(&state, &headers, |session| {
        session.identity.can(Permission::Patrons)
    }) {
        Ok((session, desk)) => {
            categories_page(&state, &session, desk, params.saved.is_some(), None).await
        }
        Err(response) => *response,
    }
}

/// One posted category form.
#[derive(Deserialize)]
pub(crate) struct CategoryForm {
    csrf: String,
    action: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    months: String,
    #[serde(default)]
    until: String,
    /// `never`, `allowed` or `required` (docs/specs/circulation/guarantors.md, item 2).
    #[serde(default)]
    guarantee: String,
    #[serde(default)]
    may_guarantee: Option<String>,
    /// The list of relationships, one per line (item 1).
    #[serde(default)]
    relationships: String,
    /// What the guarantees may owe, empty for no limit (item 10).
    #[serde(default)]
    guarantees_limit: String,
    /// What the family may owe, empty for no limit (item 10).
    #[serde(default)]
    family_limit: String,
}

/// A limit typed on the categories screen; `Ok(None)` when empty.
fn typed_limit(text: &str) -> Result<Option<Money>, PatronRefusal> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    typed_amount(text)
        .map(Some)
        .ok_or(PatronRefusal::BadCategory)
}

/// A limit as its input shows it: empty for none.
fn shown_limit(limit: Option<Money>) -> String {
    limit.map_or_else(String::new, |Money(cents)| {
        format!("{},{:02}", cents / 100, cents % 100)
    })
}

/// The commands a form asks for, in order; `Err` with a refusal for a period that is
/// neither months nor a date, an empty list for a form that makes no sense.
fn category_commands(form: &CategoryForm) -> Result<Vec<PatronCommand>, PatronRefusal> {
    if form.action == "relationships" {
        let names = form
            .relationships
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        return Ok(vec![PatronCommand::SetRelationships(names)]);
    }
    let mut commands: Vec<PatronCommand> = category_change(form)?
        .into_iter()
        .map(PatronCommand::ChangeCategory)
        .collect();
    if let ("update", Some(id)) = (form.action.as_str(), form.id) {
        let rule = match form.guarantee.as_str() {
            "allowed" => GuaranteeRule::Allowed,
            "required" => GuaranteeRule::Required,
            _ => GuaranteeRule::Never,
        };
        commands.push(PatronCommand::ChangeCategory(
            CategoryChange::SetGuarantee {
                category: PatronCategoryId(id),
                rule,
                may_guarantee: form.may_guarantee.is_some(),
                limits: GuaranteeLimits {
                    guarantees: typed_limit(&form.guarantees_limit)?,
                    family: typed_limit(&form.family_limit)?,
                },
            },
        ));
    }
    Ok(commands)
}

/// The change a form asks for; `Err` with a refusal for a period that is neither months
/// nor a date, `Ok(None)` for a form that makes no sense.
fn category_change(form: &CategoryForm) -> Result<Option<CategoryChange>, PatronRefusal> {
    let enrolment = || match (form.months.trim(), form.until.trim()) {
        (months, "") => months
            .parse()
            .map(Enrolment::Months)
            .map_err(|_| PatronRefusal::BadCategory),
        ("", until) => until
            .parse()
            .map(Enrolment::Until)
            .map_err(|_| PatronRefusal::BadCategory),
        _ => Err(PatronRefusal::BadCategory),
    };
    Ok(match (form.action.as_str(), form.id) {
        ("create", _) => Some(CategoryChange::Create {
            name: form.name.clone(),
            enrolment: enrolment()?,
        }),
        ("update", Some(id)) => Some(CategoryChange::Update {
            category: PatronCategoryId(id),
            name: form.name.clone(),
            enrolment: enrolment()?,
        }),
        ("delete", Some(id)) => Some(CategoryChange::Delete(PatronCategoryId(id))),
        _ => None,
    })
}

/// `POST /equipe/leitores/categorias`.
pub(crate) async fn change_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CategoryForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, |session| {
        session.identity.can(Permission::Patrons)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let commands = match category_commands(&form) {
        Ok(commands) if commands.is_empty() => {
            return (StatusCode::BAD_REQUEST, "unknown change").into_response();
        }
        Ok(commands) => commands,
        Err(refusal) => {
            return refused_page(&state, &session, desk, refusal).await;
        }
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    // The rules follow the name and period, and stop at the first refusal.
    let outcome = tokio::task::spawn_blocking(move || {
        commands
            .into_iter()
            .try_fold(None, |_, command| writer.apply(actor, command).map(Some))
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!("{CATEGORIES}?saved=1")).into_response(),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            refused_page(&state, &session, desk, refusal).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    refusal: PatronRefusal,
) -> Response {
    let mut response =
        categories_page(state, session, desk, false, Some(refusal.message_key())).await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = match refusal {
            PatronRefusal::CategoryNameTaken | PatronRefusal::CategoryInUse => StatusCode::CONFLICT,
            PatronRefusal::UnknownCategory => StatusCode::NOT_FOUND,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
    }
    response
}

async fn categories_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    saved: bool,
    refused: Option<&'static str>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PatronDeskError>((desk.categories()?, desk.relationships()?))
    })
    .await;
    let (categories, relationships) = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    render(&StaffPatronCategories {
        t,
        csrf: &session.csrf,
        categories: categories
            .into_iter()
            .map(|category| {
                let (months, until) = match category.enrolment {
                    Enrolment::Months(months) => (months.to_string(), String::new()),
                    Enrolment::Until(day) => (String::new(), day.to_string()),
                };
                CategoryLine {
                    id: category.id.0,
                    name: category.name,
                    months,
                    until,
                    patrons: t
                        .get_numbers("patron-category-patrons", &[("count", category.patrons)]),
                    guarantee: match category.guarantee {
                        GuaranteeRule::Never => "never",
                        GuaranteeRule::Allowed => "allowed",
                        GuaranteeRule::Required => "required",
                    },
                    may_guarantee: category.may_guarantee,
                    guarantees_limit: shown_limit(category.limits.guarantees),
                    family_limit: shown_limit(category.limits.family),
                }
            })
            .collect(),
        relationships: relationships.join("\n"),
        saved,
        refused,
    })
}
