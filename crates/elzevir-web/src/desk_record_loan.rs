// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimal record in the patron's record: a book of the library that nobody has
//! cataloged is registered and lent without leaving the patron
//! (docs/specs/circulation/desk-record.md, section 5).

use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{CodeList, DeskRecordForm, DeskRecordOffer};
use serde::Deserialize;

use crate::AppState;
use crate::chosen_due::ChosenDue;
use crate::circulation::{self, CirculationForm, Outcome};
use crate::desk_records::{Said, Stopped, Typed, created, creates, filled, register};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The form of the patron's record that carries the fields, which are drawn inside another.
const OWNER: &str = "patron-desk-record-form";

/// The loan the record is created for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Lending {
    csrf: String,
    codigo: String,
    titulo: String,
    autor: String,
    isbn: String,
    politica: String,
    confirmado: String,
    desk: i64,
    on_site: Option<String>,
    /// The box that marks the loan to renew itself (automatic-renewal.md, item 1).
    automatic_renewal: Option<String>,
    /// The list of codes in its field, which every operation keeps.
    codes: String,
    /// The date the loan is until, when another was chosen (checkout.md, item 33).
    due: String,
    keep_due: Option<String>,
}

/// What the record of the patron offers for `code`, which nothing in the collection has:
/// the form to who may create, and whom to ask to the others (item 18). Nothing where the
/// library has no minimal records.
pub(crate) async fn offer(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
) -> Option<DeskRecordOffer> {
    state.quality_rules.as_ref()?;
    let form = if creates(state, session) {
        let form = filled(state, Typed::read(code), &mut Said::default()).await?;
        // The next reading goes to the barcode box, so the focus stays there (item 19).
        Some(DeskRecordForm {
            owner: Some(OWNER),
            unfocused: true,
            ..form
        })
    } else {
        None
    };
    Some(DeskRecordOffer {
        form,
        open: false,
        refused: None,
        refused_href: None,
    })
}

/// `POST /equipe/leitores/{id}/registro-minimo`: creates the record and lends it, two
/// commands in a row (items 20 to 23).
pub(crate) async fn register_and_lend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Lending>,
) -> Response {
    let opened = match circulation::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let session = &opened.0;
    if state.quality_rules.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !creates(&state, session) {
        return crate::refusal::lacks(&[Permission::FastCataloging]);
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let desk = BranchId(form.desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(&state, session, desk, Permission::OperateDesk).await
    {
        return refusal;
    }
    let Some(chosen) = ChosenDue::posted(&form.due, form.keep_due.is_some()) else {
        return (StatusCode::BAD_REQUEST, "invalid due date").into_response();
    };
    // Read before the record is created, so nothing stays half done when it cannot be.
    let on_site = match circulation::lends_on_site(&state, form.on_site.is_some()).await {
        Ok(on_site) => on_site,
        Err(status) => return status.into_response(),
    };
    let typed = Typed {
        csrf: form.csrf,
        codigo: form.codigo,
        titulo: form.titulo,
        autor: form.autor,
        isbn: form.isbn,
        politica: form.politica,
        confirmado: form.confirmado,
    };
    let patron = PatronId(id);
    let automatic_renewal = form.automatic_renewal.is_some();
    match register(&state, session, &typed, desk).await {
        Ok(instance) => {
            let said = created(&state, instance, "desk-record-created-patron").await;
            let said = said.map(circulation::ok);
            let loan = CirculationForm::lending(
                typed.codigo,
                desk,
                (on_site, automatic_renewal),
                form.codes,
                (form.due, form.keep_due),
            );
            let asked = (&loan, None);
            circulation::operate(&state, &headers, opened, (patron, None), asked, said).await
        }
        Err(Stopped::Said(said)) => {
            let Some(offer) = returned(&state, typed, *said).await else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let outcome = Outcome {
                desk: Some(desk),
                on_site,
                automatic_renewal,
                codes: CodeList::kept(form.codes),
                desk_record: Some(offer),
                chosen_due: Some(chosen),
                ..Outcome::default()
            };
            let (session, patrons, loans) = opened;
            let ports = (patrons, loans);
            Box::pin(circulation::page(
                &state, &session, &headers, ports, patron, outcome,
            ))
            .await
        }
        Err(Stopped::Answer(response)) => *response,
    }
}

/// The form back with what stopped it, open and with the focus in it (item 21).
async fn returned(state: &AppState, typed: Typed, mut said: Said) -> Option<DeskRecordOffer> {
    let form = filled(state, typed, &mut said).await?;
    Some(DeskRecordOffer {
        form: Some(DeskRecordForm {
            owner: Some(OWNER),
            ..form
        }),
        open: true,
        refused: said.refused,
        refused_href: said.refused_href,
    })
}
