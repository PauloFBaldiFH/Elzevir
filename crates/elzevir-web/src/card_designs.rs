// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of card designs, on the Designs tab of labels and cards
//! (docs/specs/circulation/patron-cards.md, items 25 and 26). Without script every button
//! posts the form and the page comes back with the change, nothing saved until Save.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::patron_fields::PatronFieldLine;
use elzevir_app::print_settings::{
    CardDesignCommand, CardDesignFields, CardDesignId, FieldProblem, PrintSettings,
    PrintSettingsCommand, PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState,
    StoredAdjustment, StoredCardDesign, StoredImage, StoredSheet,
};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::card_design::{CardRefusal, ElementKind, MAX_PARTS, MAX_QR_PARTS, Side};
use elzevir_domain::label_design::{FontFamily, Style};
use elzevir_domain::length::LengthUnit;
use elzevir_domain::print_sheet::SheetKind;
use elzevir_domain::symbology::Symbology;
use elzevir_web_templates::{
    AddButton, CardDesignForm, CardDesignRow, CardElementRow, CardHandles, CardInput, I18n, Notice,
    PartSlot, PrintChoice, StaffCardDesign,
};
use serde::Deserialize;

use crate::card_design_form::{
    DATE_LANGUAGES, FIXED, KINDS, Posted, PostedElement, field_code, kind_code, part_codes,
    side_code,
};
use crate::card_design_preview::{Drawn, Preview, draw};
use crate::circulation::{ok, refused};
use crate::label_design_form::{ACROSS, across_code, font_code, style_code, symbology_key};
use crate::label_designs::{self, sheet_name};
use crate::print_adjustments::{open, separator, tabs, unit_choices};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where card designs live; the list itself is on the Designs tab (item 25).
pub(crate) const LIST: &str = "/equipe/etiquetas/carteirinhas";

/// The card design pages (items 25 and 26).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route("/equipe/etiquetas/carteirinhas/nova", get(new).post(add))
        .route(
            "/equipe/etiquetas/carteirinhas/{id}",
            get(show).post(change),
        )
}

fn page_of(id: CardDesignId) -> String {
    format!("{LIST}/{}", id.0)
}

/// The name shown for a stored card design: the library's, or the factory one.
pub(crate) fn shown_name(t: &I18n, design: &StoredCardDesign) -> String {
    match (&design.fields.name, design.factory) {
        (Some(name), _) => name.clone(),
        (None, Some(factory)) => t.get(factory.name_key()),
        (None, None) => String::new(),
    }
}

fn side_label(t: &I18n, side: Side) -> String {
    t.get(&format!("card-design-side-{}", side_code(side)))
}

/// One row of the card designs list (item 25).
pub(crate) fn row(t: &I18n, stored: &StoredCardDesign, sheets: &[StoredSheet]) -> CardDesignRow {
    let design = &stored.fields.design;
    let count = |kind| u64::try_from(design.count(kind)).unwrap_or(u64::MAX);
    CardDesignRow {
        url: page_of(stored.id),
        name: shown_name(t, stored),
        side: side_label(t, design.side),
        sheet: stored
            .fields
            .sheet
            .and_then(|id| sheets.iter().find(|sheet| sheet.id == id))
            .map(|sheet| sheet_name(t, sheet))
            .unwrap_or_default(),
        elements: t.get_numbers(
            "card-designs-elements",
            &[
                ("texts", count(ElementKind::Text)),
                ("barcodes", count(ElementKind::Barcode)),
                ("images", count(ElementKind::Image)),
                ("qr", count(ElementKind::Qr)),
            ],
        ),
        retired: stored.state == RowState::Retired,
    }
}

/// `GET /equipe/etiquetas/carteirinhas`: the list is on the Designs tab (item 25).
async fn list() -> Redirect {
    Redirect::to(&format!("{}#carteirinhas", label_designs::LIST))
}

