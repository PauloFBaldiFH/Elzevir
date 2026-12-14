// SPDX-License-Identifier: GPL-3.0-or-later
//! The print form of a card batch (docs/specs/circulation/patron-cards.md, items 39 to
//! 42): the design, back design, sheet, printer adjustment, order and starting position,
//! the first page of fronts (and of backs) drawn as SVG from the same plan as the PDF, and
//! the print report.
//!
//! The form is a plain `GET` form, as the label print form is: choosing again redraws the
//! page, so it works without script, and its address can be kept.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::card_batches::{CardBatchId, CardBatches, PatronCardData};
use elzevir_app::card_printing::{
    CardPrintAsked, CardPrintOffers, CardPrintReport, CardSpot, CardsToPrint, card_print_offers,
    cards_to_print, page_alone,
};
use elzevir_app::label_printing::AdjustmentChoice;
use elzevir_app::print_settings::{
    AdjustmentId, CardDesignId, LibraryImageId, PrintSettings, SheetId, StoredImage,
};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::card_design::{
    CardDesign, CardOrder, CardPlan, CardPrint, ImageSize, card_print_plan,
};
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_web_templates::{I18n, PrintChoice, StaffCardPrint, StartPosition};

use crate::card_batches::{LIST, open, page_of};
use crate::card_design_preview::printer_language;
use crate::card_designs::shown_name;
use crate::label_designs::sheet_name;
use crate::label_print::refusal_text;
use crate::print_adjustments::{separator, tabs};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The print form's routes (item 40).
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/etiquetas/lotes/carteirinhas/{id}/impressao",
        get(form),
    )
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

/// Reads batch `id` and the rows of the form, or `None` when there is no such batch.
fn read_all(
    batches: &dyn CardBatches,
    settings: &dyn PrintSettings,
    id: CardBatchId,
    asked: CardPrintAsked,
) -> Result<Option<Read>, String> {
    let Some(patrons) = batches.card_batch_patrons(id).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let patrons = batches.card_data(&patrons).map_err(|e| e.to_string())?;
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

/// The signed-in operator and everything a print of batch `id` reads, or the answer that
/// ends the request.
async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: CardBatchId,
    params: &CardPrintParams,
) -> Result<(ActiveSession, Read), Box<Response>> {
    let (session, batches) = open(state, headers)?;
    let Some(settings) = state.print_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let asked = params.asked();
    let read = tokio::task::spawn_blocking(move || {
        read_all(batches.as_ref(), settings.as_ref(), id, asked)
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
    let id = CardBatchId(id);
    let params = CardPrintParams::of(&pairs);
    let (session, read) = match opened(&state, &headers, id, &params).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let Prepared {
        sheet,
        start,
        gone,
        print,
    } = prepared(t, &read, &params);
    let entries = read.patrons.len();
    let urls = image_urls(&read.images);
    let done = match print {
        Some(print) => printed(state.label_printer.clone(), print, urls, separator(t)).await,
        None => None,
    };
    let order = params.asked().order;
    let [designs, backs, sheets, adjustments, orders] = choices(t, &read.offers, order);
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    render(&StaffCardPrint {
        t,
        tabs: tabs(t, &session, LIST),
        title: t.get_with("card-print-title", "number", &id.0.to_string()),
        back: (page_of(id), t.get("label-print-back")),
        action: print_page_of(id),
        designs,
        backs,
        sheets,
        adjustments,
        orders,
        columns: sheet.map_or(1, |sheet| sheet.geometry().columns),
        positions: positions(sheet.as_ref(), start),
        empty: (entries == gone).then(|| t.get("card-batch-empty")),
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

#[cfg(test)]
mod tests {
    use elzevir_app::card_printing::{CardBarcodeProblem, DesignElement};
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
            gone: vec![7],
            ..CardPrintReport::default()
        };
        let lines = report_lines(&t, &report, &CardPrintOffers::default());
        assert_eq!(lines.len(), 6);
        assert!(
            lines.iter().all(|line| !line.starts_with("card-print-")),
            "{lines:?}"
        );
        assert!(lines[0].contains("Page 2, position 5 (back)") && lines[0].contains("ab"));
        assert!(lines[5].contains("Entry 7"), "{lines:?}");
        for order in CardOrder::ALL {
            let label = t.get(&format!("card-print-order-{}", order.code()));
            assert!(!label.starts_with("card-print-"), "{label}");
        }
    }
}
