// SPDX-License-Identifier: GPL-3.0-or-later
//! The citation and interchange formats of one record, for the staff and for the OPAC
//! (docs/specs/catalog/citation-and-interchange.md, items 1 to 5), and its catalog card
//! and ABNT reference (docs/specs/catalog/catalog-card.md).

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use elzevir_app::citation::{CatalogCard, CitationFormat, Reference, card_and_reference, cite};
use elzevir_app::export::{
    ExportOptions, MarcRecord, RecordExportError, marc_record, public_marc_record,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{CardDialog, CardView};
use serde::Deserialize;

use crate::AppState;
use crate::staff::current_session;

/// `?format=`.
#[derive(Deserialize)]
pub(crate) struct FormatParams {
    format: Option<String>,
}

/// Why the record did not come out.
pub(crate) enum Refusal {
    /// The Instance does not exist, or the OPAC does not show it.
    Missing,
    /// The record cannot be written as MARC, with the reason.
    Unwritable(String),
    /// The catalog could not be read.
    Unavailable,
}

/// `GET /equipe/acervo/instancia/{id}/citacao?format=ris|bibtex|mods|dc` (item 1).
pub(crate) async fn staff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FormatParams>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(format) = params.format.as_deref().and_then(CitationFormat::of) else {
        return (StatusCode::BAD_REQUEST, "unknown format").into_response();
    };
    match written(&state, &headers, InstanceId(id), format, Reader::Staff).await {
        Ok(text) => attachment(id, format, text),
        Err(refusal) => staff_refusal(refusal),
    }
}

/// What the staff sees when the record did not come out.
fn staff_refusal(refusal: Refusal) -> Response {
    match refusal {
        Refusal::Missing => (StatusCode::NOT_FOUND, "no such record").into_response(),
        // Staff only: the reason helps the cataloguer find what to fix in the record.
        Refusal::Unwritable(failure) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the record cannot be exported: {failure}"),
        )
            .into_response(),
        Refusal::Unavailable => {
            (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
        }
    }
}