/// What a refusal marks on the form.
#[derive(Debug, Default)]
struct Marks {
    fields: Vec<(&'static str, String)>,
    /// Element fields that do not read, as `element-N-field`.
    bad: Vec<String>,
    elements: Vec<(usize, String)>,
    elements_error: Option<String>,
    notice: Option<String>,
}

impl Marks {
    fn invalid(t: &I18n) -> Self {
        Self {
            notice: Some(t.get("print-settings-error-invalid")),
            ..Self::default()
        }
    }

    /// The element fields that do not read, each element told why once per kind of field.
    fn not_read(t: &I18n, bad: Vec<String>) -> Self {
        let mut marks = Self::invalid(t);
        for field in &bad {
            let Some((index, name)) = field
                .strip_prefix("element-")
                .and_then(|rest| rest.split_once('-'))
                .and_then(|(index, name)| Some((index.parse::<usize>().ok()?, name)))
            else {
                continue;
            };
            let key = match name {
                "across" | "down" | "width" | "height" => "print-settings-error-number",
                "image" => "card-design-error-no-image",
                _ => "label-design-error-whole-number",
            };
            let text = t.get(key);
            if !marks.elements.contains(&(index, text.clone())) {
                marks.elements.push((index, text));
            }
        }
        marks.bad = bad;
        marks
    }

    fn of_card(&mut self, t: &I18n, text: String, refusal: CardRefusal) {
        match refusal {
            CardRefusal::NoElements
            | CardRefusal::TooManyElements
            | CardRefusal::TooManyOfKind { .. } => self.elements_error = Some(text),
            CardRefusal::OutOfRange { element, number } => {
                let (low, high) = number.range();
                let text = t.get_numbers(
                    "label-design-error-range",
                    &[("low", u64::from(low)), ("high", u64::from(high))],
                );
                let field = match number {
                    elzevir_domain::card_design::CardNumber::Size => "size",
                    elzevir_domain::card_design::CardNumber::LineSpacing => "line_spacing",
                    elzevir_domain::card_design::CardNumber::MostLines => "lines",
                    elzevir_domain::card_design::CardNumber::BarcodeWidth => "barcode_width",
                    elzevir_domain::card_design::CardNumber::BarHeight => "bar_height",
                };
                self.bad.push(format!("element-{element}-{field}"));
                self.elements.push((element, text));
            }
            CardRefusal::QrSize { element } => {
                self.bad.push(format!("element-{element}-qr_size"));
                self.elements.push((element, text));
            }
            CardRefusal::Length { element }
            | CardRefusal::NoParts { element }
            | CardRefusal::TooManyParts { element }
            | CardRefusal::FixedText { element }
            | CardRefusal::QrPart { element } => self.elements.push((element, text)),
        }
    }

    fn of_refusal(t: &I18n, refusal: &PrintSettingsRefusal) -> Self {
        let text = t.get(refusal.message_key());
        match refusal {
            PrintSettingsRefusal::Invalid(problems) => {
                let mut marks = Self::invalid(t);
                for problem in problems {
                    let text = t.get(problem.message_key());
                    match problem {
                        FieldProblem::NameMissing | FieldProblem::NameTooLong => {
                            marks.fields.push(("name", text));
                        }
                        FieldProblem::DescriptionTooLong => {
                            marks.fields.push(("description", text));
                        }
                        FieldProblem::Card(refusal) => marks.of_card(t, text, *refusal),
                        // Other settings' problems never come from this form.
                        FieldProblem::TrayTooLong
                        | FieldProblem::Geometry(_)
                        | FieldProblem::Adjustment(_)
                        | FieldProblem::Design(_) => marks.notice = Some(text),
                    }
                }
                marks
            }
            PrintSettingsRefusal::NameTaken => Self {
                fields: vec![("name", text)],
                ..Self::invalid(t)
            },
            PrintSettingsRefusal::UnknownSheet(_)
            | PrintSettingsRefusal::NotCardsSheet(_)
            | PrintSettingsRefusal::RetiredSheet(_) => Self {
                fields: vec![("sheet", text)],
                ..Self::invalid(t)
            },
            PrintSettingsRefusal::UnknownImage(_)
            | PrintSettingsRefusal::RetiredImage(_)
            | PrintSettingsRefusal::FieldNotPrinted(_) => Self {
                elements_error: Some(text),
                ..Self::invalid(t)
            },
            _ => Self {
                notice: Some(text),
                ..Self::default()
            },
        }
    }

