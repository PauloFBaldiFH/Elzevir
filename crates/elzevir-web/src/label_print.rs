// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of a label batch or of a few Items chosen on the spot
//! (docs/specs/catalog/labels.md, items 61 to 63): the design, sheet, printer adjustment
//! and starting position, the first page drawn as SVG from the same plan as the PDF, the
//! print report, and the PDF.
//!
//! The form is a plain `GET` form: choosing again redraws the page, so it works without
//! script, and its address can be kept.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::label_batches::{LabelBatchId, LabelBatches, MAX_ENTRIES};
use elzevir_app::label_printing::range::{range_design, range_values};
use elzevir_app::label_printing::{
    AdjustmentChoice, PrintAsked, PrintOffers, PrintReport, Spot, csv, csv_row, print_offers,
    prints_barcode,
};
use elzevir_app::label_reading::{LabelReader, LabelSource, label_values};
use elzevir_app::print_settings::{AdjustmentId, DesignId, PrintSettings, SheetId};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::label_design::{Design, LabelValues, Measure, Plan, PlanWarning, plan};
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_domain::symbology::SymbolRefusal;
use elzevir_web_templates::{I18n, PrintChoice, StaffLabelPrint, StartPosition};

use crate::label_batch_ways::listed_items;
use crate::label_batches::{LIST, open, page_of};
use crate::label_design_form::part_name;
use crate::label_designs::{sheet_name, shown_name};
use crate::print_adjustments::tabs;
use crate::session::ActiveSession;
use crate::spine_labels::FROM;
use crate::{AppState, render};

/// The print form's routes (item 61).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/etiquetas/lotes/{id}/impressao", get(form))
        .route("/equipe/etiquetas/lotes/{id}/impressao/pdf", get(pdf))
        .route(LISTED, get(listed_form))
        .route("/equipe/etiquetas/impressao/pdf", get(listed_pdf))
        .route("/equipe/etiquetas/lotes/{id}/impressao/csv", get(csv_file))
        .route("/equipe/etiquetas/impressao/csv", get(listed_csv))
}

/// The print form of Items chosen on the spot (item 61): the checked entries of a batch,
/// or the catalog selection's Items, named by `item` and `head` fields.
pub(crate) const LISTED: &str = "/equipe/etiquetas/impressao";

/// What a print takes its Items from.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    /// A batch's entries, in order.
    Batch(LabelBatchId),
    /// Items chosen on the spot, and the `head` and `item` fields that named them, which
    /// the form sends again.
    Listed {
        items: Vec<ItemId>,
        fields: Vec<(String, String)>,
    },
    /// A barcode range (items 71 and 72): its numbers, those an Item already holds, and
    /// the fields that named it, which the form sends again.
    Range {
        numbers: Vec<String>,
        held: Vec<String>,
        fields: Vec<(String, String)>,
    },
}

impl Source {
    /// Where the form asks again.
    fn form_url(&self) -> String {
        match self {
            Self::Batch(id) => print_page_of(*id),
            Self::Listed { .. } => LISTED.to_owned(),
            Self::Range { .. } => crate::label_ranges::RANGE_PRINT.to_owned(),
        }
    }

    /// The file's name with `extension` (items 63 and 64).
    fn file_name(&self, extension: &str) -> String {
        match self {
            Self::Batch(id) => format!("etiquetas-lote-{}.{extension}", id.0),
            Self::Listed { .. } => format!("etiquetas.{extension}"),
            Self::Range { .. } => format!("etiquetas-faixa.{extension}"),
        }
    }

    /// The form's address with `query`, where a download with nothing to give goes back.
    fn back_to_form(&self, query: Option<String>) -> Response {
        let back = match query {
            Some(query) => format!("{}?{query}", self.form_url()),
            None => self.form_url(),
        };
        Redirect::to(&back).into_response()
    }
}

/// The address of a batch's print form.
pub(crate) fn print_page_of(id: LabelBatchId) -> String {
    format!("{}/impressao", page_of(id))
}

/// What the form asks for. A missing field takes the preferred choice; `ajuste` empty
/// prints without an adjustment.
#[derive(Debug, Default)]
pub(crate) struct PrintParams {
    desenho: Option<i64>,
    folha: Option<i64>,
    ajuste: Option<String>,
    inicio: Option<u16>,
}

