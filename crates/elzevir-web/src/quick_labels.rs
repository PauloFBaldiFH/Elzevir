// SPDX-License-Identifier: GPL-3.0-or-later
//! Quick prints through the library's printing defaults (docs/specs/catalog/labels.md,
//! item 66): the default design on the default labels sheet, with that sheet's default
//! printer adjustment.

use std::sync::Arc;

use elzevir_app::label_reading::label_values;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::print_sheet::{Adjustment, Sheet};

use crate::AppState;
use crate::label_print::{Print, pdf_of};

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