    fn of(&self, field: &str) -> Option<String> {
        self.fields
            .iter()
            .find(|(marked, _)| *marked == field)
            .map(|(_, text)| text.clone())
    }

    fn of_element(&self, index: usize) -> Vec<String> {
        self.elements
            .iter()
            .filter(|(marked, _)| *marked == index)
            .map(|(_, text)| text.clone())
            .collect()
    }

    fn is_bad(&self, index: usize, field: &str) -> bool {
        self.bad.contains(&format!("element-{index}-{field}"))
    }
}

/// `(value, label)` pairs as choices, `chosen` selected.
fn choices(pairs: impl IntoIterator<Item = (String, String)>, chosen: &str) -> Vec<PrintChoice> {
    pairs
        .into_iter()
        .map(|(value, label)| PrintChoice {
            selected: value == chosen,
            value,
            label,
        })
        .collect()
}

/// `name (retired)` for a retired row.
fn with_state(t: &I18n, name: String, state: RowState) -> String {
    if state == RowState::Retired {
        format!("{name} ({})", t.get("print-settings-retired"))
    } else {
        name
    }
}

/// What the editor offers besides what was posted: sheets, images and printed fields.
struct Offers<'a> {
    sheets: &'a [StoredSheet],
    images: &'a [StoredImage],
    fields: &'a [PatronFieldLine],
}

impl Offers<'_> {
    /// The cards sheets a design may prefer: in use ones, and `chosen` even when retired.
    fn sheets(&self, t: &I18n, chosen: &str) -> Vec<PrintChoice> {
        let offered = self.sheets.iter().filter(|sheet| {
            sheet.kind == SheetKind::Cards
                && (sheet.state == RowState::InUse || sheet.id.0.to_string() == chosen)
        });
        let none = (String::new(), t.get("label-design-sheet-none"));
        choices(
            std::iter::once(none).chain(offered.map(|sheet| {
                (
                    sheet.id.0.to_string(),
                    with_state(t, sheet_name(t, sheet), sheet.state),
                )
            })),
            chosen,
        )
    }

    /// The images an element may place: in use ones, and `chosen` even when retired.
    fn images(&self, t: &I18n, chosen: &str) -> Vec<PrintChoice> {
        let offered = self
            .images
            .iter()
            .filter(|image| image.state == RowState::InUse || image.id.0.to_string() == chosen);
        let none = (String::new(), t.get("card-design-image-none"));
        choices(
            std::iter::once(none).chain(offered.map(|image| {
                (
                    image.id.0.to_string(),
                    with_state(t, image.name.clone(), image.state),
                )
            })),
            chosen,
        )
    }

    /// The parts a slot offers: none, the patron's, the additional fields printed on
    /// cards (and `chosen` even when it is not), and a fixed text (item 14).
    fn parts(&self, t: &I18n, chosen: &str) -> Vec<PrintChoice> {
        let read = part_codes().map(|code| (code.to_owned(), t.get(&format!("card-part-{code}"))));
        let fields = self.fields.iter().filter_map(|field| {
            let code = field_code(field.id.0);
            (field.spec.printed_on_cards || code == chosen).then(|| (code, field.spec.name.clone()))
        });
        let mut pairs: Vec<(String, String)> =
            std::iter::once((String::new(), t.get("label-part-none")))
                .chain(read)
                .chain(fields)
                .chain(std::iter::once((
                    FIXED.to_owned(),
                    t.get("label-part-fixed"),
                )))
                .collect();
        if !pairs.iter().any(|(code, _)| code == chosen) {
            // A field deleted since: shown by its number so the refusal can name it.
            pairs.push((chosen.to_owned(), chosen.to_owned()));
        }
        choices(pairs, chosen)
    }

    /// The parts a QR code's slot offers: none, the card number and a fixed text (item 50),
    /// and `chosen` even when it is none of them, so the refusal can name it.
    fn qr_parts(t: &I18n, chosen: &str) -> Vec<PrintChoice> {
        let mut pairs: Vec<(String, String)> = vec![
            (String::new(), t.get("label-part-none")),
            ("card-number".to_owned(), t.get("card-part-card-number")),
            (FIXED.to_owned(), t.get("label-part-fixed")),
        ];
        if !pairs.iter().any(|(code, _)| code == chosen) {
            pairs.push((chosen.to_owned(), chosen.to_owned()));
        }
        choices(pairs, chosen)
    }
}