impl PrintParams {
    /// The choices among the query's fields; a number that does not read is no choice.
    pub(crate) fn of(pairs: &[(String, String)]) -> Self {
        let field = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        Self {
            desenho: field("desenho").and_then(|value| value.parse().ok()),
            folha: field("folha").and_then(|value| value.parse().ok()),
            ajuste: field("ajuste").map(str::to_owned),
            inicio: field("inicio").and_then(|value| value.parse().ok()),
        }
    }

    fn asked(&self) -> PrintAsked {
        let adjustment = match self.ajuste.as_deref().map(str::trim) {
            None => AdjustmentChoice::SheetDefault,
            Some("") => AdjustmentChoice::None,
            Some(text) => text.parse().map_or(AdjustmentChoice::SheetDefault, |id| {
                AdjustmentChoice::Chosen(AdjustmentId(id))
            }),
        };
        PrintAsked {
            design: self.desenho.map(DesignId),
            sheet: self.folha.map(SheetId),
            adjustment,
        }
    }
}

/// Everything a print reads: the rows to choose from, what each Item prints, and the
/// values of each label.
pub(crate) struct Read {
    offers: PrintOffers,
    sources: Vec<LabelSource>,
    values: Vec<LabelValues>,
    /// Whether every label prints as *barcode only*: a barcode range (item 72).
    barcodes_only: bool,
}

/// Reads the Items of `source` and the rows of the form, or `None` when there is no such
/// batch.
fn read_all(
    batches: &dyn LabelBatches,
    settings: &dyn PrintSettings,
    reader: &dyn LabelReader,
    source: Source,
    asked: PrintAsked,
) -> Result<Option<Read>, String> {
    let (items, numbers) = match source {
        Source::Batch(id) => match batches.label_batch_items(id).map_err(|e| e.to_string())? {
            Some(items) => (items, None),
            None => return Ok(None),
        },
        // One print takes at most MAX_ENTRIES Items (item 63): more are not read.
        Source::Listed { items, .. } if items.len() > MAX_ENTRIES => (Vec::new(), None),
        Source::Listed { items, .. } => (items, None),
        Source::Range { numbers, .. } => (Vec::new(), Some(numbers)),
    };
    let defaults = batches.label_print_defaults().map_err(|e| e.to_string())?;
    let mut designs = settings.designs().map_err(|e| e.to_string())?;
    if numbers.is_some() {
        // A range prints barcodes, so only designs that print one are offered (item 72).
        designs.retain(|row| prints_barcode(&row.fields.design));
    }
    let sheets = settings.sheets().map_err(|e| e.to_string())?;
    let adjustments = settings.adjustments().map_err(|e| e.to_string())?;
    let sources = reader.label_sources(&items).map_err(|e| e.to_string())?;
    let values = match &numbers {
        Some(numbers) => range_values(numbers),
        None => sources.iter().map(label_values).collect(),
    };
    Ok(Some(Read {
        offers: print_offers(designs, sheets, adjustments, defaults, asked),
        sources,
        values,
        barcodes_only: numbers.is_some(),
    }))
}

/// What a plan gave: its first page as SVG, if it could be drawn, and its report.
struct Printed {
    svg: Option<String>,
    report: PrintReport,
}

/// What one print lays out: the sheet, adjustment, design, start and values.
pub(crate) struct Print {
    pub(crate) sheet: Sheet,
    pub(crate) adjustment: Adjustment,
    pub(crate) design: Design,
    pub(crate) start: u16,
    pub(crate) values: Vec<LabelValues>,
}

/// The plan of `print` and its report; `None` when the start is not on the sheet.
fn planned(print: &Print, measure: &dyn Measure) -> Option<(Plan, PrintReport)> {
    let planned = plan(
        &print.sheet,
        &print.adjustment,
        &print.design,
        print.start,
        &print.values,
        measure,
    )
    .ok()?;
    let report = PrintReport::of(
        &planned,
        &print.values,
        print.design.arrangement,
        print.start,
        print.sheet.positions(),
    );
    Some((planned, report))
}

/// Plans `print` and draws its first page; `None` without a program to measure text.
async fn printed(printer: Option<Arc<dyn LabelPrinter>>, print: Print) -> Option<Printed> {
    let printer = printer?;
    let done = tokio::task::spawn_blocking(move || {
        let (planned, report) = planned(&print, printer.measure())?;
        // A failed drawing still leaves the report; the PDF answers for itself.
        let svg = if planned.labels.is_empty() {
            None
        } else {
            printer.label_svg(&planned).ok()
        };
        Some(Printed { svg, report })
    })
    .await;
    done.ok().flatten()
}

