// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Dates, times and amounts" group of the appearance page: its form and saving it
//! (docs/specs/opac/written-forms.md, item 6).

use axum::Form;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use elzevir_app::appearance::AppearanceCommand;
use elzevir_domain::written_forms::{AmountForm, DateForm, TimeForm, WrittenForms};
use elzevir_web_templates::{ContentChoice, FormsGroup, I18n};
use jiff::civil::{date, time};
use serde::Deserialize;

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::security::tokens_match;

/// The address of the form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/aparencia/formas", post(save))
}

/// The amount of the examples, whose thousands show how they are grouped: 1234.56.
const EXAMPLE_CENTS: i128 = 123_456;

/// The group as the page shows it for `forms`: each form by an example, of a day whose
/// number is no month's.
pub(crate) fn group(t: &I18n, forms: WrittenForms) -> FormsGroup {
    let language = t.language();
    let (day, hour) = (date(2026, 12, 31), time(15, 5, 0, 0));
    let choice = |value: &str, example: String, of_language: bool, selected: bool| ContentChoice {
        value: value.to_owned(),
        label: if of_language {
            t.get_with("appearance-forms-language", "example", &example)
        } else {
            example
        },
        selected,
    };
    FormsGroup {
        dates: DateForm::ALL
            .into_iter()
            .map(|form| {
                let by_language = form == DateForm::Language;
                let example = form.write(language, day);
                choice(form.as_str(), example, by_language, form == forms.date)
            })
            .collect(),
        times: TimeForm::ALL
            .into_iter()
            .map(|form| choice(form.as_str(), form.write(hour), false, form == forms.time))
            .collect(),
        amounts: AmountForm::ALL
            .into_iter()
            .map(|form| {
                let by_language = form == AmountForm::Language;
                let example = form.write(language, EXAMPLE_CENTS);
                choice(form.as_str(), example, by_language, form == forms.amount)
            })
            .collect(),
    }
}

/// The fields of the form, as posted.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    date: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    amount: String,
}

impl Fields {
    /// The forms chosen; `None` for a name that is none of them.
    fn chosen(&self) -> Option<WrittenForms> {
        Some(WrittenForms {
            date: DateForm::from_name(&self.date)?,
            time: TimeForm::from_name(&self.time)?,
            amount: AmountForm::from_name(&self.amount)?,
        })
    }
}

/// `POST /equipe/admin/aparencia/formas`: saves how dates, times and amounts are written.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let chosen = fields.chosen();
    let shown = Shown {
        row_version: fields.row_version,
        forms: chosen,
        ..Shown::of(&appearance)
    };
    let Some(forms) = chosen else {
        let message = state.inner.i18n.get("appearance-forms-error");
        let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, message));
        return page(&state, &session, &appearance, Some(shown), None, refused).await;
    };
    let command = AppearanceCommand::Forms {
        forms,
        row_version: fields.row_version,
    };
    after(&state, &session, &settings, command, Some(shown), "formas").await
}
