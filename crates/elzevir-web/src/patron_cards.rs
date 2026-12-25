// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron cards as one PDF (docs/specs/circulation/patron-cards.md): the quick prints of
//! section 1, through the library's card printing defaults (item 46) unless
//! `[printing] patron_cards` names the library's own template.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::card_batches::{CardBatchCommand, CardBatchOutput};
use elzevir_app::card_printing::cards_to_print;
use elzevir_app::printing::{CardTexts, MAX_CARDS, PatronCard, PrintError};
use elzevir_app::staff::StaffId;
use elzevir_domain::card_design::CardOrder;
use elzevir_domain::patron::PatronId;
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::card_design_preview::printer_language;
use crate::card_print::{Print, WARNINGS, pdf_of};
use crate::patrons::{failed, open, sees_patrons, shown};
use crate::print_adjustments::separator;
use crate::session::ActiveSession;

/// Whether the operator may print the cards of a patron search, as `print` checks it.
pub(crate) fn prints_patron_cards(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::sees_patrons(state, session) && state.printer.is_some()
}

/// `GET /equipe/leitores/carteirinhas?leitor=…`: the cards of the patrons named, in that
/// order, each once (carteirinhas.md, items 1 to 3).
pub(crate) async fn print(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, sees_patrons) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(printer) = state.printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut ids: Vec<PatronId> = Vec::new();
    for (name, value) in &pairs {
        if name != "leitor" {
            continue;
        }
        let Ok(id) = value.parse().map(PatronId) else {
            return (StatusCode::BAD_REQUEST, "not a patron").into_response();
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return (StatusCode::BAD_REQUEST, "no patron").into_response();
    }
    if ids.len() > MAX_CARDS {
        let refused = PrintError::TooMany {
            count: ids.len(),
            max: MAX_CARDS,
        };
        return (StatusCode::PAYLOAD_TOO_LARGE, refused.to_string()).into_response();
    }
    // The library's own template prints instead of the defaults (item 46).
    if !printer.custom_patron_cards()
        && let Some(response) = through_defaults(&state, &session, &ids).await
    {
        return response;
    }
    let t = state.library_texts();
    let texts = CardTexts {
        cardnumber: t.get("patron-cards-cardnumber"),
        expires: t.get("patron-cards-expires"),
    };
    let i18n = state.clone();
    let actor = session.identity.id;
    let typeset = tokio::task::spawn_blocking(move || {
        let t = i18n.library_texts();
        let mut cards = Vec::new();
        for id in ids {
            // One the account does not see gets no card, as one that is gone.
            match desk.out_of_sight(actor, id) {
                Ok(None) => {}
                Ok(Some(_)) => continue,
                Err(error) => return Err(Box::new(failed(&error))),
            }
            match desk.patron(id) {
                Ok(Some(patron)) => {
                    let expires = patron.fields.expires.map(|day| shown(t, day));
                    cards.push(PatronCard::new(&patron, expires));
                }
                Ok(None) => {}
                Err(error) => return Err(Box::new(failed(&error))),
            }
        }
        if cards.is_empty() {
            return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
        }
        Ok(printer.patron_cards(&cards, &texts))
    })
    .await;
    match typeset {
        Ok(Ok(Ok(pdf))) => (
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"carteirinhas.pdf\"",
                ),
            ],
            pdf,
        )
            .into_response(),
        Ok(Ok(Err(error))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
        Ok(Err(response)) => *response,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The answer when storage fails.
fn unavailable<E>(_: E) -> StatusCode {
    StatusCode::SERVICE_UNAVAILABLE
}

/// The print of `ids` through the card printing defaults (item 46): the default design on
/// the default cards sheet from position 1, with the sheet's default adjustment, the
/// patrons in the order given; read on a blocking thread. `Ok(None)` when the defaults
/// cannot print, so the built-in template does; `Err` with the answer when no patron is
/// left or storage fails.
fn defaults_print(
    state: &AppState,
    t: &I18n,
    actor: StaffId,
    ids: &[PatronId],
) -> Result<Option<(Print, elzevir_app::print_settings::CardDesignId)>, StatusCode> {
    let (Some(batches), Some(settings)) =
        (state.card_batches.as_ref(), state.print_settings.as_ref())
    else {
        return Ok(None);
    };
    let defaults = batches.card_print_defaults().map_err(unavailable)?;
    let (Some(design_id), Some(sheet_id)) = (defaults.design, defaults.sheet) else {
        return Ok(None);
    };
    let design = settings.card_design(design_id).map_err(unavailable)?;
    let stored = settings.sheet(sheet_id).map_err(unavailable)?;
    let (Some(design), Some(stored)) = (design, stored) else {
        return Ok(None);
    };
    let Ok(sheet) = Sheet::new(stored.fields.geometry) else {
        return Ok(None);
    };
    let adjustment = match stored.fields.adjustment {
        Some(id) => settings
            .adjustment(id)
            .map_err(unavailable)?
            .and_then(|row| row.fields.adjustment().ok())
            .unwrap_or(Adjustment::NONE),
        None => Adjustment::NONE,
    };
    let read = batches.card_data(actor, ids).map_err(unavailable)?;
    let front = design.fields.design;
    let language = front.date_language.resolve(printer_language(t));
    let cards = cards_to_print(&read, CardOrder::AsListed, language);
    if cards.values.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    let images = settings.images().map_err(unavailable)?;
    let sizes = images
        .iter()
        .map(|image| {
            let size = elzevir_domain::card_design::ImageSize {
                width: image.width,
                height: image.height,
            };
            (image.id.0, size)
        })
        .collect();
    let print = Print {
        sheet,
        adjustment,
        front,
        back: None,
        start: 1,
        cards,
        sizes,
    };
    Ok(Some((print, design_id)))
}

/// The cards of `ids` through the defaults, audited as every print is (item 44), with the
/// print report's count in [`WARNINGS`]; `None` when the defaults cannot print.
async fn through_defaults(
    state: &AppState,
    session: &ActiveSession,
    ids: &[PatronId],
) -> Option<Response> {
    let (Some(printer), Some(settings), Some(batches)) = (
        state.label_printer.clone(),
        state.print_settings.clone(),
        state.card_batches.clone(),
    ) else {
        return None;
    };
    let reading = state.clone();
    let wanted = ids.to_vec();
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        defaults_print(&reading, reading.library_texts(), actor, &wanted)
    })
    .await;
    let (print, design) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return None,
        Ok(Err(status)) => return Some(status.into_response()),
        Err(_) => return Some(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let separator = separator(state.library_texts());
    let Some((pdf, report)) = pdf_of(printer, Arc::clone(&settings), print, separator).await else {
        return Some(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    let command = CardBatchCommand::Print {
        batch: None,
        cards: report.cards,
        design,
    };
    // No card leaves the server unless the print is in the audit log.
    match crate::card_batches::submit(session, batches, command).await {
        Ok(Ok(CardBatchOutput::Printed)) => {}
        Ok(_) => return Some(StatusCode::SERVICE_UNAVAILABLE.into_response()),
        Err(response) => return Some(*response),
    }
    Some(
        (
            [
                (header::CONTENT_TYPE, "application/pdf".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"carteirinhas.pdf\"".to_owned(),
                ),
                (
                    header::HeaderName::from_static(WARNINGS),
                    report.count().to_string(),
                ),
            ],
            pdf,
        )
            .into_response(),
    )
}