/// The words of a barcode refusal (item 40).
pub(crate) fn refusal_text(t: &I18n, refusal: SymbolRefusal) -> String {
    let character =
        |key: &str, character: char| t.get_with(key, "character", &character.to_string());
    match refusal {
        SymbolRefusal::Empty => t.get("label-print-refusal-empty"),
        SymbolRefusal::Code39Character { character: c } => {
            character("label-print-refusal-code39", c)
        }
        SymbolRefusal::Mod10Character { character: c } => character("label-print-refusal-mod10", c),
        SymbolRefusal::Code128Character { character: c } => {
            character("label-print-refusal-code128", c)
        }
        SymbolRefusal::Ean13Length { length } => t.get_numbers(
            "label-print-refusal-ean13-length",
            &[("length", u64::try_from(length).unwrap_or(u64::MAX))],
        ),
        SymbolRefusal::Ean13Character { character: c } => {
            character("label-print-refusal-ean13-character", c)
        }
        SymbolRefusal::Ean13CheckDigit { expected, found } => t.get_numbers(
            "label-print-refusal-ean13-check",
            &[
                ("expected", u64::from(expected)),
                ("found", u64::from(found)),
            ],
        ),
        SymbolRefusal::TwoOfFiveCharacter { character: c } => {
            character("label-print-refusal-two-of-five", c)
        }
    }
}

/// The report's lines in words, in the report's order (item 62).
fn report_lines(t: &I18n, report: &PrintReport) -> Vec<String> {
    let at = |key: &str, spot: Spot, more: &[(&str, &str)]| {
        let (page, position) = (spot.page.to_string(), spot.position.to_string());
        let mut texts = vec![("page", page.as_str()), ("position", position.as_str())];
        texts.extend_from_slice(more);
        t.get_texts(key, &texts)
    };
    let mut lines: Vec<String> = report
        .without_barcode
        .iter()
        .map(|spot| at("label-print-no-barcode", *spot, &[]))
        .collect();
    lines.extend(report.barcodes.iter().map(|problem| {
        let reason = refusal_text(t, problem.refusal);
        let barcode = problem.barcode.as_deref().unwrap_or_default();
        at(
            "label-print-bad-barcode",
            problem.spot,
            &[("barcode", barcode), ("reason", reason.as_str())],
        )
    }));
    lines.extend(
        report
            .cut
            .iter()
            .map(|spot| at("label-print-cut", *spot, &[])),
    );
    lines.extend(report.sheet_wide.iter().map(|warning| match warning {
        PlanWarning::BarcodeTooTall => t.get("label-design-warning-too-tall"),
        _ => t.get("label-design-warning-narrow"),
    }));
    lines
}

/// The options of the three selects, the chosen one selected.
fn choices(t: &I18n, offers: &PrintOffers) -> [Vec<PrintChoice>; 3] {
    let designs = offers
        .designs
        .iter()
        .map(|row| PrintChoice {
            value: row.id.0.to_string(),
            label: shown_name(t, row),
            selected: Some(row.id) == offers.design,
        })
        .collect();
    let sheets = offers
        .sheets
        .iter()
        .map(|row| PrintChoice {
            value: row.id.0.to_string(),
            label: sheet_name(t, row),
            selected: Some(row.id) == offers.sheet,
        })
        .collect();
    let none = PrintChoice {
        value: String::new(),
        label: t.get("label-print-no-adjustment"),
        selected: offers.adjustment.is_none(),
    };
    let adjustments = std::iter::once(none)
        .chain(offers.adjustments.iter().map(|row| PrintChoice {
            value: row.id.0.to_string(),
            label: row.fields.name.clone(),
            selected: Some(row.id) == offers.adjustment,
        }))
        .collect();
    [designs, sheets, adjustments]
}

/// The starting positions of `sheet`, in reading order, those before `start` used.
fn positions(sheet: Option<&Sheet>, start: u16) -> Vec<StartPosition> {
    let count = sheet.map_or(0, Sheet::positions);
    (1..=count)
        .map(|number| StartPosition {
            number,
            checked: number == start,
            used: number < start,
        })
        .collect()
}

/// Whether the operator may print labels, as `opened` checks it: the batches' test, the
/// print settings and the label reader connected.
pub(crate) fn prints_labels(state: &AppState, session: &ActiveSession) -> bool {
    crate::label_batches::keeps_batches(state, session)
        && state.print_settings.is_some()
        && state.label_reader.is_some()
}