/// `GET /equipe/acervo/instancia/{id}/ficha`: the dialog with the Instance's catalog card
/// and ABNT reference (docs/specs/catalog/catalog-card.md, items 1 to 3, 14 and 17).
pub(crate) async fn card_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (card, reference) = match card_of(&state, &headers, InstanceId(id)).await {
        Ok(both) => both,
        Err(refusal) => return staff_refusal(refusal),
    };
    let cataloguer = state.inner.config.cataloguer.as_ref();
    let page = CardDialog {
        t: &state.inner.i18n,
        id,
        cataloguer_missing: cataloguer.is_none_or(|named| named.registration().is_none()),
        card_text: card.text(),
        card: CardView {
            call_number: card.call_number,
            heading: card.heading,
            body: card.body,
            paragraphs: card.paragraphs,
            tracings: card.tracings,
            classification: card.classification,
            prepared_by: prepared_by_parts(card.prepared_by, cataloguer),
        },
        reference_text: reference.text(),
        before: reference.before,
        title: reference.title,
        after: reference.after,
    };
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// `GET /equipe/acervo/instancia/{id}/ficha.pdf`: the catalog card typeset for printing
/// (docs/specs/catalog/catalog-card.md, item 17).
pub(crate) async fn card_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(printer) = state.printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let card = match card_of(&state, &headers, InstanceId(id)).await {
        Ok((card, _)) => card,
        Err(refusal) => return staff_refusal(refusal),
    };
    let typeset = tokio::task::spawn_blocking(move || printer.catalog_card(&card)).await;
    match typeset {
        Ok(Ok(pdf)) => (
            [
                (header::CONTENT_TYPE, "application/pdf".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("inline; filename=\"ficha-{id}.pdf\""),
                ),
            ],
            pdf,
        )
            .into_response(),
        Ok(Err(failure)) => {
            (StatusCode::INTERNAL_SERVER_ERROR, failure.to_string()).into_response()
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The cataloguer line split before its registration number, so a narrow screen never
/// breaks the number at its hyphen (`CRB-` / `9/0000`).
fn prepared_by_parts(
    line: Option<String>,
    cataloguer: Option<&elzevir_app::citation::Cataloguer>,
) -> Option<(String, String)> {
    let line = line?;
    if let Some(number) = cataloguer.and_then(elzevir_app::citation::Cataloguer::registration)
        && let Some(lead) = line.strip_suffix(number)
    {
        return Some((lead.to_owned(), number.to_owned()));
    }
    Some((line, String::new()))
}

/// The catalog card, with the line naming the library's cataloguer (item 19), and the
/// ABNT reference of an Instance, from its staff MARC record.
async fn card_of(
    state: &AppState,
    headers: &HeaderMap,
    id: InstanceId,
) -> Result<(CatalogCard, Reference), Refusal> {
    let origin = crate::catalog::request_origin(state, headers);
    let accessed = crate::patrons::today(state);
    let worker = state.clone();
    let (mut card, reference) = tokio::task::spawn_blocking(move || {
        let deposit = origin.and_then(|origin| deposit_url(&worker, id, &origin));
        let records = &*worker.inner.staff_ports.records;
        let limits = &ExportOptions::default().limits;
        match card_and_reference(records, id, limits, (deposit.as_deref(), accessed)) {
            Ok(Some(both)) => Ok(both),
            Ok(None) => Err(Refusal::Missing),
            Err(error) => Err(export_refusal(error)),
        }
    })
    .await
    .unwrap_or(Err(Refusal::Unavailable))?;
    card.prepared_by = state.inner.config.cataloguer.as_ref().map(|cataloguer| {
        let t = &state.inner.i18n;
        match cataloguer.registration() {
            Some(registration) => t.get_texts(
                "card-prepared-by",
                &[("name", cataloguer.name()), ("registration", registration)],
            ),
            None => t.get_with("card-prepared-by-name", "name", cataloguer.name()),
        }
    });
    Ok((card, reference))
}

fn export_refusal(error: RecordExportError) -> Refusal {
    match error {
        RecordExportError::Failure(failure) => Refusal::Unwritable(failure.to_string()),
        RecordExportError::Read(_) => Refusal::Unavailable,
    }
}

/// `GET /record/{id}/export?format=ris|bibtex|mods|dc` (item 2): only what the OPAC
/// shows, and no reason for the visitor when the record cannot be written.
pub(crate) async fn opac(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<FormatParams>,
) -> Response {
    let Ok(id) = id.parse::<i64>() else {
        return crate::opac::not_found(&state);
    };
    let Some(format) = params.format.as_deref().and_then(CitationFormat::of) else {
        return (StatusCode::BAD_REQUEST, "unknown format").into_response();
    };
    let patron = crate::opac_rules::signed_in(&state, &headers);
    let reader = Reader::Opac(patron);
    match written(&state, &headers, InstanceId(id), format, reader).await {
        Ok(text) => attachment(id, format, text),
        Err(Refusal::Missing | Refusal::Unwritable(_)) => {
            let name = params.format.unwrap_or_default();
            let address = |kept| format!("/record/{kept}/export?format={name}");
            crate::opac::missing(&state, InstanceId(id), patron, address).await
        }
        Err(Refusal::Unavailable) => crate::opac::unavailable(),
    }
}

/// Who asks for a record's citation.
#[derive(Clone, Copy)]
pub(crate) enum Reader {
    /// The staff, for any record.
    Staff,
    /// The OPAC, with the patron signed in, if any: only what it shows them.
    Opac(Option<PatronId>),
}

/// The record in `format`, when `reader` sees it.
async fn written(
    state: &AppState,
    headers: &HeaderMap,
    id: InstanceId,
    format: CitationFormat,
    reader: Reader,
) -> Result<String, Refusal> {
    let origin = crate::catalog::request_origin(state, headers);
    let worker_state = state.clone();
    tokio::task::spawn_blocking(move || {
        let record = record_for(&worker_state, id, reader)?;
        let deposit = origin.and_then(|origin| deposit_url(&worker_state, id, &origin));
        Ok(cite(&record, id, deposit.as_deref(), format))
    })
    .await
    .unwrap_or(Err(Refusal::Unavailable))
}

/// The MARC21 record of `id`, when `reader` sees it: for the OPAC, only what it shows. It
/// reads the catalog, so it runs on a blocking thread.
pub(crate) fn record_for(
    state: &AppState,
    id: InstanceId,
    reader: Reader,
) -> Result<MarcRecord, Refusal> {
    let records = &*state.inner.staff_ports.records;
    let limits = &ExportOptions::default().limits;
    let read = if let Reader::Opac(patron) = reader {
        let sight = crate::opac_rules::sight_of(state, patron);
        let visible = state
            .inner
            .opac
            .catalog
            .instance(id)
            .map_err(|_| Refusal::Unavailable)?
            .is_some_and(|instance| instance.is_seen(sight));
        if !visible {
            return Err(Refusal::Missing);
        }
        public_marc_record(records, id, limits)
    } else {
        marc_record(records, id, limits)
    };
    read.map_err(export_refusal)?.ok_or(Refusal::Missing)
}

/// The address of the Instance's published deposit, when it has one (item 5). A
/// repository that cannot answer leaves it out rather than failing the export.
pub(crate) fn deposit_url(state: &AppState, id: InstanceId, origin: &str) -> Option<String> {
    let deposit = state
        .modules
        .repository()?
        .port
        .for_instance(id)
        .ok()
        .flatten()?;
    Some(format!("{origin}/repository/{:032x}", deposit.0))
}

fn attachment(id: i64, format: CitationFormat, text: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, format.content_type().to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"elzevir-{id}{}\"",
                    format.file_suffix()
                ),
            ),
        ],
        text,
    )
        .into_response()
}
