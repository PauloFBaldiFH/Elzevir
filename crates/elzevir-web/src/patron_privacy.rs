// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff anonymizing a patron, taking a copy of their data, or deleting a record made
//! by mistake (docs/specs/circulation/lgpd.md, items 1 to 11 and 40 to 47).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_enrolment::LinksLeft;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::personal_data::Movement;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{AnonymizeSection, DeleteSection, I18n};
use serde::Deserialize;

use crate::AppState;
use crate::patron_form::{FormPage, form_page, stored_values};
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The export, anonymization and deletion parts of the edit form of patron `id`, each only for an
/// operator who may use it (docs/specs/operations/staff-profiles.md, item 43b).
pub(crate) fn section(
    session: &ActiveSession,
    id: i64,
    refused: Option<&'static str>,
) -> AnonymizeSection {
    AnonymizeSection {
        export: exports(session).then(|| format!("/equipe/leitores/{id}/exportar")),
        action: anonymizes(session).then(|| format!("/equipe/leitores/{id}/anonimizar")),
        refused,
        // Whom the patron answers for and what stops the deletion are read with the page.
        guarantees: None,
        delete: anonymizes(session).then(|| DeleteSection {
            patron: id,
            movement: Vec::new(),
            refused: None,
        }),
    }
}

/// Whom `patron` answers for, which anonymizing them undoes (guarantors.md, item 7): by name
/// those `actor` sees, and the others counted.
pub(crate) fn guarantees(
    desk: &dyn PatronDesk,
    actor: StaffId,
    patron: PatronId,
) -> Result<LinksLeft, PatronDeskError> {
    let mut links = LinksLeft::default();
    for line in desk.guarantors(patron)?.guarantees {
        let hidden = match line.patron {
            Some(guarantee) => desk.out_of_sight(actor, guarantee)?.is_some(),
            None => false,
        };
        if hidden {
            links.elsewhere += 1;
        } else {
            links.names.push(line.name);
        }
    }
    Ok(links)
}

/// The sentence on [`guarantees`].
pub(crate) fn guarantees_text(t: &I18n, links: &LinksLeft) -> Option<String> {
    crate::patron_enrolment::names_in(t, "patron-anonymize-guarantees", links)
}

/// The message that names a kind of movement on the page.
pub(crate) const fn movement_key(kind: Movement) -> &'static str {
    match kind {
        Movement::Loans => "patron-movement-loans",
        Movement::Holds => "patron-movement-holds",
        Movement::Account => "patron-movement-account",
        Movement::Restrictions => "patron-movement-restrictions",
        Movement::Notices => "patron-movement-notices",
        Movement::Messages => "patron-movement-messages",
        Movement::Requests => "patron-movement-requests",
        Movement::Cards => "patron-movement-cards",
        Movement::Lists => "patron-movement-lists",
        Movement::Guarantor => "patron-movement-guarantor",
        Movement::Donor => "patron-movement-donor",
        Movement::Desk => "patron-movement-desk",
    }
}

/// Whether `session` may take a copy of a patron's data. Koha:
/// `borrowers.view_checkout_history`, the data the copy carries.
fn exports(session: &ActiveSession) -> bool {
    session.identity.can(Permission::PatronPrivacy)
}

/// Whether `session` may anonymize a patron or delete a record made by mistake. Koha:
/// `borrowers.delete_borrowers`.
pub(crate) fn anonymizes(session: &ActiveSession) -> bool {
    session.identity.can(Permission::AnonymizePatrons)
}

/// Fields of the export form.
#[derive(Deserialize)]
pub(crate) struct ExportForm {
    csrf: String,
}

/// `POST /equipe/leitores/{id}/exportar`: the logged copy of everything kept about the
/// patron, as a JSON download (item 11).
pub(crate) async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<ExportForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, exports) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let patron = PatronId(id);
    // The export is logged before the data leaves the server, as the opening of the record.
    let outcome = tokio::task::spawn_blocking(move || {
        desk.apply(actor, PatronCommand::Export(patron))?;
        desk.export(patron)
    })
    .await;
    let document = match outcome {
        Ok(Ok(Some(document))) => document,
        Ok(Ok(None) | Err(PatronDeskError::Refused(_))) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok(body) = serde_json::to_string_pretty(&document) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [
            (
                header::CONTENT_TYPE,
                "application/json; charset=utf-8".to_owned(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"leitor-{id}.json\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    )
        .into_response()
}

/// Fields of the anonymization form and of the deletion form.
#[derive(Deserialize)]
pub(crate) struct ConfirmForm {
    csrf: String,
    /// The box that says it cannot be undone, ticked.
    confirm: Option<String>,
}

/// `POST /equipe/leitores/{id}/anonimizar`: only with the box ticked.
pub(crate) async fn anonymize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<ConfirmForm>,
) -> Response {
    end(&state, &headers, PatronId(id), &form, Ending::Anonymized).await
}

/// `POST /equipe/leitores/{id}/apagar`: a record made by mistake, only with the box ticked
/// and while nothing ever happened with it (item 46).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<ConfirmForm>,
) -> Response {
    end(&state, &headers, PatronId(id), &form, Ending::Deleted).await
}

/// The two ways a record ends, which ask for the same permission and the same box.
#[derive(Clone, Copy)]
enum Ending {
    Anonymized,
    Deleted,
}

/// Ends the record and goes back to the search, or shows the edit form with why not.
async fn end(
    state: &AppState,
    headers: &HeaderMap,
    patron: PatronId,
    form: &ConfirmForm,
    ending: Ending,
) -> Response {
    let (session, desk) = match open(state, headers, anonymizes) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let refusal = if form.confirm.as_deref() == Some("1") {
        let actor = session.identity.id;
        let writer = Arc::clone(&desk);
        let (command, done) = match ending {
            Ending::Anonymized => (
                PatronCommand::Anonymize(patron),
                "/equipe/leitores?anonimizado=1",
            ),
            Ending::Deleted => (PatronCommand::Delete(patron), "/equipe/leitores?apagado=1"),
        };
        let outcome = tokio::task::spawn_blocking(move || writer.apply(actor, command)).await;
        match outcome {
            Ok(Ok(_)) => return Redirect::to(done).into_response(),
            Ok(Err(PatronDeskError::Refused(refusal))) => refusal.message_key(),
            Ok(Err(error)) => return failed(&error),
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    } else {
        "patron-anonymize-unconfirmed"
    };
    let reader = Arc::clone(&desk);
    let stored = match tokio::task::spawn_blocking(move || reader.patron(patron)).await {
        Ok(Ok(Some(patron))) => patron,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut privacy = section(&session, patron.0, None);
    match ending {
        Ending::Anonymized => privacy.refused = Some(refusal),
        Ending::Deleted => {
            if let Some(delete) = &mut privacy.delete {
                delete.refused = Some(refusal);
            }
        }
    }
    let page = FormPage {
        action: format!("/equipe/leitores/{}/editar", patron.0),
        title: "patron-edit",
        row_version: stored.row_version,
        values: stored_values(&stored),
        typed: Vec::new(),
        sensitive: stored.covered.clone().into(),
        saved: false,
        refused: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
        password: Some(crate::patron_password::section(
            patron.0,
            stored.has_password,
            None,
            None,
        )),
        anonymize: Some(privacy),
        due_notices: Some(crate::due_notices::section(state, &stored, None, None)),
    };
    form_page(state, &session, desk, page).await
}