fn input(marks: &Marks, index: usize, field: &str, value: &str) -> CardInput {
    CardInput {
        name: format!("element-{index}-{field}"),
        value: value.to_owned(),
        invalid: marks.is_bad(index, field),
    }
}

fn element_row(
    t: &I18n,
    offers: &Offers<'_>,
    marks: &Marks,
    index: usize,
    element: &PostedElement,
) -> CardElementRow {
    let kind = element.kind().unwrap_or(ElementKind::Text);
    let code = kind_code(kind);
    let typed = |field: &str, value: &str| input(marks, index, field, value);
    let kind_label = t.get(&format!("card-design-kind-{code}"));
    CardElementRow {
        index,
        kind: code,
        legend: t.get_texts(
            "card-design-element",
            &[("number", &(index + 1).to_string()), ("kind", &kind_label)],
        ),
        kind_label,
        across: typed("across", &element.across),
        down: typed("down", &element.down),
        parts: (0..if kind == ElementKind::Qr {
            MAX_QR_PARTS
        } else {
            MAX_PARTS
        })
            .map(|slot| {
                let chosen = element.parts.get(slot).map_or("", String::as_str);
                PartSlot {
                    name: format!("element-{index}-part-{slot}"),
                    text_name: format!("element-{index}-text-{slot}"),
                    choices: match kind {
                        ElementKind::Text => offers.parts(t, chosen),
                        ElementKind::Qr => Offers::qr_parts(t, chosen),
                        ElementKind::Barcode | ElementKind::Image => Vec::new(),
                    },
                    text: element.texts.get(slot).cloned().unwrap_or_default(),
                }
            })
            .collect(),
        fonts: choices(
            FontFamily::ALL.into_iter().map(|each| {
                let code = font_code(each);
                (code.to_owned(), t.get(&format!("label-font-{code}")))
            }),
            &element.font,
        ),
        styles: choices(
            Style::ALL.into_iter().map(|each| {
                let code = style_code(each);
                (code.to_owned(), t.get(&format!("label-style-{code}")))
            }),
            &element.style,
        ),
        size: typed("size", &element.size),
        line_spacing: typed("line_spacing", &element.line_spacing),
        width: typed("width", &element.width),
        aligns: choices(
            ACROSS.into_iter().map(|each| {
                let code = across_code(each);
                (code.to_owned(), t.get(&format!("label-across-{code}")))
            }),
            &element.align,
        ),
        lines: typed("lines", &element.lines),
        ellipsis: element.ellipsis,
        symbologies: choices(
            Symbology::ALL
                .into_iter()
                .map(|each| (each.code().to_owned(), t.get(&symbology_key(each)))),
            &element.symbology,
        ),
        barcode_width: typed("barcode_width", &element.barcode_width),
        bar_height: typed("bar_height", &element.bar_height),
        number: element.number,
        images: if kind == ElementKind::Image {
            offers.images(t, &element.image)
        } else {
            Vec::new()
        },
        image_invalid: marks.is_bad(index, "image"),
        height: typed("height", &element.height),
        qr_size: typed("qr_size", &element.qr_size),
        errors: marks.of_element(index),
    }
}

