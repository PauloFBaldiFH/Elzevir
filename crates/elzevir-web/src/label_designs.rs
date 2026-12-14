// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of label designs, the Designs tab of labels and cards
//! (docs/specs/catalog/labels.md, items 32 to 38, 48 and 49). Without script every button
//! posts the form and the page comes back with the change, nothing saved until Save.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::print_settings::{
    DesignFields, DesignId, FieldProblem, PrintSettings, PrintSettingsCommand, PrintSettingsError,
    PrintSettingsOutput, PrintSettingsRefusal, RowState, StoredAdjustment, StoredDesign,
    StoredSheet,
};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::label_design::{
    Arrangement, CallNumberSplit, Design, DesignNumber, DesignRefusal, FontFamily, MAX_ELEMENTS,
    MAX_PARTS, Style,
};
use elzevir_domain::print_sheet::SheetKind;
use elzevir_domain::symbology::Symbology;
use elzevir_web_templates::{
    DesignForm, DesignRow, ElementRow, I18n, Notice, NumberInput, PartSlot, PrintChoice,
    StaffLabelDesign, StaffLabelDesigns,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::label_design_form::{
    ACROSS, BARCODE_NUMBERS, DOWN, Posted, PostedElement, TEXT_NUMBERS, across_code,
    arrangement_key, down_code, font_code, number_field, part_codes, part_label, style_code,
    symbology_key,
};
use crate::label_design_preview::{Drawn, draw};
use crate::print_adjustments::{open, tabs};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The list of designs, the first tab of labels and cards (item 48).
pub(crate) const LIST: &str = "/equipe/etiquetas/desenhos";

/// The design pages (items 48 and 49).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route("/equipe/etiquetas/desenhos/novo", get(new).post(add))
        .route("/equipe/etiquetas/desenhos/{id}", get(show).post(change))
}

fn page_of(id: DesignId) -> String {
    format!("{LIST}/{}", id.0)
}

/// The name shown for a stored design: the library's, or the factory one (item 36).
pub(crate) fn shown_name(t: &I18n, design: &StoredDesign) -> String {
    match (&design.fields.name, design.factory) {
        (Some(name), _) => name.clone(),
        (None, Some(factory)) => t.get(factory.name_key()),
        (None, None) => String::new(),
    }
}

/// The name shown for a sheet: the library's, or the factory one.
pub(crate) fn sheet_name(t: &I18n, sheet: &StoredSheet) -> String {
    match (&sheet.fields.name, sheet.factory) {
        (Some(name), _) => name.clone(),
        (None, Some(factory)) => t.get(factory.name_key()),
        (None, None) => String::new(),
    }
}

/// One row of the list (item 48).
fn row(t: &I18n, stored: &StoredDesign) -> DesignRow {
    let design = &stored.fields.design;
    let barcode = design.arrangement != Arrangement::TextOnly;
    DesignRow {
        url: page_of(stored.id),
        name: shown_name(t, stored),
        arrangement: t.get(&arrangement_key(design.arrangement)),
        symbology: if barcode {
            t.get(&symbology_key(design.symbology))
        } else {
            String::new()
        },
        font: if design.arrangement.prints_text() {
            t.get_texts(
                "label-designs-font-size",
                &[
                    (
                        "font",
                        &t.get(&format!("label-font-{}", font_code(design.font))),
                    ),
                    ("size", &design.size.to_string()),
                ],
            )
        } else {
            String::new()
        },
        retired: stored.state == RowState::Retired,
        uses: t.get_numbers("print-sheets-used-by", &[("uses", u64::from(stored.uses))]),
    }
}

/// Query string of the list: the name of the design just deleted.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    apagado: Option<String>,
}

/// `GET /equipe/etiquetas/desenhos` (item 48), with the card designs under the label
/// designs (patron-cards.md, item 25).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PrintSettingsError>((
            settings.designs()?,
            settings.card_designs()?,
            settings.sheets()?,
        ))
    })
    .await;
    let Ok(Ok((stored, cards, sheets))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("print-sheets-deleted", "name", &name))])
        .unwrap_or_default();
    render(&StaffLabelDesigns {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        rows: stored.iter().map(|design| row(t, design)).collect(),
        card_rows: cards
            .iter()
            .map(|design| crate::card_designs::row(t, design, &sheets))
            .collect(),
    })
}

/// What a refusal marks on the form.
#[derive(Debug, Default)]
struct Marks {
    fields: Vec<(String, String)>,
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

