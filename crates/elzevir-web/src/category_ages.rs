// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/categorias/{id}/idades`: the ages of a patron category, and how the
//! forms and the record say them (docs/specs/circulation/category-ages.md, items 1 to 9).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::patrons::{
    CategoryChange, Patron, PatronCommand, PatronDesk, PatronDeskError, PatronRefusal,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::Permission;
use elzevir_domain::category_ages::{AgeRange, BadCategoryAges, CategoryAges, MAX_AGE};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{CategoryAgesForm, I18n, OutsideAgesLine, StaffCategoryAges};
use jiff::civil::Date;
use serde::Deserialize;

use crate::patron_form::manages;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/leitores/categorias/{id}/idades",
        get(form).post(save),
    )
}

/// The ages in words, "from 13 to 17 years old"; none for a category without ages.
pub(crate) fn range_text(t: &I18n, range: AgeRange) -> Option<String> {
    match (range.from, range.to) {
        (None, None) => None,
        (Some(from), None) => {
            Some(t.get_numbers("category-ages-from-only", &[("from", from.into())]))
        }
        (None, Some(to)) => Some(t.get_numbers("category-ages-to-only", &[("to", to.into())])),
        (Some(from), Some(to)) => Some(t.get_numbers(
            "category-ages-both",
            &[("from", from.into()), ("to", to.into())],
        )),
    }
}

/// A category as the patron's form offers it: its name and its ages (item 5).
pub(crate) fn option_name(t: &I18n, name: String, range: AgeRange) -> String {
    match range_text(t, range) {
        Some(ages) => format!("{name} ({ages})"),
        None => name,
    }
}

/// The warning that the patron's age is not one of the category's (item 9). It stops
/// nothing, so it is no line of the situation (docs/specs/circulation/patrons.md, item 37),
/// and a record that cannot read the categories opens without it.
pub(crate) async fn warning(
    state: &AppState,
    session: &ActiveSession,
    patron: &Patron,
    today: Date,
) -> Option<OutsideAgesLine> {
    let born = patron.fields.date_of_birth?;
    let desk = Arc::clone(state.patrons.as_ref()?);
    let categories = tokio::task::spawn_blocking(move || desk.categories())
        .await
        .ok()?
        .ok()?;
    let category = categories
        .into_iter()
        .find(|category| category.id == patron.fields.category)?;
    let outside = category.ages.range.outside(Some(born), today)?;
    let t = &state.inner.i18n;
    let age = t.get_numbers("category-ages-age", &[("years", outside.age.into())]);
    Some(OutsideAgesLine {
        text: t.get_texts(
            "category-ages-warning",
            &[
                ("age", &age),
                ("category", &category.name),
                ("ages", &range_text(t, outside.range)?),
            ],
        ),
        edit: session.identity.can(Permission::EditPatrons),
    })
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
pub(crate) struct AgesFields {
    csrf: String,
    #[serde(default)]
    de: String,
    #[serde(default)]
    ate: String,
    #[serde(default)]
    depois: String,
    /// The mark of what the form showed.
    #[serde(default)]
    read: String,
}

impl AgesFields {
    /// The ages the fields ask for; their limits are the domain's.
    fn ages(&self) -> Result<CategoryAges, PatronRefusal> {
        let age = |text: &str| match text.trim() {
            "" => Ok(None),
            age => age
                .parse::<u32>()
                .map(Some)
                .map_err(|_| PatronRefusal::BadCategoryAges(BadCategoryAges::Age)),
        };
        let next = match self.depois.trim() {
            "" => None,
            next => Some(PatronCategoryId(next.parse().map_err(|_| {
                PatronRefusal::BadCategoryAges(BadCategoryAges::Next)
            })?)),
        };
        Ok(CategoryAges {
            range: AgeRange {
                from: age(&self.de)?,
                to: age(&self.ate)?,
            },
            next,
        })
    }

    fn typed(&self) -> CategoryAgesForm {
        CategoryAgesForm {
            from: self.de.clone(),
            to: self.ate.clone(),
        }
    }
}

/// The stored ages, as the form shows them.
fn stored(ages: CategoryAges) -> CategoryAgesForm {
    let shown = |age: Option<u32>| age.map_or_else(String::new, |age| age.to_string());
    CategoryAgesForm {
        from: shown(ages.range.from),
        to: shown(ages.range.to),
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
    (typed, said): (Option<&AgesFields>, Said),
) -> Response {
    let categories = match tokio::task::spawn_blocking(move || desk.categories()).await {
        Ok(Ok(categories)) => categories,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(found) = categories.iter().find(|one| one.id == category) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let refused = match said {
        Said::Refused(refusal) => Some(refusal.message_key()),
        Said::Nothing | Said::Saved => None,
    };
    // Registrations wait there, so it never comes next (item 2).
    let waits = crate::patron_registration::waiting_category(state).await;
    let (form, next, read) = match typed {
        Some(fields) => (
            fields.typed(),
            fields.depois.trim().parse().ok(),
            fields.read.clone(),
        ),
        None => (
            stored(found.ages),
            found.ages.next.map(|next| next.0),
            ReadMark::of(&found.ages).as_str().to_owned(),
        ),
    };
    let mut response = render(&StaffCategoryAges {
        t,
        csrf: &session.csrf,
        id: category.0,
        name: found.name.clone(),
        read,
        form,
        max_age: MAX_AGE,
        others: categories
            .iter()
            .filter(|other| other.id != category && Some(other.id) != waits)
            .map(|other| {
                (
                    other.id.0,
                    option_name(t, other.name.clone(), other.ages.range),
                    next == Some(other.id.0),
                )
            })
            .collect(),
        saved: matches!(said, Said::Saved),
        refused,
    });
    if refused.is_some() {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/leitores/categorias/{id}/idades`.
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

/// `POST /equipe/leitores/categorias/{id}/idades`.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<AgesFields>,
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
    let waiting = crate::patron_registration::waiting_category(&state).await;
    let ages = match fields.ages() {
        Ok(ages) if ages.next.is_some() && ages.next == waiting => {
            let refusal = PatronRefusal::BadCategoryAges(BadCategoryAges::Next);
            return page(&state, &session, desk, category, refused(refusal)).await;
        }
        Ok(ages) => ages,
        Err(refusal) => return page(&state, &session, desk, category, refused(refusal)).await,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    let command = PatronCommand::ChangeCategory(CategoryChange::SetAges {
        category,
        ages,
        read: ReadMark::sent(&fields.read),
    });
    match tokio::task::spawn_blocking(move || writer.apply(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!("/equipe/leitores/categorias/{id}/idades?saved=1"))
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