/// Everything the form shows besides what was posted.
struct Context<'a> {
    action: String,
    stored: Option<&'a StoredCardDesign>,
    offers: Offers<'a>,
    marks: Marks,
    confirm_delete: bool,
    /// The sheet the preview shows.
    preview_sheet: Option<&'a StoredSheet>,
    drawn: Drawn,
}

/// The sheet the preview shows: the one chosen above it, else the preferred one, else the
/// first cards sheet in use (item 26).
fn preview_sheet<'a>(sheets: &'a [StoredSheet], posted: &Posted) -> Option<&'a StoredSheet> {
    let cards = || sheets.iter().filter(|sheet| sheet.kind == SheetKind::Cards);
    let named = |text: &str| {
        let id: i64 = text.parse().ok()?;
        cards().find(|sheet| sheet.id.0 == id)
    };
    named(&posted.preview_sheet)
        .or_else(|| named(&posted.sheet))
        .or_else(|| cards().find(|sheet| sheet.state == RowState::InUse))
}

/// The cards sheets the preview offers: in use ones and the one it shows.
fn preview_choices(
    t: &I18n,
    sheets: &[StoredSheet],
    shown: Option<&StoredSheet>,
) -> Vec<PrintChoice> {
    let shown_id = shown.map(|sheet| sheet.id);
    sheets
        .iter()
        .filter(|sheet| {
            sheet.kind == SheetKind::Cards
                && (sheet.state == RowState::InUse || Some(sheet.id) == shown_id)
        })
        .map(|sheet| PrintChoice {
            value: sheet.id.0.to_string(),
            label: sheet_name(t, sheet),
            selected: Some(sheet.id) == shown_id,
        })
        .collect()
}

/// The design to preview: one that reads and that item 18 accepts as far as the design
/// alone tells.
fn previewed(posted: &Posted) -> Option<elzevir_domain::card_design::CardDesign> {
    let fields = posted.fields()?.ok()?;
    fields.design.refusals().is_empty().then_some(fields.design)
}

/// The form, filled with what was posted or stored (item 26).
fn form(t: &I18n, posted: &Posted, context: Context<'_>) -> CardDesignForm {
    let stored = context.stored;
    let marks = context.marks;
    let offers = context.offers;
    let (unit, typed_in) = posted
        .units()
        .unwrap_or((LengthUnit::Millimetre, LengthUnit::Millimetre));
    CardDesignForm {
        action: context.action,
        row_version: posted.row_version,
        name: posted.name.clone(),
        factory_name: stored
            .and_then(|design| design.factory)
            .map(|factory| t.get(factory.name_key())),
        name_error: marks.of("name"),
        description: posted.description.clone(),
        description_error: marks.of("description"),
        sheets: offers.sheets(t, &posted.sheet),
        sheet_error: marks.of("sheet"),
        sides: choices(
            [Side::Front, Side::Back]
                .into_iter()
                .map(|side| (side_code(side).to_owned(), side_label(t, side))),
            &posted.side,
        ),
        outlines: posted.outlines,
        grid: posted.grid,
        units: unit_choices(t, unit),
        typed_in: typed_in.code(),
        date_languages: choices(
            DATE_LANGUAGES
                .into_iter()
                .map(|(code, _)| (code.to_owned(), t.get(&format!("card-design-date-{code}")))),
            &posted.date_language,
        ),
        elements: posted
            .elements
            .iter()
            .enumerate()
            .map(|(index, element)| element_row(t, &offers, &marks, index, element))
            .collect(),
        elements_error: marks.elements_error.clone(),
        adds: KINDS
            .into_iter()
            .filter(|(kind, _)| posted.can_add(*kind))
            .map(|(kind, _)| AddButton {
                action: format!("add-{}", kind_code(kind)),
                label: t.get(&format!("card-design-add-{}", kind_code(kind))),
            })
            .collect(),
        retired: stored.map(|design| design.state == RowState::Retired),
        uses: stored.map(|design| {
            t.get_numbers("print-sheets-used-by", &[("uses", u64::from(design.uses))])
        }),
        confirm_delete: context.confirm_delete,
        preview_sheets: preview_choices(t, offers.sheets, context.preview_sheet),
        preview_note: context
            .preview_sheet
            .map(|sheet| t.get_with("card-design-preview-note", "sheet", &sheet_name(t, sheet))),
        preview: context.drawn.svg,
        handles: context.drawn.handles.map(|handles| CardHandles {
            page: handles.page,
            card: handles.card,
            elements: handles.elements,
        }),
        warnings: context.drawn.warnings,
    }
}

