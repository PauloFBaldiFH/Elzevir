// SPDX-License-Identifier: GPL-3.0-or-later
//! What `elzevir.toml` says for the choices of a group, and bringing it into the library's
//! own choices (docs/specs/operations/policy-choices.md, item 30).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError, Policies,
    PolicyRows, choice_permission, in_file,
};
use elzevir_web_templates::{FileValues, I18n};
use serde::Deserialize;

use super::{PAGE, open, page, read, refusal_text, said_all, saved, value_text};
use crate::AppState;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The choices of `group` that the file sets, the library has not saved and the account may
/// change, with the file's values.
fn to_bring(
    file: &Policies,
    rows: &PolicyRows,
    session: &ActiveSession,
    group: &str,
) -> Vec<(ChoiceKey, ChoiceValue)> {
    ChoiceKey::ALL
        .into_iter()
        .filter(|choice| choice.info().group == group && !saved(rows, *choice))
        .filter(|choice| session.identity.can(choice_permission(*choice)))
        .filter_map(|choice| in_file(file, choice).map(|(value, _)| (choice, value)))
        .collect()
}

/// What the group's button brings, as the page shows it, when there is something to bring.
pub(super) fn offered(
    t: &I18n,
    (file, rows): (&Policies, &PolicyRows),
    session: &ActiveSession,
    group: &'static str,
) -> Option<FileValues> {
    let values = to_bring(file, rows, session, group);
    // Every choice of a group is kept in one row, so its version answers for them all.
    let row_version = rows.version(values.first()?.0);
    let values: Vec<_> = values
        .into_iter()
        .map(|(choice, value)| (choice, Some(value)))
        .collect();
    Some(FileValues {
        group,
        row_version,
        hint: t.get_with("choices-take-file-hint", "choices", &said_all(t, &values)),
    })
}

/// The file's value for `choice` when the library's saved one differs and so hides it.
pub(super) fn hidden(
    t: &I18n,
    file: &Policies,
    choice: ChoiceKey,
    (in_use, saved): (ChoiceValue, bool),
) -> Option<String> {
    let (value, key) = in_file(file, choice)?;
    (saved && value != in_use).then(|| {
        t.get_texts(
            "choice-file-hidden",
            &[("key", key), ("value", &value_text(t, choice, Some(value)))],
        )
    })
}

/// The fields of a group's button.
#[derive(Deserialize)]
pub(crate) struct BringFields {
    csrf: String,
    row_version: i64,
    group: String,
}

/// `POST /equipe/admin/escolhas/do-arquivo`: saves what the file sets for the choices of a
/// group that the library has not saved, over the version read.
pub(crate) async fn bring(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<BringFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let shown = match read(&store, None, crate::circulation::now(&state)).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let values: Vec<_> = to_bring(&shown.file, &shown.rows, &session, &fields.group)
        .into_iter()
        .map(|(choice, value)| (Choice(choice), value))
        .collect();
    let t = &state.inner.i18n;
    let because = |message| Some((StatusCode::UNPROCESSABLE_ENTITY, message));
    if values.is_empty() {
        let refusal = because(t.get("choices-error-nothing-in-file"));
        return page(&state, &session, &shown, None, refusal).await;
    }
    let command = CirculationSettingsCommand::TakeFile {
        values,
        row_version: fields.row_version,
    };
    let writer = Arc::clone(&store);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CirculationSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => {
            crate::access_limits::refresh(&state).await;
            Redirect::to(&format!("{PAGE}?feito=arquivo")).into_response()
        }
        Err(CirculationSettingsError::Refused(refusal)) => {
            // What is stored now, so the person sees what the other change left.
            match read(&store, None, crate::circulation::now(&state)).await {
                Ok(shown) => {
                    let refusal = because(refusal_text(t, refusal));
                    page(&state, &session, &shown, None, refusal).await
                }
                Err(response) => *response,
            }
        }
        Err(CirculationSettingsError::Busy | CirculationSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