/// The signed-in operator and everything a print of `source` reads, or the answer that
/// ends the request.
pub(crate) async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    source: &Source,
    params: &PrintParams,
) -> Result<(ActiveSession, Read), Box<Response>> {
    let (session, batches) = open(state, headers)?;
    let (Some(settings), Some(reader)) = (state.print_settings.clone(), state.label_reader.clone())
    else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let asked = params.asked();
    let source = source.clone();
    let read = tokio::task::spawn_blocking(move || {
        read_all(
            batches.as_ref(),
            settings.as_ref(),
            reader.as_ref(),
            source,
            asked,
        )
    })
    .await;
    match read {
        Ok(Ok(Some(read))) => Ok((session, read)),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The chosen sheet and start, how many Items there are, and the print when there is
/// something to print with a design on a sheet.
struct Prepared {
    sheet: Option<Sheet>,
    start: u16,
    items: usize,
    print: Option<Print>,
}

/// What `read` prints as `params` ask (item 61): a start past the sheet starts at 1.
fn prepared(read: &Read, params: &PrintParams) -> Prepared {
    let offers = &read.offers;
    let sheet = offers
        .sheets
        .iter()
        .find(|row| Some(row.id) == offers.sheet)
        .and_then(|row| Sheet::new(row.fields.geometry).ok());
    let design = offers
        .designs
        .iter()
        .find(|row| Some(row.id) == offers.design)
        .map(|row| {
            if read.barcodes_only {
                range_design(&row.fields.design)
            } else {
                row.fields.design.clone()
            }
        });
    let adjustment = offers
        .adjustments
        .iter()
        .find(|row| Some(row.id) == offers.adjustment)
        .and_then(|row| row.fields.adjustment().ok())
        .unwrap_or(Adjustment::NONE);
    let last = sheet.as_ref().map_or(1, Sheet::positions);
    let start = params
        .inicio
        .filter(|start| (1..=last).contains(start))
        .unwrap_or(1);
    let values = read.values.clone();
    let items = values.len();
    let print = match (sheet, design) {
        (Some(sheet), Some(design)) if items > 0 => Some(Print {
            sheet,
            adjustment,
            design,
            start,
            values,
        }),
        _ => None,
    };
    Prepared {
        sheet,
        start,
        items,
        print,
    }
}

/// `GET /equipe/etiquetas/lotes/{id}/impressao` (items 61 and 62).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = Source::Batch(LabelBatchId(id));
    let params = PrintParams::of(&pairs);
    match opened(&state, &headers, &source, &params).await {
        Ok((session, read)) => print_page(&state, &session, &source, &params, &read).await,
        Err(response) => *response,
    }
}

/// The Items a listed print names, once the operator may print (item 61).
async fn listed_source(
    state: &AppState,
    headers: &HeaderMap,
    pairs: &[(String, String)],
) -> Result<Source, Box<Response>> {
    open(state, headers)?;
    let items = listed_items(state, pairs).await?;
    let fields = pairs
        .iter()
        .filter(|(name, _)| name == "head" || name == "item" || name == FROM.0)
        .cloned()
        .collect();
    Ok(Source::Listed { items, fields })
}

/// `GET /equipe/etiquetas/impressao?head=…&item=…` (item 61).
async fn listed_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match listed_source(&state, &headers, &pairs).await {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = PrintParams::of(&pairs);
    match opened(&state, &headers, &source, &params).await {
        Ok((session, read)) => print_page(&state, &session, &source, &params, &read).await,
        Err(response) => *response,
    }
}

/// Whether the Items are labels to replace after a change of call numbers.
fn comes_from_queue(fields: &[(String, String)]) -> bool {
    fields
        .iter()
        .any(|(name, value)| (name.as_str(), value.as_str()) == FROM)
}

/// Draws the form for what was read, planning the print when it can.
pub(crate) async fn print_page(
    state: &AppState,
    session: &ActiveSession,
    source: &Source,
    params: &PrintParams,
    read: &Read,
) -> Response {
    let t = &state.inner.i18n;
    let Prepared {
        sheet,
        start,
        items,
        print,
    } = prepared(read, params);
    let done = match print {
        Some(print) => printed(state.label_printer.clone(), print).await,
        None => None,
    };
    let [designs, sheets, adjustments] = choices(t, &read.offers);
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    render(&StaffLabelPrint {
        t,
        tabs: tabs(t, session, LIST),
        title: match source {
            Source::Batch(id) => t.get_with("label-print-title", "number", &id.0.to_string()),
            Source::Listed { .. } => t.get("label-print-listed-title"),
            Source::Range { .. } => t.get("label-range-print-title"),
        },
        back: match source {
            Source::Batch(id) => (page_of(*id), t.get("label-print-back")),
            Source::Listed { fields, .. } if comes_from_queue(fields) => (
                crate::spine_labels::LIST.to_owned(),
                t.get("spine-labels-back"),
            ),
            Source::Listed { .. } => (LIST.to_owned(), t.get("label-print-back-batches")),
            Source::Range { fields, .. } => (
                crate::label_ranges::range_page_with(fields),
                t.get("label-range-back"),
            ),
        },
        action: source.form_url(),
        fields: match source {
            Source::Batch(_) => Vec::new(),
            Source::Listed { fields, .. } | Source::Range { fields, .. } => fields.clone(),
        },
        csv: !matches!(source, Source::Range { .. }),
        notes: match source {
            Source::Range {
                numbers,
                held,
                fields,
            } => crate::label_ranges::range_notes(t, numbers, held, fields),
            _ => Vec::new(),
        },
        too_many: match source {
            Source::Listed { items, .. } if items.len() > MAX_ENTRIES => Some(t.get_numbers(
                "label-print-too-many",
                &[("count", count(items.len())), ("limit", count(MAX_ENTRIES))],
            )),
            _ => None,
        },
        designs,
        sheets,
        adjustments,
        columns: sheet.map_or(1, |sheet| sheet.geometry().columns),
        positions: positions(sheet.as_ref(), start),
        empty: match source {
            Source::Batch(_) if items == 0 => Some(t.get("label-batch-empty")),
            Source::Listed { items, .. } if items.is_empty() => {
                Some(t.get("label-batch-choose-none"))
            }
            _ => None,
        },
        missing: read.offers.design.is_none() || read.offers.sheet.is_none(),
        summary: done.as_ref().map(|done| {
            t.get_numbers(
                "label-print-summary",
                &[
                    ("items", count(items)),
                    ("labels", count(done.report.labels)),
                    ("pages", count(done.report.pages)),
                ],
            )
        }),
        preview: done.as_ref().and_then(|done| done.svg.clone()),
        report: done
            .as_ref()
            .map(|done| report_lines(t, &done.report))
            .unwrap_or_default(),
    })
}

/// The response header that counts the print report's lines (item 62).
pub(crate) const WARNINGS: &str = "x-elzevir-label-warnings";

/// The PDF of `print` and its report, or `None` when the program fails.
pub(crate) async fn pdf_of(
    printer: Arc<dyn LabelPrinter>,
    print: Print,
) -> Option<(Vec<u8>, PrintReport)> {
    let done = tokio::task::spawn_blocking(move || {
        let (planned, report) = planned(&print, printer.measure())?;
        let pdf = printer.label_pdf(&planned).ok()?;
        Some((pdf, report))
    })
    .await;
    done.ok().flatten()
}

/// The PDF of `source` as `params` ask (item 63), with the report's count in
/// [`WARNINGS`]. Nothing to print, or no design or sheet, goes back to the form with the
/// same `query`, and the form says why.
pub(crate) async fn pdf_answer(
    state: &AppState,
    headers: &HeaderMap,
    source: &Source,
    query: Option<String>,
    params: &PrintParams,
) -> Response {
    let read = match opened(state, headers, source, params).await {
        Ok((_, read)) => read,
        Err(response) => return *response,
    };
    let Some(printer) = state.label_printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(print) = prepared(&read, params).print else {
        return source.back_to_form(query);
    };
    let Some((pdf, report)) = pdf_of(printer, print).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", source.file_name("pdf")),
            ),
            (
                header::HeaderName::from_static(WARNINGS),
                report.count().to_string(),
            ),
        ],
        pdf,
    )
        .into_response()
}