    /// The fields that are not whole numbers; an element's most lines marks its element.
    fn not_numbers(t: &I18n, fields: Vec<String>) -> Self {
        let mut marks = Self::invalid(t);
        let text = t.get("label-design-error-whole-number");
        for field in fields {
            let element = field
                .strip_prefix("element-")
                .and_then(|rest| rest.strip_suffix("-lines"))
                .and_then(|index| index.parse().ok());
            match element {
                Some(index) => marks.elements.push((index, text.clone())),
                None => marks.fields.push((field, text.clone())),
            }
        }
        marks
    }

    fn of_design(&mut self, t: &I18n, text: String, refusal: DesignRefusal) {
        match refusal {
            DesignRefusal::OutOfRange { number } => {
                let (low, high) = number.range();
                let text = t.get_numbers(
                    "label-design-error-range",
                    &[("low", u64::from(low)), ("high", u64::from(high))],
                );
                self.fields.push((number_field(number).to_owned(), text));
            }
            DesignRefusal::NoElements | DesignRefusal::TooManyElements => {
                self.elements_error = Some(text);
            }
            DesignRefusal::NoParts { element }
            | DesignRefusal::TooManyParts { element }
            | DesignRefusal::MostLines { element }
            | DesignRefusal::FixedText { element }
            | DesignRefusal::SplitNotCallNumber { element } => {
                self.elements.push((element, text));
            }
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
                            marks.fields.push(("name".to_owned(), text));
                        }
                        FieldProblem::DescriptionTooLong => {
                            marks.fields.push(("description".to_owned(), text));
                        }
                        FieldProblem::Design(refusal) => marks.of_design(t, text, *refusal),
                        // A sheet's or an adjustment's problems never come from this form.
                        FieldProblem::TrayTooLong
                        | FieldProblem::Geometry(_)
                        | FieldProblem::Adjustment(_)
                        | FieldProblem::Card(_) => marks.notice = Some(text),
                    }
                }
                marks
            }
            PrintSettingsRefusal::NameTaken => Self {
                fields: vec![("name".to_owned(), text)],
                ..Self::invalid(t)
            },
            PrintSettingsRefusal::UnknownSheet(_)
            | PrintSettingsRefusal::NotLabelsSheet(_)
            | PrintSettingsRefusal::RetiredSheet(_) => Self {
                fields: vec![("sheet".to_owned(), text)],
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
            .find(|(marked, _)| marked == field)
            .map(|(_, text)| text.clone())
    }

    fn of_element(&self, index: usize) -> Vec<String> {
        self.elements
            .iter()
            .filter(|(marked, _)| *marked == index)
            .map(|(_, text)| text.clone())
            .collect()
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

/// The labels sheets a design may prefer: in use ones, and `current` even when retired.
fn sheet_choices(
    t: &I18n,
    sheets: &[StoredSheet],
    current: &str,
    chosen: &str,
) -> Vec<PrintChoice> {
    let offered = sheets.iter().filter(|sheet| {
        sheet.kind == SheetKind::Labels
            && (sheet.state == RowState::InUse || sheet.id.0.to_string() == current)
    });
    let none = (String::new(), t.get("label-design-sheet-none"));
    choices(
        std::iter::once(none).chain(offered.map(|sheet| {
            let name = sheet_name(t, sheet);
            let label = if sheet.state == RowState::Retired {
                format!("{name} ({})", t.get("print-settings-retired"))
            } else {
                name
            };
            (sheet.id.0.to_string(), label)
        })),
        chosen,
    )
}

fn number_inputs(
    t: &I18n,
    posted: &Posted,
    numbers: [(&'static str, DesignNumber); 2],
    marks: &Marks,
) -> Vec<NumberInput> {
    numbers
        .into_iter()
        .map(|(name, number)| {
            let (low, high) = number.range();
            NumberInput {
                name,
                label: t.get(&format!("label-design-{name}")),
                hint: t.get_numbers(
                    &format!("label-design-{name}-hint"),
                    &[("low", u64::from(low)), ("high", u64::from(high))],
                ),
                value: match name {
                    "barcode_width" => posted.barcode_width.clone(),
                    "bar_height" => posted.bar_height.clone(),
                    "size" => posted.size.clone(),
                    _ => posted.line_spacing.clone(),
                },
                error: marks.of(name),
            }
        })
        .collect()
}

fn element_rows(t: &I18n, elements: &[PostedElement], marks: &Marks) -> Vec<ElementRow> {
    let part_choices = |chosen: &str| {
        choices(
            std::iter::once((String::new(), t.get("label-part-none")))
                .chain(part_codes().map(|code| (code.to_owned(), part_label(t, code)))),
            chosen,
        )
    };
    elements
        .iter()
        .enumerate()
        .map(|(index, element)| ElementRow {
            index,
            legend: t.get_numbers(
                "label-design-element",
                &[("number", u64::try_from(index + 1).unwrap_or(u64::MAX))],
            ),
            parts: (0..MAX_PARTS)
                .map(|slot| PartSlot {
                    name: format!("element-{index}-part-{slot}"),
                    text_name: format!("element-{index}-text-{slot}"),
                    choices: part_choices(element.parts.get(slot).map_or("", String::as_str)),
                    text: element.texts.get(slot).cloned().unwrap_or_default(),
                })
                .collect(),
            styles: choices(
                Style::ALL.into_iter().map(|style| {
                    let code = style_code(style);
                    (code.to_owned(), t.get(&format!("label-style-{code}")))
                }),
                &element.style,
            ),
            lines: element.lines.clone(),
            ellipsis: element.ellipsis,
            split: element.split,
            split_methods: choices(
                CallNumberSplit::ALL.into_iter().map(|method| {
                    let code = method.code();
                    (
                        code.to_owned(),
                        t.get(&format!("label-design-split-{code}")),
                    )
                }),
                if element.split_method.is_empty() {
                    CallNumberSplit::Dewey.code()
                } else {
                    &element.split_method
                },
            ),
            errors: marks.of_element(index),
        })
        .collect()
}

/// Everything the form shows besides what was posted.
struct Context<'a> {
    action: String,
    stored: Option<&'a StoredDesign>,
    sheets: &'a [StoredSheet],
    marks: Marks,
    confirm_delete: bool,
    /// The sheet the preview shows.
    preview_sheet: Option<&'a StoredSheet>,
    drawn: Drawn,
}

/// The sheet the preview shows: the one chosen above it, else the preferred one, else the
/// first labels sheet in use (item 49).
fn preview_sheet<'a>(sheets: &'a [StoredSheet], posted: &Posted) -> Option<&'a StoredSheet> {
    let labels = || {
        sheets
            .iter()
            .filter(|sheet| sheet.kind == SheetKind::Labels)
    };
    let named = |text: &str| {
        let id: i64 = text.parse().ok()?;
        labels().find(|sheet| sheet.id.0 == id)
    };
    named(&posted.preview_sheet)
        .or_else(|| named(&posted.sheet))
        .or_else(|| labels().find(|sheet| sheet.state == RowState::InUse))
}

