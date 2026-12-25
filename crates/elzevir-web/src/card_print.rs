// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of a card batch or of patrons listed on the spot
//! (docs/specs/circulation/patron-cards.md, items 39 to 44): the design, back design,
//! sheet, printer adjustment, order and starting position, the first page of fronts (and of
//! backs) drawn as SVG from the same plan as the PDF, the print report, and the PDF, each
//! print written to the audit log.
//!
//! The form is a plain `GET` form, as the label print form is: choosing again redraws the
//! page, so it works without script, and its address can be kept.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::card_batches::{
    CardBatchCommand, CardBatchId, CardBatchOutput, CardBatches, MAX_PRINT, PatronCardData,
};
use elzevir_app::card_printing::{
    CardPrintAsked, CardPrintOffers, CardPrintReport, CardSpot, CardsToPrint, card_print_offers,
    cards_to_print, page_alone,
};
use elzevir_app::label_printing::AdjustmentChoice;
use elzevir_app::print_settings::{
    AdjustmentId, CardDesignId, LibraryImageId, PrintSettings, ServedImage, SheetId, StoredImage,
};
use elzevir_app::printing::{CardArt, LabelPrinter};
use elzevir_app::staff::StaffId;
use elzevir_domain::card_design::{
    CardDesign, CardOrder, CardPlan, CardPrint, ImageSize, QrRefusal, card_print_plan,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_web_templates::{I18n, PrintChoice, StaffCardPrint, StartPosition};

use crate::card_batch_ways::named_patrons;
use crate::card_batches::{LIST, open, page_of, submit};
use crate::card_design_preview::printer_language;
use crate::card_designs::shown_name;
use crate::label_designs::sheet_name;
use crate::label_print::refusal_text;
use crate::print_adjustments::{separator, tabs};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The print form's routes (items 40 and 43).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/{id}/impressao",
            get(form),
        )
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/{id}/impressao/pdf",
            get(pdf),
        )
        .route(LISTED, get(listed_form))
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/impressao/pdf",
            get(listed_pdf),
        )
}

/// The print form of patrons listed on the spot (item 40): the checked entries of a
/// batch, the patrons of a patron search, or one patron from the record, named by `leitor`
/// fields.
pub(crate) const LISTED: &str = "/equipe/etiquetas/lotes/carteirinhas/impressao";

/// The address of the print form of `patrons`, in order.
pub(crate) fn listed_url(patrons: impl IntoIterator<Item = i64>) -> String {
    let fields: Vec<String> = patrons
        .into_iter()
        .map(|patron| format!("leitor={patron}"))
        .collect();
    format!("{LISTED}?{}", fields.join("&"))
}

/// What a print takes its patrons from.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    /// A batch's entries, in order.
    Batch(CardBatchId),
    /// Patrons listed on the spot, in order.
    Listed(Vec<PatronId>),
}

impl Source {
    /// Where the form asks again.
    fn form_url(&self) -> String {
        match self {
            Self::Batch(id) => print_page_of(*id),
            Self::Listed(_) => LISTED.to_owned(),
        }
    }