/// What the editor reads besides the design: sheets, images and patron fields.
struct Read {
    sheets: Vec<StoredSheet>,
    adjustments: Vec<StoredAdjustment>,
    images: Vec<StoredImage>,
    fields: Vec<PatronFieldLine>,
}

/// The sheets, the images and the additional fields, or the answer that ends the request.
async fn offers(state: &AppState, settings: Arc<dyn PrintSettings>) -> Result<Read, Box<Response>> {
    let desk = state.patrons.clone();
    let read = tokio::task::spawn_blocking(move || {
        let fields = match desk {
            // Field names and settings only: designing a card needs no patron permission.
            Some(desk) => desk.fields().ok()?,
            None => Vec::new(),
        };
        Some(Read {
            sheets: settings.sheets().ok()?,
            adjustments: settings.adjustments().ok()?,
            images: settings.images().ok()?,
            fields,
        })
    })
    .await;
    match read {
        Ok(Some(read)) => Ok(read),
        Ok(None) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The stored design, or the answer that ends the request.
async fn read(
    settings: Arc<dyn PrintSettings>,
    id: CardDesignId,
) -> Result<StoredCardDesign, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.card_design(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Sends `command` as the operator, waiting for the writer.
async fn submit(
    session: &ActiveSession,
    settings: Arc<dyn PrintSettings>,
    command: CardDesignCommand,
) -> Result<Result<PrintSettingsOutput, PrintSettingsRefusal>, Box<Response>> {
    let actor = session.identity.id;
    let command = PrintSettingsCommand::CardDesign(command);
    match tokio::task::spawn_blocking(move || settings.change(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(PrintSettingsError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// One request's page: who asks, what is stored, and where the form posts.
struct Request<'a> {
    t: &'a I18n,
    session: &'a ActiveSession,
    title: String,
    action: String,
    stored: Option<&'a StoredCardDesign>,
    read: &'a Read,
    printer: Option<Arc<dyn LabelPrinter>>,
}

/// What a post asks for besides saving.
enum Asked {
    /// Saving, or a state change or delete of a stored design.
    Command(String),
    /// A page to send back: an element moved, added or removed, or the delete question.
    Page(Response),
}

impl Request<'_> {
    fn separator(&self) -> char {
        separator(self.t)
    }

    /// The form with `posted`, marked as `marks` says, with its preview; 422 when it
    /// carries a refusal.
    async fn page(&self, posted: &Posted, marks: Marks, confirm_delete: bool) -> Response {
        let notices = marks.notice.clone().map(refused).into_iter().collect();
        self.page_with(posted, marks, confirm_delete, notices).await
    }

    /// The form with `posted` and `notices`, with its preview.
    async fn page_with(
        &self,
        posted: &Posted,
        marks: Marks,
        confirm_delete: bool,
        notices: Vec<Notice>,
    ) -> Response {
        let shown = preview_sheet(&self.read.sheets, posted);
        let drawn = draw(
            self.t,
            self.printer.clone(),
            Preview {
                design: previewed(posted),
                sheet: shown,
                adjustments: &self.read.adjustments,
                images: &self.read.images,
                fields: &self.read.fields,
            },
        )
        .await;
        let form = form(
            self.t,
            posted,
            Context {
                action: self.action.clone(),
                stored: self.stored,
                offers: Offers {
                    sheets: &self.read.sheets,
                    images: &self.read.images,
                    fields: &self.read.fields,
                },
                marks,
                confirm_delete,
                preview_sheet: shown,
                drawn,
            },
        );
        let refusal = notices.iter().any(|notice| notice.refused);
        let mut response = render(&StaffCardDesign {
            t: self.t,
            csrf: &self.session.csrf,
            tabs: tabs(self.t, self.session, label_designs::LIST),
            notices,
            title: self.title.clone(),
            form,
        });
        if refusal && response.status() == StatusCode::OK {
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
        }
        response
    }

    /// The element buttons answer at once with the rearranged form, its lengths written
    /// in the display unit (item 26); anything else is a command. `None` for an action no
    /// page sends.
    async fn asked(&self, posted: &Posted) -> Option<Asked> {
        let action = posted.action.as_deref().unwrap_or("save");
        match action {
            "save" | "retire" | "restore" | "delete-confirmed" => {
                Some(Asked::Command(action.to_owned()))
            }
            "delete" => {
                let shown = Posted::of(self.stored?, self.separator());
                Some(Asked::Page(self.page(&shown, Marks::default(), true).await))
            }
            "preview" => {
                // The preview marks what keeps it from drawing, without refusing the page.
                let shown = posted.converted(self.separator());
                let marks = match self.problems(&shown)? {
                    Ok(_) => Marks::default(),
                    Err(marks) => Marks {
                        notice: None,
                        ..marks
                    },
                };
                Some(Asked::Page(self.page(&shown, marks, false).await))
            }
            _ => {
                let rearranged = posted
                    .rearranged(action, self.separator())?
                    .converted(self.separator());
                let page = self.page(&rearranged, Marks::default(), false);
                Some(Asked::Page(page.await))
            }
        }
    }

    /// The fields to save, or the page that refuses them; `None` for a form no page
    /// sends.
    async fn checked(&self, posted: &Posted) -> Option<Result<CardDesignFields, Response>> {
        Some(match self.problems(posted)? {
            Ok(fields) => Ok(fields),
            Err(marks) => Err(self.page(posted, marks, false).await),
        })
    }

    /// The fields to save, or what refuses them; `None` for a form no page sends.
    fn problems(&self, posted: &Posted) -> Option<Result<CardDesignFields, Marks>> {
        let factory = self.stored.is_some_and(|design| design.factory.is_some());
        Some(match posted.fields()? {
            Err(bad) => Err(Marks::not_read(self.t, bad)),
            Ok(fields) => fields
                .checked(factory)
                .map_err(|refusal| Marks::of_refusal(self.t, &refusal)),
        })
    }

    /// The answer to the writer's answer.
    async fn answered(
        &self,
        posted: &Posted,
        done: Result<PrintSettingsOutput, PrintSettingsRefusal>,
    ) -> Response {
        match done {
            Ok(PrintSettingsOutput::CardDesignSaved { id, .. }) => {
                Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
            }
            Ok(PrintSettingsOutput::CardDesignDeleted(_)) => {
                let query = serde_urlencoded::to_string([("apagado", self.title.as_str())])
                    .unwrap_or_default();
                Redirect::to(&format!("{}?{query}#carteirinhas", label_designs::LIST))
                    .into_response()
            }
            Err(refusal) => {
                self.page(posted, Marks::of_refusal(self.t, &refusal), false)
                    .await
            }
            // The card design commands never answer for anything else.
            Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

/// `GET /equipe/etiquetas/carteirinhas/nova` (item 25).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match offers(&state, settings).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: t.get("card-designs-new"),
        action: format!("{LIST}/nova"),
        stored: None,
        read: &read,
        printer: state.label_printer.clone(),
    };
    let blank = Posted::of_design(
        &elzevir_domain::card_design::CardDesign::new_default(),
        separator(t),
    );
    request
        .page_with(&blank, Marks::default(), false, Vec::new())
        .await
}

/// Query string of one design's page: set after a save.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    salvo: Option<String>,
}

/// `GET /equipe/etiquetas/carteirinhas/{id}` (items 25 and 26).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ShowParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(Arc::clone(&settings), CardDesignId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let read = match offers(&state, settings).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("print-settings-saved"))])
        .unwrap_or_default();
    let request = Request {
        t,
        session: &session,
        title: shown_name(t, &stored),
        action: page_of(stored.id),
        stored: Some(&stored),
        read: &read,
        printer: state.label_printer.clone(),
    };
    request
        .page_with(
            &Posted::of(&stored, separator(t)),
            Marks::default(),
            false,
            notices,
        )
        .await
}

/// The posted form, once its token matches; the answer that ends the request otherwise.
fn posted_form(
    session: &ActiveSession,
    pairs: Vec<(String, String)>,
) -> Result<Posted, Box<Response>> {
    let Some(posted) = Posted::from_pairs(pairs) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(posted)
}

/// `POST /equipe/etiquetas/carteirinhas/nova`: adds a design, or answers an element
/// button (items 11 to 18 and 26).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let read = match offers(&state, Arc::clone(&settings)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: t.get("card-designs-new"),
        action: format!("{LIST}/nova"),
        stored: None,
        read: &read,
        printer: state.label_printer.clone(),
    };
    match request.asked(&posted).await {
        Some(Asked::Page(page)) => return page,
        Some(Asked::Command(action)) if action == "save" => {}
        // Only a stored design can be retired, brought back or deleted.
        None | Some(Asked::Command(_)) => return StatusCode::BAD_REQUEST.into_response(),
    }
    let fields = match request.checked(&posted).await {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Err(page)) => return page,
        Some(Ok(fields)) => fields,
    };
    match submit(&session, settings, CardDesignCommand::Add(Box::new(fields))).await {
        Ok(done) => request.answered(&posted, done).await,
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/carteirinhas/{id}`: saves, answers an element button,
/// retires, brings back or deletes (items 22 and 26).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = CardDesignId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let read = match offers(&state, Arc::clone(&settings)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: shown_name(t, &stored),
        action: page_of(id),
        stored: Some(&stored),
        read: &read,
        printer: state.label_printer.clone(),
    };
    let action = match request.asked(&posted).await {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Asked::Page(page)) => return page,
        Some(Asked::Command(action)) => action,
    };
    let command = match action.as_str() {
        "save" => match request.checked(&posted).await {
            None => return StatusCode::BAD_REQUEST.into_response(),
            Some(Err(page)) => return page,
            Some(Ok(fields)) => CardDesignCommand::Edit {
                id,
                row_version,
                fields: Box::new(fields),
            },
        },
        "retire" | "restore" => CardDesignCommand::SetState {
            id,
            row_version,
            state: if action == "retire" {
                RowState::Retired
            } else {
                RowState::InUse
            },
        },
        _ => CardDesignCommand::Delete { id, row_version },
    };
    let shown = if matches!(command, CardDesignCommand::Edit { .. }) {
        posted
    } else {
        // A refused state change or delete shows the stored row, not what was posted.
        Posted::of(&stored, separator(t))
    };
    match submit(&session, settings, command).await {
        Ok(done) => request.answered(&shown, done).await,
        Err(response) => *response,
    }
}