/// The labels sheets the preview offers: in use ones and the one it shows.
fn preview_choices(
    t: &I18n,
    sheets: &[StoredSheet],
    shown: Option<&StoredSheet>,
) -> Vec<PrintChoice> {
    let shown_id = shown.map(|sheet| sheet.id);
    sheets
        .iter()
        .filter(|sheet| {
            sheet.kind == SheetKind::Labels
                && (sheet.state == RowState::InUse || Some(sheet.id) == shown_id)
        })
        .map(|sheet| PrintChoice {
            value: sheet.id.0.to_string(),
            label: sheet_name(t, sheet),
            selected: Some(sheet.id) == shown_id,
        })
        .collect()
}

/// The design to preview: one that reads and that item 35 accepts.
fn previewed(posted: &Posted) -> Option<Design> {
    let fields = posted.fields()?.ok()?;
    fields.design.refusals().is_empty().then_some(fields.design)
}

/// The form, filled with what was posted or stored (item 49).
fn form(t: &I18n, posted: &Posted, context: Context<'_>) -> DesignForm {
    let stored = context.stored;
    let marks = context.marks;
    let current = stored
        .and_then(|design| design.fields.sheet)
        .map(|id| id.0.to_string())
        .unwrap_or_default();
    DesignForm {
        action: context.action,
        row_version: posted.row_version,
        name: posted.name.clone(),
        factory_name: stored
            .and_then(|design| design.factory)
            .map(|factory| t.get(factory.name_key())),
        name_error: marks.of("name"),
        description: posted.description.clone(),
        description_error: marks.of("description"),
        sheets: sheet_choices(t, context.sheets, &current, &posted.sheet),
        sheet_error: marks.of("sheet"),
        arrangements: choices(
            Arrangement::ALL
                .into_iter()
                .map(|each| (each.code().to_owned(), t.get(&arrangement_key(each)))),
            &posted.arrangement,
        ),
        symbologies: choices(
            Symbology::ALL
                .into_iter()
                .map(|each| (each.code().to_owned(), t.get(&symbology_key(each)))),
            &posted.symbology,
        ),
        barcode_numbers: number_inputs(t, posted, BARCODE_NUMBERS, &marks),
        outlines: posted.outlines,
        fonts: choices(
            FontFamily::ALL.into_iter().map(|each| {
                let code = font_code(each);
                (code.to_owned(), t.get(&format!("label-font-{code}")))
            }),
            &posted.font,
        ),
        text_numbers: number_inputs(t, posted, TEXT_NUMBERS, &marks),
        across: choices(
            ACROSS.into_iter().map(|each| {
                let code = across_code(each);
                (code.to_owned(), t.get(&format!("label-across-{code}")))
            }),
            &posted.across,
        ),
        down: choices(
            DOWN.into_iter().map(|each| {
                let code = down_code(each);
                (code.to_owned(), t.get(&format!("label-down-{code}")))
            }),
            &posted.down,
        ),
        elements: element_rows(t, &posted.elements, &marks),
        elements_error: marks.elements_error.clone(),
        can_add: posted.elements.len() < MAX_ELEMENTS,
        retired: stored.map(|design| design.state == RowState::Retired),
        uses: stored.map(|design| {
            t.get_numbers("print-sheets-used-by", &[("uses", u64::from(design.uses))])
        }),
        confirm_delete: context.confirm_delete,
        preview_sheets: preview_choices(t, context.sheets, context.preview_sheet),
        preview_note: context
            .preview_sheet
            .map(|sheet| t.get_with("label-design-preview-note", "sheet", &sheet_name(t, sheet))),
        preview: context.drawn.svg,
        warnings: context.drawn.warnings,
    }
}