/// `GET /equipe/etiquetas/lotes/{id}/impressao/pdf`: the batch's labels (item 63).
async fn pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = Source::Batch(LabelBatchId(id));
    let params = PrintParams::of(&pairs);
    pdf_answer(&state, &headers, &source, query, &params).await
}

/// `GET /equipe/etiquetas/impressao/pdf?head=…&item=…`: the labels of Items chosen on the
/// spot, as `etiquetas.pdf` (item 63).
async fn listed_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match listed_source(&state, &headers, &pairs).await {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = PrintParams::of(&pairs);
    pdf_answer(&state, &headers, &source, query, &params).await
}

/// The CSV of `source` with the chosen design (item 64): a header row with the
/// elements' names, one row per Item, and the encoded barcode when the design prints one.
/// Nothing to write, or no design, goes back to the form with the same `query`.
async fn csv_answer(
    state: &AppState,
    headers: &HeaderMap,
    source: &Source,
    query: Option<String>,
    params: &PrintParams,
) -> Response {
    let read = match opened(state, headers, source, params).await {
        Ok((_, read)) => read,
        Err(response) => return *response,
    };
    let offers = &read.offers;
    let design = offers
        .designs
        .iter()
        .find(|row| Some(row.id) == offers.design)
        .map(|row| &row.fields.design);
    let Some(design) = design.filter(|_| !read.sources.is_empty()) else {
        return source.back_to_form(query);
    };
    let t = &state.inner.i18n;
    let mut header: Vec<String> = design
        .elements
        .iter()
        .map(|element| {
            let names: Vec<String> = element
                .parts
                .iter()
                .map(|part| part_name(t, part))
                .collect();
            names.join(" ")
        })
        .collect();
    if prints_barcode(design) {
        header.push(t.get("label-print-csv-barcode"));
    }
    let rows: Vec<Vec<String>> = read
        .sources
        .iter()
        .map(|each| csv_row(design, &label_values(each)))
        .collect();
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", source.file_name("csv")),
            ),
        ],
        csv(&header, &rows),
    )
        .into_response()
}