    /// The PDF's name (item 43).
    fn file_name(&self) -> String {
        match self {
            Self::Batch(id) => format!("carteirinhas-lote-{}.pdf", id.0),
            Self::Listed(_) => "carteirinhas.pdf".to_owned(),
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

    /// The batch the audit entry names, if any (item 44).
    const fn batch(&self) -> Option<CardBatchId> {
        match self {
            Self::Batch(id) => Some(*id),
            Self::Listed(_) => None,
        }
    }
}

/// The address of a card batch's print form.
pub(crate) fn print_page_of(id: CardBatchId) -> String {
    format!("{}/impressao", page_of(id))
}

/// What the form asks for. A missing field takes the preferred choice; `ajuste` empty
/// prints without an adjustment, and `verso` empty without a back design.
#[derive(Debug, Default)]
pub(crate) struct CardPrintParams {
    desenho: Option<i64>,
    verso: Option<i64>,
    folha: Option<i64>,
    ajuste: Option<String>,
    ordem: Option<CardOrder>,
    inicio: Option<u16>,
}

impl CardPrintParams {
    /// The choices among the query's fields; a value that does not read is no choice.
    pub(crate) fn of(pairs: &[(String, String)]) -> Self {
        let field = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        let number = |name: &str| field(name).and_then(|value| value.parse().ok());
        Self {
            desenho: number("desenho"),
            verso: number("verso"),
            folha: number("folha"),
            ajuste: field("ajuste").map(str::to_owned),
            ordem: field("ordem").and_then(CardOrder::from_code),
            inicio: field("inicio").and_then(|value| value.parse().ok()),
        }
    }

    fn asked(&self) -> CardPrintAsked {
        let adjustment = match self.ajuste.as_deref() {
            None => AdjustmentChoice::SheetDefault,
            Some("") => AdjustmentChoice::None,
            Some(text) => text.parse().map_or(AdjustmentChoice::SheetDefault, |id| {
                AdjustmentChoice::Chosen(AdjustmentId(id))
            }),
        };
        CardPrintAsked {
            design: self.desenho.map(CardDesignId),
            back: self.verso.map(CardDesignId),
            sheet: self.folha.map(SheetId),
            adjustment,
            order: self.ordem.unwrap_or_default(),
        }
    }
}

/// Everything a print reads: the rows to choose from, the images and what each patron
/// prints, in batch order (`None` for a patron gone).
pub(crate) struct Read {
    pub(crate) offers: CardPrintOffers,
    pub(crate) images: Vec<StoredImage>,
    pub(crate) patrons: Vec<Option<PatronCardData>>,
}

/// Reads the patrons of `source` and the rows of the form, or `None` when there is no
/// such batch.
fn read_all(
    batches: &dyn CardBatches,
    settings: &dyn PrintSettings,
    (actor, source): (StaffId, Source),
    asked: CardPrintAsked,
) -> Result<Option<Read>, String> {
    let patrons = match source {
        Source::Batch(id) => match batches.card_batch_patrons(id).map_err(|e| e.to_string())? {
            Some(patrons) => patrons,
            None => return Ok(None),
        },
        // One print takes at most MAX_PRINT cards (item 43): more are not read.
        Source::Listed(patrons) if patrons.len() > MAX_PRINT => Vec::new(),
        Source::Listed(patrons) => patrons,
    };
    let patrons = batches
        .card_data(actor, &patrons)
        .map_err(|e| e.to_string())?;
    let defaults = batches.card_print_defaults().map_err(|e| e.to_string())?;
    let designs = settings.card_designs().map_err(|e| e.to_string())?;
    let sheets = settings.sheets().map_err(|e| e.to_string())?;
    let adjustments = settings.adjustments().map_err(|e| e.to_string())?;
    let images = settings.images().map_err(|e| e.to_string())?;
    Ok(Some(Read {
        offers: card_print_offers(designs, sheets, adjustments, defaults, asked),
        images,
        patrons,
    }))
}

/// Whether the operator may print cards, as `opened` checks it: the card batches' test
/// and the print settings connected.
pub(crate) fn prints_cards(state: &AppState, session: &ActiveSession) -> bool {
    crate::card_batches::keeps_card_batches(state, session) && state.print_settings.is_some()
}

/// The signed-in operator and everything a print of `source` reads, or the answer that
/// ends the request.
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    source: &Source,
    params: &CardPrintParams,
) -> Result<(ActiveSession, Read), Box<Response>> {
    let (session, batches) = open(state, headers)?;
    let Some(settings) = state.print_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let asked = params.asked();
    let source = source.clone();
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        read_all(batches.as_ref(), settings.as_ref(), (actor, source), asked)
    })
    .await;
    match read {
        Ok(Ok(Some(read))) => Ok((session, read)),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// What one print lays out: the sheet, adjustment, designs, start, cards and image sizes.
pub(crate) struct Print {
    pub(crate) sheet: Sheet,
    pub(crate) adjustment: Adjustment,
    pub(crate) front: CardDesign,
    pub(crate) back: Option<CardDesign>,
    pub(crate) start: u16,
    pub(crate) cards: CardsToPrint,
    pub(crate) sizes: Vec<(i64, ImageSize)>,
}

impl Print {
    /// The plan of the print and its report; `None` when the start is not on the sheet.
    pub(crate) fn planned(
        &self,
        measure: &dyn elzevir_domain::label_design::Measure,
    ) -> Option<(CardPlan, CardPrintReport)> {
        let size = |image: i64| {
            self.sizes
                .iter()
                .find(|(each, _)| *each == image)
                .map(|(_, size)| *size)
        };
        let print = CardPrint {
            sheet: &self.sheet,
            adjustment: &self.adjustment,
            front: &self.front,
            back: self.back.as_ref(),
            start: self.start,
        };
        let plan = card_print_plan(&print, &self.cards.values, &size, measure).ok()?;
        let sides = 1 + usize::from(self.back.is_some());
        let report = CardPrintReport::of(
            &plan,
            &self.cards,
            self.start,
            self.sheet.positions(),
            sides,
        );
        Some((plan, report))
    }
}

/// The chosen sheet and start, and the print when there is a design on a sheet and a card
/// to print.
pub(crate) struct Prepared {
    pub(crate) sheet: Option<Sheet>,
    pub(crate) start: u16,
    pub(crate) gone: usize,
    pub(crate) print: Option<Print>,
}

/// What `read` prints as `params` ask (item 40): a start past the sheet starts at 1, and
/// dates are written in the front design's language.
pub(crate) fn prepared(t: &I18n, read: &Read, params: &CardPrintParams) -> Prepared {
    let offers = &read.offers;
    let sheet = offers
        .chosen_sheet()
        .and_then(|row| Sheet::new(row.fields.geometry).ok());
    let front = offers.chosen_design().map(|row| row.fields.design.clone());
    let back = offers.chosen_back().map(|row| row.fields.design.clone());
    let adjustment = offers
        .chosen_adjustment()
        .and_then(|row| row.fields.adjustment().ok())
        .unwrap_or(Adjustment::NONE);
    let last = sheet.as_ref().map_or(1, Sheet::positions);
    let start = params
        .inicio
        .filter(|start| (1..=last).contains(start))
        .unwrap_or(1);
    let language = front.as_ref().map_or_else(
        || printer_language(t),
        |design| design.date_language.resolve(printer_language(t)),
    );
    let cards = cards_to_print(&read.patrons, params.asked().order, language);
    let gone = cards.gone.len();
    let sizes = read
        .images
        .iter()
        .map(|image| {
            let size = ImageSize {
                width: image.width,
                height: image.height,
            };
            (image.id.0, size)
        })
        .collect();
    let print = match (sheet, front) {
        (Some(sheet), Some(front)) if !cards.values.is_empty() => Some(Print {
            sheet,
            adjustment,
            front,
            back,
            start,
            cards,
            sizes,
        }),
        _ => None,
    };
    Prepared {
        sheet,
        start,
        gone,
        print,
    }
}

/// What a plan gave: its first pages as SVG, if they could be drawn, and its report.
struct Printed {
    front: Option<String>,
    back: Option<String>,
    report: CardPrintReport,
}

/// Plans `print` and draws its first page of fronts, and of backs; `None` without a
/// program to measure text.
async fn printed(
    printer: Option<Arc<dyn LabelPrinter>>,
    print: Print,
    urls: Vec<(LibraryImageId, String)>,
    separator: char,
) -> Option<Printed> {
    let printer = printer?;
    let done = tokio::task::spawn_blocking(move || {
        let (plan, report) = print.planned(printer.measure())?;
        // A failed drawing still leaves the report; the PDF answers for itself.
        let draw = |page: usize| {
            let alone = page_alone(&plan, page);
            (!alone.cards.is_empty())
                .then(|| printer.card_svg(&alone, &urls, separator).ok())
                .flatten()
        };
        let back = print.back.as_ref().and_then(|_| draw(1));
        Some(Printed {
            front: draw(0),
            back,
            report,
        })
    })
    .await;
    done.ok().flatten()
}

/// Each library image linked from its file route, for the previews.
fn image_urls(images: &[StoredImage]) -> Vec<(LibraryImageId, String)> {
    images
        .iter()
        .map(|image| {
            let url = format!("{}/{}/arquivo", crate::print_images::LIST, image.id.0);
            (image.id, url)
        })
        .collect()
}

/// The report's lines in words, in the report's order (item 42).
pub(crate) fn report_lines(
    t: &I18n,
    report: &CardPrintReport,
    offers: &CardPrintOffers,
) -> Vec<String> {
    let side = |back: bool| {
        t.get(if back {
            "card-print-side-back"
        } else {
            "card-print-side-front"
        })
    };
    let at = |key: &str, spot: CardSpot, more: &[(&str, &str)]| {
        let (page, position) = (spot.page.to_string(), spot.position.to_string());
        let side = side(spot.back);
        let mut texts = vec![
            ("page", page.as_str()),
            ("position", position.as_str()),
            ("side", side.as_str()),
        ];
        texts.extend_from_slice(more);
        t.get_texts(key, &texts)
    };
    let design_name = |back: bool| {
        let row = if back {
            offers.chosen_back()
        } else {
            offers.chosen_design()
        };
        row.map(|row| shown_name(t, row)).unwrap_or_default()
    };
    let mut lines: Vec<String> = report
        .barcodes
        .iter()
        .map(|problem| {
            let reason = refusal_text(t, problem.refusal);
            let number = problem.card_number.as_str();
            at(
                "card-print-bad-barcode",
                problem.spot,
                &[("number", number), ("reason", reason.as_str())],
            )
        })
        .collect();
    lines.extend(
        report
            .cut
            .iter()
            .map(|spot| at("card-print-cut", *spot, &[])),
    );
    for (key, elements) in [
        ("card-print-outside", &report.outside),
        ("card-print-no-image", &report.no_image),
    ] {
        lines.extend(elements.iter().map(|each| {
            let (design, element) = (design_name(each.back), each.element.to_string());
            t.get_texts(
                key,
                &[("design", design.as_str()), ("element", element.as_str())],
            )
        }));
    }
    if report.narrow_bars {
        lines.push(t.get("card-print-narrow"));
    }
    lines.extend(report.qr_codes.iter().map(|problem| {
        let key = match problem.refusal {
            QrRefusal::Empty => "card-print-qr-empty",
            QrRefusal::TooLong => "card-print-qr-long",
        };
        at(
            key,
            problem.spot,
            &[("number", problem.card_number.as_str())],
        )
    }));
    if report.narrow_modules {
        lines.push(t.get("card-print-qr-narrow"));
    }
    lines.extend(
        report
            .gone
            .iter()
            .map(|place| t.get_texts("card-print-gone", &[("place", place.to_string().as_str())])),
    );
    lines
}

/// The options of the five selects, the chosen one selected.
fn choices(t: &I18n, offers: &CardPrintOffers, order: CardOrder) -> [Vec<PrintChoice>; 5] {
    let design = |row: &elzevir_app::print_settings::StoredCardDesign, chosen| PrintChoice {
        value: row.id.0.to_string(),
        label: shown_name(t, row),
        selected: Some(row.id) == chosen,
    };
    let none = |key: &str, selected: bool| PrintChoice {
        value: String::new(),
        label: t.get(key),
        selected,
    };
    let designs = offers
        .designs
        .iter()
        .map(|row| design(row, offers.design))
        .collect();
    let backs = std::iter::once(none("card-print-no-back", offers.back.is_none()))
        .chain(offers.backs.iter().map(|row| design(row, offers.back)))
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
    let adjustments = std::iter::once(none(
        "label-print-no-adjustment",
        offers.adjustment.is_none(),
    ))
    .chain(offers.adjustments.iter().map(|row| PrintChoice {
        value: row.id.0.to_string(),
        label: row.fields.name.clone(),
        selected: Some(row.id) == offers.adjustment,
    }))
    .collect();
    let orders = CardOrder::ALL
        .into_iter()
        .map(|each| PrintChoice {
            value: each.code().to_owned(),
            label: t.get(&format!("card-print-order-{}", each.code())),
            selected: each == order,
        })
        .collect();
    [designs, backs, sheets, adjustments, orders]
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

/// `GET /equipe/etiquetas/lotes/carteirinhas/{id}/impressao` (items 40 to 42).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = Source::Batch(CardBatchId(id));
    let params = CardPrintParams::of(&pairs);
    match opened(&state, &headers, &source, &params).await {
        Ok((session, read)) => print_page(&state, &session, &source, &params, &read).await,
        Err(response) => *response,
    }
}

/// The patrons a listed print names, once the operator may print (item 40); 400 when a
/// `leitor` is not a number.
fn listed_source(
    state: &AppState,
    headers: &HeaderMap,
    pairs: &[(String, String)],
) -> Result<Source, Box<Response>> {
    open(state, headers)?;
    let Some(patrons) = named_patrons(pairs) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    Ok(Source::Listed(patrons))
}

/// `GET /equipe/etiquetas/lotes/carteirinhas/impressao?leitor=…` (item 40).
async fn listed_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match listed_source(&state, &headers, &pairs) {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = CardPrintParams::of(&pairs);
    match opened(&state, &headers, &source, &params).await {
        Ok((session, read)) => print_page(&state, &session, &source, &params, &read).await,
        Err(response) => *response,
    }
}

/// What the form says about `source` besides its choices: the title, where "back" goes,
/// the hidden fields, too many patrons, and nothing to print.
struct Framing {
    title: String,
    back: (String, String),
    fields: Vec<(String, String)>,
    too_many: Option<String>,
    empty: Option<String>,
}

/// The framing of `source`, whose print read `read`.
fn framing(t: &I18n, source: &Source, read: &Read, gone: usize) -> Framing {
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    match source {
        Source::Batch(id) => Framing {
            title: t.get_with("card-print-title", "number", &id.0.to_string()),
            back: (page_of(*id), t.get("label-print-back")),
            fields: Vec::new(),
            too_many: None,
            empty: (read.patrons.len() == gone).then(|| t.get("card-batch-empty")),
        },
        Source::Listed(patrons) => Framing {
            title: t.get("card-print-listed-title"),
            back: (LIST.to_owned(), t.get("label-print-back-batches")),
            fields: patrons
                .iter()
                .map(|patron| ("leitor".to_owned(), patron.0.to_string()))
                .collect(),
            too_many: (patrons.len() > MAX_PRINT).then(|| {
                t.get_numbers(
                    "card-print-error-too-many",
                    &[("cards", count(patrons.len())), ("limit", count(MAX_PRINT))],
                )
            }),
            empty: patrons
                .is_empty()
                .then(|| t.get("card-batch-choose-none"))
                .or_else(|| {
                    (!read.patrons.is_empty() && read.patrons.len() == gone)
                        .then(|| t.get("card-print-all-gone"))
                }),
        },
    }
}

/// Draws the form for what was read, planning the print when it can.
async fn print_page(
    state: &AppState,
    session: &ActiveSession,
    source: &Source,
    params: &CardPrintParams,
    read: &Read,
) -> Response {
    let t = &state.inner.i18n;
    let Prepared {
        sheet,
        start,
        gone,
        print,
    } = prepared(state.library_texts(), read, params);
    let urls = image_urls(&read.images);
    let done = match print {
        Some(print) => printed(state.label_printer.clone(), print, urls, separator(t)).await,
        None => None,
    };
    let [designs, backs, sheets, adjustments, orders] =
        choices(t, &read.offers, params.asked().order);
    let framing = framing(t, source, read, gone);
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    render(&StaffCardPrint {
        t,
        tabs: tabs(t, session, LIST),
        title: framing.title,
        back: framing.back,
        action: source.form_url(),
        fields: framing.fields,
        too_many: framing.too_many,
        designs,
        backs,
        sheets,
        adjustments,
        orders,
        columns: sheet.map_or(1, |sheet| sheet.geometry().columns),
        positions: positions(sheet.as_ref(), start),
        empty: framing.empty,
        missing: read.offers.design.is_none() || read.offers.sheet.is_none(),
        summary: done.as_ref().map(|done| {
            t.get_numbers(
                "card-print-summary",
                &[
                    ("cards", count(done.report.cards)),
                    ("pages", count(done.report.pages)),
                ],
            )
        }),
        preview: done.as_ref().and_then(|done| done.front.clone()),
        back_preview: done.as_ref().and_then(|done| done.back.clone()),
        report: done
            .as_ref()
            .map(|done| report_lines(t, &done.report, &read.offers))
            .unwrap_or_default(),
    })
}

/// The response header that counts the print report's lines (item 42).
pub(crate) const WARNINGS: &str = "x-elzevir-card-warnings";

/// The files of the library images the print's designs place; an image whose file is gone
/// is left out, as the report says.
fn image_files(
    settings: &dyn PrintSettings,
    print: &Print,
) -> Result<Vec<(LibraryImageId, ServedImage)>, String> {
    let mut wanted = print.front.images();
    for image in print.back.iter().flat_map(CardDesign::images) {
        if !wanted.contains(&image) {
            wanted.push(image);
        }
    }
    let mut files = Vec::new();
    for image in wanted {
        let id = LibraryImageId(image);
        if let Some(file) = settings.image_file(id).map_err(|e| e.to_string())? {
            files.push((id, file));
        }
    }
    Ok(files)
}

/// The PDF of `print` and its report, or `None` when a program or a read fails.
pub(crate) async fn pdf_of(
    printer: Arc<dyn LabelPrinter>,
    settings: Arc<dyn PrintSettings>,
    print: Print,
    separator: char,
) -> Option<(Vec<u8>, CardPrintReport)> {
    let done = tokio::task::spawn_blocking(move || {
        let images = image_files(settings.as_ref(), &print).ok()?;
        let (plan, report) = print.planned(printer.measure())?;
        let art = CardArt {
            images: &images,
            separator,
        };
        let pdf = printer.card_pdf(&plan, &art).ok()?;
        Some((pdf, report))
    })
    .await;
    done.ok().flatten()
}

/// The PDF of `source` as `params` ask (item 43), with the report's count in [`WARNINGS`],
/// once the print is in the audit log (item 44). Nothing to print, or no design or sheet,
/// goes back to the form with the same `query`, and the form says why.
async fn pdf_answer(
    state: &AppState,
    headers: &HeaderMap,
    source: &Source,
    query: Option<String>,
    params: &CardPrintParams,
) -> Response {
    let (session, read) = match opened(state, headers, source, params).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (Some(printer), Some(settings), Some(batches)) = (
        state.label_printer.clone(),
        state.print_settings.clone(),
        state.card_batches.clone(),
    ) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = state.library_texts();
    let (Some(print), Some(design)) = (prepared(t, &read, params).print, read.offers.design) else {
        return source.back_to_form(query);
    };
    let Some((pdf, report)) = pdf_of(printer, settings, print, separator(t)).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let command = CardBatchCommand::Print {
        batch: source.batch(),
        cards: report.cards,
        design,
    };
    // No card leaves the server unless the print is in the audit log.
    match submit(&session, batches, command).await {
        Ok(Ok(CardBatchOutput::Printed)) => {}
        Ok(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return *response,
    }
    (
        [
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", source.file_name()),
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

/// `GET /equipe/etiquetas/lotes/carteirinhas/{id}/impressao/pdf`: the batch's cards
/// (item 43).
async fn pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = Source::Batch(CardBatchId(id));
    let params = CardPrintParams::of(&pairs);
    pdf_answer(&state, &headers, &source, query, &params).await
}

/// `GET /equipe/etiquetas/lotes/carteirinhas/impressao/pdf?leitor=…`: the cards of patrons
/// listed on the spot, as `carteirinhas.pdf` (item 43).
async fn listed_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match listed_source(&state, &headers, &pairs) {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = CardPrintParams::of(&pairs);
    pdf_answer(&state, &headers, &source, query, &params).await
}

#[cfg(test)]
mod tests {
    use elzevir_app::card_printing::{CardBarcodeProblem, CardQrProblem, DesignElement};
    use elzevir_domain::symbology::SymbolRefusal;

    use super::*;

    fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_s_fields_read_as_choices() {
        let asked = CardPrintParams::of(&pairs(&[
            ("desenho", "2"),
            ("verso", ""),
            ("ajuste", ""),
            ("ordem", "firstname"),
        ]))
        .asked();
        assert_eq!(asked.design, Some(CardDesignId(2)));
        assert_eq!(asked.back, None);
        assert_eq!(asked.adjustment, AdjustmentChoice::None);
        assert_eq!(asked.order, CardOrder::GivenName);
        let first = CardPrintParams::of(&pairs(&[("verso", "3"), ("ordem", "x")])).asked();
        assert_eq!(first.back, Some(CardDesignId(3)));
        assert_eq!(first.adjustment, AdjustmentChoice::SheetDefault);
        assert_eq!(first.order, CardOrder::AsListed);
    }

    #[test]
    fn every_report_line_and_order_has_words() {
        let t = I18n::english().unwrap();
        let spot = CardSpot {
            page: 2,
            position: 5,
            back: true,
        };
        let report = CardPrintReport {
            barcodes: vec![CardBarcodeProblem {
                spot,
                card_number: "ab".to_owned(),
                refusal: SymbolRefusal::Code39Character { character: 'a' },
            }],
            cut: vec![spot],
            outside: vec![DesignElement {
                element: 2,
                back: false,
            }],
            no_image: vec![DesignElement {
                element: 3,
                back: true,
            }],
            narrow_bars: true,
            qr_codes: [QrRefusal::Empty, QrRefusal::TooLong]
                .into_iter()
                .map(|refusal| CardQrProblem {
                    spot,
                    card_number: "ab".to_owned(),
                    refusal,
                })
                .collect(),
            narrow_modules: true,
            gone: vec![7],
            ..CardPrintReport::default()
        };
        let lines = report_lines(&t, &report, &CardPrintOffers::default());
        assert_eq!(lines.len(), 9);
        assert!(
            lines.iter().all(|line| !line.starts_with("card-print-")),
            "{lines:?}"
        );
        assert!(lines[0].contains("Page 2, position 5 (back)") && lines[0].contains("ab"));
        assert!(lines[8].contains("Entry 7"), "{lines:?}");
        assert!(
            lines[5].contains("QR code of card number ab has no text"),
            "{lines:?}"
        );
        for order in CardOrder::ALL {
            let label = t.get(&format!("card-print-order-{}", order.code()));
            assert!(!label.starts_with("card-print-"), "{label}");
        }
    }
}