/// The page of one design; 422 when it shows a refusal.
fn design_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    notices: Vec<Notice>,
    form: DesignForm,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffLabelDesign {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices,
        title,
        form,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The sheets and the printer adjustments, or the answer that ends the request.
async fn sheets(
    settings: Arc<dyn PrintSettings>,
) -> Result<(Vec<StoredSheet>, Vec<StoredAdjustment>), Box<Response>> {
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PrintSettingsError>((settings.sheets()?, settings.adjustments()?))
    })
    .await;
    match read {
        Ok(Ok(read)) => Ok(read),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The stored design, or the answer that ends the request.
async fn read(
    settings: Arc<dyn PrintSettings>,
    id: DesignId,
) -> Result<StoredDesign, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.design(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// A new design's form: Koha's new layout with a readable size (item 37).
fn blank() -> Posted {
    Posted::of_design(&Design::new_default())
}

/// `GET /equipe/etiquetas/desenhos/novo` (item 48).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (sheets, adjustments) = match sheets(settings).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: t.get("label-designs-new"),
        action: format!("{LIST}/novo"),
        stored: None,
        sheets: &sheets,
        adjustments: &adjustments,
        printer: state.label_printer.clone(),
    };
    request
        .page_with(&blank(), Marks::default(), false, Vec::new())
        .await
}

/// Query string of one design's page: set after a save.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    salvo: Option<String>,
}

/// `GET /equipe/etiquetas/desenhos/{id}` (items 48 and 49).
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
    let id = DesignId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let (sheets, adjustments) = match sheets(settings).await {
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
        action: page_of(id),
        stored: Some(&stored),
        sheets: &sheets,
        adjustments: &adjustments,
        printer: state.label_printer.clone(),
    };
    request
        .page_with(&Posted::of(&stored), Marks::default(), false, notices)
        .await
}