/// `GET /equipe/etiquetas/lotes/{id}/impressao/csv`: the batch as CSV (item 64).
async fn csv_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = Source::Batch(LabelBatchId(id));
    let params = PrintParams::of(&pairs);
    csv_answer(&state, &headers, &source, query, &params).await
}

/// `GET /equipe/etiquetas/impressao/csv?head=…&item=…`: Items chosen on the spot as CSV
/// (item 64).
async fn listed_csv(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match listed_source(&state, &headers, &pairs).await {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = PrintParams::of(&pairs);
    csv_answer(&state, &headers, &source, query, &params).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adjustment_field_tells_none_from_the_sheets_default() {
        let asked = |ajuste: Option<&str>| {
            PrintParams {
                ajuste: ajuste.map(str::to_owned),
                ..PrintParams::default()
            }
            .asked()
            .adjustment
        };
        assert_eq!(asked(None), AdjustmentChoice::SheetDefault);
        assert_eq!(asked(Some("")), AdjustmentChoice::None);
        assert_eq!(asked(Some("7")), AdjustmentChoice::Chosen(AdjustmentId(7)));
        assert_eq!(asked(Some("x")), AdjustmentChoice::SheetDefault);
    }

    #[test]
    fn every_refusal_and_report_line_has_words() {
        let t = I18n::english().unwrap();
        let report = PrintReport {
            without_barcode: vec![Spot {
                page: 1,
                position: 2,
            }],
            barcodes: vec![elzevir_app::label_printing::BarcodeProblem {
                spot: Spot {
                    page: 2,
                    position: 5,
                },
                barcode: Some("abc".to_owned()),
                refusal: SymbolRefusal::Code39Character { character: 'a' },
            }],
            cut: vec![Spot {
                page: 1,
                position: 3,
            }],
            sheet_wide: vec![PlanWarning::NarrowBars],
            ..PrintReport::default()
        };
        let lines = report_lines(&t, &report);
        assert_eq!(lines.len(), 4);
        assert!(
            lines[1].contains("abc") && lines[1].contains('5'),
            "{lines:?}"
        );
        for refusal in [
            SymbolRefusal::Empty,
            SymbolRefusal::Mod10Character { character: 'x' },
            SymbolRefusal::Code128Character { character: 'é' },
            SymbolRefusal::Ean13Length { length: 5 },
            SymbolRefusal::Ean13Character { character: 'x' },
            SymbolRefusal::Ean13CheckDigit {
                expected: 3,
                found: 4,
            },
            SymbolRefusal::TwoOfFiveCharacter { character: 'x' },
        ] {
            let text = refusal_text(&t, refusal);
            assert!(!text.starts_with("label-print-"), "{text}");
        }
    }
}
