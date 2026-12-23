// SPDX-License-Identifier: GPL-3.0-or-later
//! Quick prints through the library's printing defaults (docs/specs/catalog/labels.md,
//! item 66): the default design on the default labels sheet, with that sheet's default
//! printer adjustment.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::item_list::{ItemList, ListKind, ListLine};
use elzevir_app::label_reading::label_values;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::label_design::{Arrangement, Part, Plan, PlanWarning, plan};
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use serde::Deserialize;

use crate::AppState;
use crate::label_batches::{LIST, open};
use crate::label_print::{Print, WARNINGS, pdf_of};

/// The "Label for one Item" box of the Batches tab (item 66).
pub(crate) const ONE: &str = "/equipe/etiquetas/etiqueta";

/// The quick print routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(ONE, get(one_label))
}

/// A quick print's PDF and how many lines its print report has.
pub(crate) struct QuickPdf {
    pub(crate) pdf: Vec<u8>,
    pub(crate) warnings: usize,
}

/// Why a quick print through the defaults did not give a PDF.
pub(crate) enum QuickRefusal {
    /// The defaults name no readable design or sheet, or their ports are not connected:
    /// the caller prints another way or says so.
    NoDefaults,
    /// Storage or the program that draws labels failed.
    Failed,
}

/// The print of `items` from `start` (position 1 when not on the sheet) through the
/// defaults, read on a blocking thread.
fn print_of(state: &AppState, items: &[ItemId], start: u16) -> Result<Print, QuickRefusal> {
    let (Some(batches), Some(settings), Some(reader)) = (
        state.label_batches.as_ref(),
        state.print_settings.as_ref(),
        state.label_reader.as_ref(),
    ) else {
        return Err(QuickRefusal::NoDefaults);
    };
    let failed = |_| QuickRefusal::Failed;
    let defaults = batches
        .label_print_defaults()
        .map_err(|_| QuickRefusal::Failed)?;
    let (Some(design), Some(sheet)) = (defaults.design, defaults.sheet) else {
        return Err(QuickRefusal::NoDefaults);
    };
    let design = settings.design(design).map_err(failed)?;
    let stored = settings.sheet(sheet).map_err(failed)?;
    let (Some(design), Some(stored)) = (design, stored) else {
        return Err(QuickRefusal::NoDefaults);
    };
    let sheet = Sheet::new(stored.fields.geometry).map_err(|_| QuickRefusal::NoDefaults)?;
    let adjustment = match stored.fields.adjustment {
        Some(id) => settings
            .adjustment(id)
            .map_err(failed)?
            .and_then(|row| row.fields.adjustment().ok())
            .unwrap_or(Adjustment::NONE),
        None => Adjustment::NONE,
    };
    let sources = reader
        .label_sources(items)
        .map_err(|_| QuickRefusal::Failed)?;
    let start = if (1..=sheet.positions()).contains(&start) {
        start
    } else {
        1
    };
    Ok(Print {
        sheet,
        adjustment,
        design: design.fields.design,
        start,
        values: sources.iter().map(label_values).collect(),
    })
}

/// The PDF of `items` from `start` through the defaults (item 66).
pub(crate) async fn defaults_pdf(
    state: &AppState,
    items: Vec<ItemId>,
    start: u16,
) -> Result<QuickPdf, QuickRefusal> {
    let Some(printer) = state.label_printer.clone() else {
        return Err(QuickRefusal::NoDefaults);
    };
    let reading = state.clone();
    let print = tokio::task::spawn_blocking(move || print_of(&reading, &items, start))
        .await
        .map_err(|_| QuickRefusal::Failed)??;
    let (pdf, report) = pdf_of(Arc::clone(&printer), print)
        .await
        .ok_or(QuickRefusal::Failed)?;
    Ok(QuickPdf {
        pdf,
        warnings: report.count(),
    })
}