/// Sends `command` as the operator, waiting for the writer.
async fn submit(
    session: &ActiveSession,
    settings: Arc<dyn PrintSettings>,
    command: PrintSettingsCommand,
) -> Result<Result<PrintSettingsOutput, PrintSettingsRefusal>, Box<Response>> {
    let actor = session.identity.id;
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
    stored: Option<&'a StoredDesign>,
    sheets: &'a [StoredSheet],
    adjustments: &'a [StoredAdjustment],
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
        let shown = preview_sheet(self.sheets, posted);
        let drawn = draw(
            self.t,
            self.printer.clone(),
            previewed(posted),
            shown,
            self.adjustments,
        )
        .await;
        let form = form(
            self.t,
            posted,
            Context {
                action: self.action.clone(),
                stored: self.stored,
                sheets: self.sheets,
                marks,
                confirm_delete,
                preview_sheet: shown,
                drawn,
            },
        );
        design_page(self.t, self.session, self.title.clone(), notices, form)
    }

    /// The element buttons answer at once with the rearranged form (item 49); anything
    /// else is a command. `None` for an action no page sends.
    async fn asked(&self, posted: &Posted) -> Option<Asked> {
        let action = posted.action.as_deref().unwrap_or("save");
        match action {
            "save" | "retire" | "restore" | "delete-confirmed" => {
                Some(Asked::Command(action.to_owned()))
            }
            "delete" => {
                let stored = self.stored?;
                let shown = Posted::of(stored);
                Some(Asked::Page(self.page(&shown, Marks::default(), true).await))
            }
            "preview" => {
                // The preview marks what keeps it from drawing, without refusing the page.
                let marks = match self.problems(posted)? {
                    Ok(_) => Marks::default(),
                    Err(marks) => Marks {
                        notice: None,
                        ..marks
                    },
                };
                Some(Asked::Page(self.page(posted, marks, false).await))
            }
            _ => {
                let rearranged = posted.rearranged(action)?;
                let page = self.page(&rearranged, Marks::default(), false);
                Some(Asked::Page(page.await))
            }
        }
    }

    /// The fields to save, checked before the writer, or the page that refuses them;
    /// `None` for a form no page sends.
    async fn checked(&self, posted: &Posted) -> Option<Result<DesignFields, Response>> {
        Some(match self.problems(posted)? {
            Ok(fields) => Ok(fields),
            Err(marks) => Err(self.page(posted, marks, false).await),
        })
    }

    /// The fields to save, or what refuses them; `None` for a form no page sends.
    fn problems(&self, posted: &Posted) -> Option<Result<DesignFields, Marks>> {
        let factory = self.stored.is_some_and(|design| design.factory.is_some());
        Some(match posted.fields()? {
            Err(bad) => Err(Marks::not_numbers(self.t, bad)),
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
            Ok(PrintSettingsOutput::DesignSaved { id, .. }) => {
                Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
            }
            Ok(PrintSettingsOutput::DesignDeleted(_)) => {
                let query = serde_urlencoded::to_string([("apagado", self.title.as_str())])
                    .unwrap_or_default();
                Redirect::to(&format!("{LIST}?{query}")).into_response()
            }
            Err(refusal) => {
                self.page(posted, Marks::of_refusal(self.t, &refusal), false)
                    .await
            }
            // The design commands never answer for a sheet or an adjustment.
            Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

/// `POST /equipe/etiquetas/desenhos/novo`: adds a design, or answers an element button
/// (items 32 to 35 and 49).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(posted) = Posted::from_pairs(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (sheets, adjustments) = match sheets(Arc::clone(&settings)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: t.get("label-designs-new"),
        action: format!("{LIST}/novo"),
        stored: None,
        sheets: &sheets,
        adjustments: &adjustments,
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
    match submit(
        &session,
        settings,
        PrintSettingsCommand::AddDesign(Box::new(fields)),
    )
    .await
    {
        Ok(done) => request.answered(&posted, done).await,
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/desenhos/{id}`: saves, answers an element button, retires,
/// brings back or deletes (items 38 and 49).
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
    let Some(posted) = Posted::from_pairs(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = DesignId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let (sheets, adjustments) = match sheets(Arc::clone(&settings)).await {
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
        sheets: &sheets,
        adjustments: &adjustments,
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
            Some(Ok(fields)) => PrintSettingsCommand::EditDesign {
                id,
                row_version,
                fields: Box::new(fields),
            },
        },
        "retire" | "restore" => PrintSettingsCommand::SetDesignState {
            id,
            row_version,
            state: if action == "retire" {
                RowState::Retired
            } else {
                RowState::InUse
            },
        },
        _ => PrintSettingsCommand::DeleteDesign { id, row_version },
    };
    let shown = if matches!(command, PrintSettingsCommand::EditDesign { .. }) {
        posted
    } else {
        // A refused state change or delete shows the stored row, not what was posted.
        Posted::of(&stored)
    };
    match submit(&session, settings, command).await {
        Ok(done) => request.answered(&shown, done).await,
        Err(response) => *response,
    }
}