/// The label the defaults print for one Item, drawn by itself.
pub(crate) struct Spine {
    /// The drawing.
    pub(crate) svg: String,
    /// Its lines, for who does not see the drawing.
    pub(crate) lines: Vec<String>,
    /// Whether some text does not fit the label.
    pub(crate) cut: bool,
}

/// The label of `item` through the defaults, as if its call number were `number`
/// (item 81). Nothing is saved. It blocks, so call it on a blocking thread.
pub(crate) fn spine_with(
    state: &AppState,
    item: ItemId,
    number: &str,
) -> Result<Spine, QuickRefusal> {
    let own_template = state
        .printer
        .as_ref()
        .is_some_and(|printer| printer.custom_spine_labels());
    let printer = state
        .label_printer
        .as_ref()
        .filter(|_| !own_template)
        .ok_or(QuickRefusal::NoDefaults)?;
    let mut print = print_of(state, &[item], 1)?;
    let shows_number = print.design.arrangement != Arrangement::BarcodeOnly
        && print
            .design
            .elements
            .iter()
            .any(|element| element.parts.contains(&Part::CallNumber));
    if !shows_number {
        return Err(QuickRefusal::NoDefaults);
    }
    let values = print.values.first_mut().ok_or(QuickRefusal::Failed)?;
    values.0.retain(|(part, _)| *part != Part::CallNumber);
    values.0.push((Part::CallNumber, number.to_owned()));
    let label = plan(
        &print.sheet,
        &print.adjustment,
        &print.design,
        1,
        &print.values,
        printer.measure(),
    )
    .ok()
    .and_then(Plan::first_alone)
    .ok_or(QuickRefusal::Failed)?;
    Ok(Spine {
        svg: printer
            .label_svg(&label)
            .map_err(|_| QuickRefusal::Failed)?,
        lines: label
            .labels
            .iter()
            .flat_map(|label| &label.lines)
            .map(|line| line.text.clone())
            .collect(),
        cut: label
            .warnings
            .iter()
            .any(|warning| matches!(warning, PlanWarning::Cut { .. })),
    })
}

/// What the "Label for one Item" box sends.
#[derive(Debug, Deserialize)]
pub(crate) struct OneLabel {
    codigo: String,
    inicio: Option<u16>,
}

/// `GET /equipe/etiquetas/etiqueta?codigo=…&inicio=…`: the label of the Item with that
/// barcode, from that position, through the defaults (item 66). A barcode no Item has,
/// or defaults that cannot print, go back to the Batches tab, which says why.
async fn one_label(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<OneLabel>,
) -> Response {
    if let Err(response) = open(&state, &headers) {
        return *response;
    }
    let barcode = asked.codigo.trim().to_owned();
    let back = |reason: &str| {
        // Serializing one pair of strings cannot fail.
        let query = serde_urlencoded::to_string([(reason, barcode.as_str())]).unwrap_or_default();
        Redirect::to(&format!("{LIST}?{query}")).into_response()
    };
    let Ok(list) = ItemList::read(ListKind::Barcodes, &barcode) else {
        return back("sem_exemplar");
    };
    let lines = match crate::item_batches::lines_of(&state, list).await {
        Ok((lines, _, _)) => lines,
        Err(response) => return *response,
    };
    // A barcode is one word, so the list has one line at most.
    let Some(ListLine::Found { item, .. }) = lines.into_iter().next() else {
        return back("sem_exemplar");
    };
    match defaults_pdf(&state, vec![item.item], asked.inicio.unwrap_or(1)).await {
        Ok(printed) => (
            [
                (header::CONTENT_TYPE, "application/pdf".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"etiqueta.pdf\"".to_owned(),
                ),
                (
                    header::HeaderName::from_static(WARNINGS),
                    printed.warnings.to_string(),
                ),
            ],
            printed.pdf,
        )
            .into_response(),
        Err(QuickRefusal::NoDefaults) => back("sem_padroes"),
        Err(QuickRefusal::Failed) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
