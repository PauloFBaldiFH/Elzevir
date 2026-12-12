// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of sheets, the first tab of labels and cards, with the preview drawn by
//! the server (docs/specs/catalog/labels.md, items 10 to 14, 18, 19 and 22 to 25).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::print_settings::{
    AdjustmentId, FieldProblem, PrintSettings, PrintSettingsCommand, PrintSettingsError,
    PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetFields, SheetId, StoredAdjustment,
    StoredSheet,
};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{
    Adjustment, Axis, Sheet, SheetDraft, SheetKind, SheetLength, SheetRefusal,
};
use elzevir_web_templates::{
    I18n, LengthGroup, LengthInput, Notice, PrintChoice, SheetForm, SheetRow, StaffPrintSheet,
    StaffPrintSheets,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::print_adjustments::{open, separator, tabs, unit_choices};
use crate::print_preview::sheet_svg;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The list of sheets.
pub(crate) const LIST: &str = "/equipe/etiquetas/folhas";

/// The sheet pages (item 22).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route("/equipe/etiquetas/folhas/nova", get(new).post(add))
        .route("/equipe/etiquetas/folhas/{id}", get(show).post(change))
}

/// The page sizes the form offers, in micrometres, each also sideways (item 14).
const PAGE_SIZES: [(&str, i64, i64); 4] = [
    ("a4", 210_000, 297_000),
    ("a5", 148_000, 210_000),
    ("letter", 215_900, 279_400),
    ("legal", 215_900, 355_600),
];

/// The width and height of a page size code, such as `a4` or `a4-sideways`.
fn page_size(code: &str) -> Option<(Length, Length)> {
    let (name, sideways) = match code.strip_suffix("-sideways") {
        Some(name) => (name, true),
        None => (code, false),
    };
    let (_, width, height) = PAGE_SIZES.into_iter().find(|(each, _, _)| *each == name)?;
    let (width, height) = if sideways {
        (height, width)
    } else {
        (width, height)
    };
    Some((
        Length::from_micrometres(width),
        Length::from_micrometres(height),
    ))
}

/// The code of the page size `width` × `height` is, or `other`.
fn size_code(width: Length, height: Length) -> String {
    for (name, _, _) in PAGE_SIZES {
        for code in [name.to_owned(), format!("{name}-sideways")] {
            if page_size(&code) == Some((width, height)) {
                return code;
            }
        }
    }
    "other".to_owned()
}

fn page_size_choices(t: &I18n, chosen: &str) -> Vec<PrintChoice> {
    let mut codes = Vec::new();
    for (name, _, _) in PAGE_SIZES {
        codes.push(name.to_owned());
        codes.push(format!("{name}-sideways"));
    }
    codes.push("other".to_owned());
    codes
        .into_iter()
        .map(|code| PrintChoice {
            label: t.get(&format!("print-page-{code}")),
            selected: code == chosen,
            value: code,
        })
        .collect()
}

/// The fields of the form, by group, each with whether it is a count (item 23).
const GROUPS: [(&str, &[&str]); 3] = [
    ("print-sheets-page", &["page_width", "page_height"]),
    (
        "print-sheets-labels",
        &[
            "label_width",
            "label_height",
            "columns",
            "rows",
            "top_padding",
            "left_padding",
        ],
    ),
    (
        "print-sheets-spacing",
        &["top_margin", "left_margin", "column_gap", "row_gap"],
    ),
];

/// The fields that have a sentence under them.
const HINTED: [&str; 6] = [
    "top_padding",
    "left_padding",
    "top_margin",
    "left_margin",
    "column_gap",
    "row_gap",
];

/// The form field of a length of the geometry.
const fn field_of(length: SheetLength) -> &'static str {
    match length {
        SheetLength::PageWidth => "page_width",
        SheetLength::PageHeight => "page_height",
        SheetLength::LabelWidth => "label_width",
        SheetLength::LabelHeight => "label_height",
        SheetLength::TopMargin => "top_margin",
        SheetLength::LeftMargin => "left_margin",
        SheetLength::TopPadding => "top_padding",
        SheetLength::LeftPadding => "left_padding",
        SheetLength::ColumnGap => "column_gap",
        SheetLength::RowGap => "row_gap",
    }
}

/// The length of the geometry a field names.
fn length_of(field: &str) -> Option<SheetLength> {
    [
        SheetLength::PageWidth,
        SheetLength::PageHeight,
        SheetLength::LabelWidth,
        SheetLength::LabelHeight,
        SheetLength::TopMargin,
        SheetLength::LeftMargin,
        SheetLength::TopPadding,
        SheetLength::LeftPadding,
        SheetLength::ColumnGap,
        SheetLength::RowGap,
    ]
    .into_iter()
    .find(|length| field_of(*length) == field)
}

const fn draft_length(draft: &SheetDraft, length: SheetLength) -> Length {
    match length {
        SheetLength::PageWidth => draft.page_width,
        SheetLength::PageHeight => draft.page_height,
        SheetLength::LabelWidth => draft.label_width,
        SheetLength::LabelHeight => draft.label_height,
        SheetLength::TopMargin => draft.top_margin,
        SheetLength::LeftMargin => draft.left_margin,
        SheetLength::TopPadding => draft.top_padding,
        SheetLength::LeftPadding => draft.left_padding,
        SheetLength::ColumnGap => draft.column_gap,
        SheetLength::RowGap => draft.row_gap,
    }
}

const fn axis_code(axis: Axis) -> &'static str {
    match axis {
        Axis::Across => "across",
        Axis::Down => "down",
    }
}

const fn kind_code(kind: SheetKind) -> &'static str {
    match kind {
        SheetKind::Labels => "labels",
        SheetKind::Cards => "cards",
    }
}

fn kind_from(code: &str) -> Option<SheetKind> {
    [SheetKind::Labels, SheetKind::Cards]
        .into_iter()
        .find(|kind| kind_code(*kind) == code)
}

fn kind_label(t: &I18n, kind: SheetKind) -> String {
    t.get(&format!("print-sheet-kind-{}", kind_code(kind)))
}

/// The name shown for a stored sheet: the library's, or the factory one (item 13).
fn shown_name(t: &I18n, sheet: &StoredSheet) -> String {
    match (&sheet.fields.name, sheet.factory) {
        (Some(name), _) => name.clone(),
        (None, Some(factory)) => t.get(factory.name_key()),
        (None, None) => String::new(),
    }
}

fn page_of(id: SheetId) -> String {
    format!("{LIST}/{}", id.0)
}

/// "A4 · 5 × 13 · 38.1 × 21.2 mm" (item 22).
fn summary(t: &I18n, fields: &SheetFields) -> String {
    let draft = &fields.geometry;
    let shown = |length: Length| length.format(fields.unit, separator(t));
    let code = size_code(draft.page_width, draft.page_height);
    let page = if code == "other" {
        format!(
            "{} × {} {}",
            shown(draft.page_width),
            shown(draft.page_height),
            fields.unit.code()
        )
    } else {
        t.get(&format!("print-page-{code}"))
    };
    format!(
        "{page} · {} × {} · {} × {} {}",
        draft.columns,
        draft.rows,
        shown(draft.label_width),
        shown(draft.label_height),
        fields.unit.code()
    )
}

fn uses_text(t: &I18n, uses: u32) -> String {
    t.get_numbers("print-sheets-used-by", &[("uses", u64::from(uses))])
}

/// Query string of the list: the name of the sheet just deleted.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    apagado: Option<String>,
}

/// `GET /equipe/etiquetas/folhas` (item 22).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || settings.sheets()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows = stored
        .iter()
        .map(|sheet| SheetRow {
            url: page_of(sheet.id),
            name: shown_name(t, sheet),
            kind: kind_label(t, sheet.kind),
            summary: summary(t, &sheet.fields),
            retired: sheet.state == RowState::Retired,
            uses: sheet.uses.to_string(),
        })
        .collect();
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("print-sheets-deleted", "name", &name))])
        .unwrap_or_default();
    render(&StaffPrintSheets {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        rows,
    })
}

/// The form as posted (item 23).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Posted {
    csrf: String,
    #[serde(default)]
    row_version: Option<i64>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    typed_in: String,
    #[serde(default)]
    page_size: String,
    #[serde(default)]
    page_width: String,
    #[serde(default)]
    page_height: String,
    #[serde(default)]
    label_width: String,
    #[serde(default)]
    label_height: String,
    #[serde(default)]
    columns: String,
    #[serde(default)]
    rows: String,
    #[serde(default)]
    top_padding: String,
    #[serde(default)]
    left_padding: String,
    #[serde(default)]
    top_margin: String,
    #[serde(default)]
    left_margin: String,
    #[serde(default)]
    column_gap: String,
    #[serde(default)]
    row_gap: String,
    #[serde(default)]
    adjustment: String,
    #[serde(default)]
    preview_adjustment: Option<String>,
    #[serde(default)]
    action: Option<String>,
}

/// What a form describes, or the fields that are not numbers.
type Read = Result<SheetFields, Vec<&'static str>>;

impl Posted {
    /// The fields of a stored sheet, written in its unit.
    fn of(t: &I18n, stored: &StoredSheet) -> Self {
        let fields = &stored.fields;
        let draft = &fields.geometry;
        let shown = |length| draft_length(draft, length).format(fields.unit, separator(t));
        Self {
            csrf: String::new(),
            row_version: Some(stored.row_version),
            kind: kind_code(stored.kind).to_owned(),
            name: fields.name.clone().unwrap_or_default(),
            description: fields.description.clone().unwrap_or_default(),
            unit: fields.unit.code().to_owned(),
            typed_in: fields.unit.code().to_owned(),
            page_size: size_code(draft.page_width, draft.page_height),
            page_width: shown(SheetLength::PageWidth),
            page_height: shown(SheetLength::PageHeight),
            label_width: shown(SheetLength::LabelWidth),
            label_height: shown(SheetLength::LabelHeight),
            columns: draft.columns.to_string(),
            rows: draft.rows.to_string(),
            top_padding: shown(SheetLength::TopPadding),
            left_padding: shown(SheetLength::LeftPadding),
            top_margin: shown(SheetLength::TopMargin),
            left_margin: shown(SheetLength::LeftMargin),
            column_gap: shown(SheetLength::ColumnGap),
            row_gap: shown(SheetLength::RowGap),
            adjustment: fields
                .adjustment
                .map(|id| id.0.to_string())
                .unwrap_or_default(),
            preview_adjustment: None,
            action: None,
        }
    }

    /// The form written again in its display unit, once every length reads: a preview after
    /// a change of unit shows the values converted (item 23). A form that does not read
    /// stays as typed.
    fn converted(&self, t: &I18n) -> Self {
        let Some(Ok(fields)) = self.fields() else {
            return self.clone();
        };
        let draft = &fields.geometry;
        let shown = |length| draft_length(draft, length).format(fields.unit, separator(t));
        Self {
            typed_in: fields.unit.code().to_owned(),
            page_width: shown(SheetLength::PageWidth),
            page_height: shown(SheetLength::PageHeight),
            label_width: shown(SheetLength::LabelWidth),
            label_height: shown(SheetLength::LabelHeight),
            top_padding: shown(SheetLength::TopPadding),
            left_padding: shown(SheetLength::LeftPadding),
            top_margin: shown(SheetLength::TopMargin),
            left_margin: shown(SheetLength::LeftMargin),
            column_gap: shown(SheetLength::ColumnGap),
            row_gap: shown(SheetLength::RowGap),
            ..self.clone()
        }
    }

    fn typed(&self, field: &str) -> &str {
        match field {
            "page_width" => &self.page_width,
            "page_height" => &self.page_height,
            "label_width" => &self.label_width,
            "label_height" => &self.label_height,
            "columns" => &self.columns,
            "rows" => &self.rows,
            "top_padding" => &self.top_padding,
            "left_padding" => &self.left_padding,
            "top_margin" => &self.top_margin,
            "left_margin" => &self.left_margin,
            "column_gap" => &self.column_gap,
            "row_gap" => &self.row_gap,
            _ => "",
        }
    }

    /// The display unit and the unit the lengths were typed in (item 9); `None` for a unit
    /// no page sends.
    fn units(&self) -> Option<(LengthUnit, LengthUnit)> {
        let unit = LengthUnit::from_code(&self.unit)?;
        let typed_in = if self.typed_in.is_empty() {
            unit
        } else {
            LengthUnit::from_code(&self.typed_in)?
        };
        Some((unit, typed_in))
    }

    /// The default adjustment chosen, `None` for none.
    ///
    /// # Errors
    ///
    /// A value no page sends.
    fn adjustment(&self) -> Result<Option<AdjustmentId>, std::num::ParseIntError> {
        if self.adjustment.is_empty() {
            return Ok(None);
        }
        self.adjustment.parse().map(|id| Some(AdjustmentId(id)))
    }

    /// The fields the form describes, or the fields that are not numbers. A chosen page
    /// size fills the page's width and height (item 14), and an empty length is zero.
    fn fields(&self) -> Option<Read> {
        let (unit, typed_in) = self.units()?;
        let adjustment = self.adjustment().ok()?;
        let preset = match self.page_size.as_str() {
            "" | "other" => None,
            code => Some(page_size(code)?),
        };
        let mut bad = Vec::new();
        let mut length = |field: &'static str| {
            let text = self.typed(field).trim();
            if text.is_empty() {
                return Length::ZERO;
            }
            Length::parse(text, typed_in).unwrap_or_else(|_| {
                bad.push(field);
                Length::ZERO
            })
        };
        let mut geometry = SheetDraft {
            page_width: length("page_width"),
            page_height: length("page_height"),
            label_width: length("label_width"),
            label_height: length("label_height"),
            top_margin: length("top_margin"),
            left_margin: length("left_margin"),
            top_padding: length("top_padding"),
            left_padding: length("left_padding"),
            columns: 0,
            rows: 0,
            column_gap: length("column_gap"),
            row_gap: length("row_gap"),
        };
        if let Some((width, height)) = preset {
            geometry.page_width = width;
            geometry.page_height = height;
            bad.retain(|field| *field != "page_width" && *field != "page_height");
        }
        // A count that is not a whole number up to 255 is refused here; the domain refuses
        // the rest (item 12).
        for (field, count) in [
            ("columns", &mut geometry.columns),
            ("rows", &mut geometry.rows),
        ] {
            match self.typed(field).trim().parse() {
                Ok(parsed) => *count = parsed,
                Err(_) => bad.push(field),
            }
        }
        let fields = SheetFields {
            name: Some(self.name.clone()),
            description: Some(self.description.clone()),
            unit,
            geometry,
            adjustment,
        };
        Some(if bad.is_empty() { Ok(fields) } else { Err(bad) })
    }
}

/// What a refusal marks on the form.
#[derive(Debug, Default)]
struct Marks {
    fields: Vec<(&'static str, String)>,
    notice: Option<String>,
}

impl Marks {
    fn invalid(t: &I18n) -> Self {
        Self {
            notice: Some(t.get("print-settings-error-invalid")),
            ..Self::default()
        }
    }

    fn not_numbers(t: &I18n, fields: Vec<&'static str>) -> Self {
        let text = |field: &str| {
            if field == "columns" || field == "rows" {
                t.get("print-sheet-error-count")
            } else {
                t.get("print-settings-error-number")
            }
        };
        Self {
            fields: fields
                .into_iter()
                .map(|field| (field, text(field)))
                .collect(),
            ..Self::invalid(t)
        }
    }

    fn of_problems(t: &I18n, unit: LengthUnit, problems: &[FieldProblem]) -> Self {
        let mut marks = Self::invalid(t);
        for problem in problems {
            let text = t.get(problem.message_key());
            let field = match problem {
                FieldProblem::NameMissing | FieldProblem::NameTooLong => "name",
                FieldProblem::DescriptionTooLong => "description",
                FieldProblem::Geometry(
                    SheetRefusal::Zero(length)
                    | SheetRefusal::TooLong(length)
                    | SheetRefusal::Negative(length),
                ) => field_of(*length),
                FieldProblem::Geometry(SheetRefusal::BadCount(axis)) => match axis {
                    Axis::Across => "columns",
                    Axis::Down => "rows",
                },
                FieldProblem::Geometry(SheetRefusal::StartsOffPage { axis, overflow }) => {
                    let text = t.get_texts(
                        problem.message_key(),
                        &[
                            ("axis", axis_code(*axis)),
                            (
                                "overflow",
                                &format!("{} {}", overflow.format(unit, separator(t)), unit.code()),
                            ),
                        ],
                    );
                    let field = match axis {
                        Axis::Across => "columns",
                        Axis::Down => "rows",
                    };
                    marks.fields.push((field, text));
                    continue;
                }
                FieldProblem::Geometry(SheetRefusal::PaddingTooLarge(axis)) => match axis {
                    Axis::Across => "left_padding",
                    Axis::Down => "top_padding",
                },
                // An adjustment's or a design's problems never come from this form.
                FieldProblem::TrayTooLong
                | FieldProblem::Adjustment(_)
                | FieldProblem::Design(_)
                | FieldProblem::Card(_) => {
                    marks.notice = Some(text);
                    continue;
                }
            };
            marks.fields.push((field, text));
        }
        marks
    }

    fn of_refusal(t: &I18n, unit: LengthUnit, refusal: &PrintSettingsRefusal) -> Self {
        let text = t.get(refusal.message_key());
        match refusal {
            PrintSettingsRefusal::Invalid(problems) => Self::of_problems(t, unit, problems),
            PrintSettingsRefusal::NameTaken => Self {
                fields: vec![("name", text)],
                ..Self::invalid(t)
            },
            PrintSettingsRefusal::UnknownAdjustment(_)
            | PrintSettingsRefusal::RetiredAdjustment(_) => Self {
                fields: vec![("adjustment", text)],
                ..Self::invalid(t)
            },
            PrintSettingsRefusal::SheetInUse { designs } => Self {
                notice: Some(t.get_numbers(
                    refusal.message_key(),
                    &[("designs", u64::try_from(*designs).unwrap_or(u64::MAX))],
                )),
                ..Self::default()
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
}

/// Everything the form shows besides what was posted.
struct Context<'a> {
    action: String,
    stored: Option<&'a StoredSheet>,
    adjustments: &'a [StoredAdjustment],
    marks: Marks,
    confirm_delete: bool,
}

/// The adjustments a select offers: in use ones, and `current` even when retired.
fn adjustment_choices(
    t: &I18n,
    adjustments: &[StoredAdjustment],
    current: Option<AdjustmentId>,
    chosen: Option<AdjustmentId>,
) -> Vec<PrintChoice> {
    let none = PrintChoice {
        value: String::new(),
        label: t.get("print-sheets-adjustment-none"),
        selected: chosen.is_none(),
    };
    std::iter::once(none)
        .chain(
            adjustments
                .iter()
                .filter(|each| each.state == RowState::InUse || Some(each.id) == current)
                .map(|each| PrintChoice {
                    value: each.id.0.to_string(),
                    label: if each.state == RowState::Retired {
                        format!("{} ({})", each.fields.name, t.get("print-settings-retired"))
                    } else {
                        each.fields.name.clone()
                    },
                    selected: Some(each.id) == chosen,
                }),
        )
        .collect()
}

/// The preview of the posted fields, its warnings, and the adjustment it applied.
fn preview(
    t: &I18n,
    fields: Option<&SheetFields>,
    adjustments: &[StoredAdjustment],
    chosen: Option<AdjustmentId>,
) -> (Option<String>, Vec<String>) {
    let Some(fields) = fields else {
        return (None, Vec::new());
    };
    let Ok(sheet) = Sheet::new(fields.geometry) else {
        return (None, Vec::new());
    };
    let adjustment = chosen
        .and_then(|id| adjustments.iter().find(|each| each.id == id))
        .and_then(|each| each.fields.adjustment().ok())
        .unwrap_or(Adjustment::NONE);
    let label = t.get_numbers(
        "print-sheets-preview-label",
        &[
            ("positions", u64::from(sheet.positions())),
            ("columns", u64::from(fields.geometry.columns)),
            ("rows", u64::from(fields.geometry.rows)),
        ],
    );
    let warnings = [Axis::Across, Axis::Down]
        .into_iter()
        .filter_map(|axis| {
            let overflow = sheet.overflow(axis)?;
            Some(t.get_texts(
                "print-sheet-overflow",
                &[
                    ("axis", axis_code(axis)),
                    (
                        "overflow",
                        &format!(
                            "{} {}",
                            overflow.format(fields.unit, separator(t)),
                            fields.unit.code()
                        ),
                    ),
                ],
            ))
        })
        .collect();
    (Some(sheet_svg(&sheet, &adjustment, &label)), warnings)
}

/// The form, filled with what was posted or stored, and its preview.
fn form(t: &I18n, posted: &Posted, context: Context<'_>) -> SheetForm {
    let unit = posted
        .units()
        .map_or(LengthUnit::Millimetre, |(unit, _)| unit);
    let typed_in = posted.units().map_or(unit, |(_, typed_in)| typed_in);
    let read = posted.fields().and_then(Result::ok);
    let default = posted.adjustment().ok().flatten();
    let preview_choice = match posted.preview_adjustment.as_deref() {
        None => default,
        Some("") => None,
        Some(id) => id.parse().ok().map(AdjustmentId),
    };
    let (svg, warnings) = preview(t, read.as_ref(), context.adjustments, preview_choice);
    let stored = context.stored;
    let current = stored.and_then(|sheet| sheet.fields.adjustment);
    let kind = kind_from(&posted.kind).unwrap_or(SheetKind::Labels);
    let marks = context.marks;
    SheetForm {
        action: context.action,
        row_version: posted.row_version,
        kinds: stored.is_none().then(|| {
            [SheetKind::Labels, SheetKind::Cards]
                .into_iter()
                .map(|each| PrintChoice {
                    value: kind_code(each).to_owned(),
                    label: kind_label(t, each),
                    selected: each == kind,
                })
                .collect()
        }),
        kind: kind_label(t, kind),
        name: posted.name.clone(),
        factory_name: stored
            .and_then(|sheet| sheet.factory)
            .map(|factory| t.get(factory.name_key())),
        name_error: marks.of("name"),
        description: posted.description.clone(),
        description_error: marks.of("description"),
        units: unit_choices(t, unit),
        typed_in: typed_in.code(),
        page_sizes: page_size_choices(
            t,
            if posted.page_size.is_empty() {
                "other"
            } else {
                &posted.page_size
            },
        ),
        groups: GROUPS
            .into_iter()
            .map(|(legend, names)| LengthGroup {
                legend: t.get(legend),
                inputs: names
                    .iter()
                    .map(|name| LengthInput {
                        name,
                        label: t.get(&format!("print-sheets-{name}")),
                        hint: if HINTED.contains(name) {
                            t.get(&format!("print-sheets-{name}-hint"))
                        } else {
                            String::new()
                        },
                        value: posted.typed(name).to_owned(),
                        error: marks.of(name),
                        inputmode: if length_of(name).is_some() {
                            "decimal"
                        } else {
                            "numeric"
                        },
                    })
                    .collect(),
            })
            .collect(),
        adjustments: adjustment_choices(t, context.adjustments, current, default),
        adjustment_error: marks.of("adjustment"),
        preview_adjustments: adjustment_choices(
            t,
            context.adjustments,
            preview_choice,
            preview_choice,
        ),
        preview: svg,
        warnings,
        retired: stored.map(|sheet| sheet.state == RowState::Retired),
        uses: stored.map(|sheet| uses_text(t, sheet.uses)),
        confirm_delete: context.confirm_delete,
    }
}

/// The page of one sheet; 422 when it shows a refusal.
fn sheet_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    notices: Vec<Notice>,
    form: SheetForm,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPrintSheet {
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

/// The adjustments, or the answer that ends the request.
async fn adjustments(
    settings: Arc<dyn PrintSettings>,
) -> Result<Vec<StoredAdjustment>, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.adjustments()).await {
        Ok(Ok(adjustments)) => Ok(adjustments),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The stored sheet, or the answer that ends the request.
async fn read(settings: Arc<dyn PrintSettings>, id: SheetId) -> Result<StoredSheet, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.sheet(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// A new sheet's form starts as the factory label sheet does, so the preview has something
/// to draw (item 13).
fn blank() -> Posted {
    Posted {
        kind: "labels".to_owned(),
        unit: "mm".to_owned(),
        typed_in: "mm".to_owned(),
        page_size: "a4".to_owned(),
        page_width: "210".to_owned(),
        page_height: "297".to_owned(),
        label_width: "38.1".to_owned(),
        label_height: "21.2".to_owned(),
        columns: "5".to_owned(),
        rows: "13".to_owned(),
        top_padding: "0".to_owned(),
        left_padding: "0".to_owned(),
        top_margin: "10.7".to_owned(),
        left_margin: "4.7".to_owned(),
        column_gap: "2.5".to_owned(),
        row_gap: "0".to_owned(),
        ..Posted::default()
    }
}

/// `GET /equipe/etiquetas/folhas/nova` (item 22).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let adjustments = match adjustments(settings).await {
        Ok(adjustments) => adjustments,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut posted = blank();
    if t.get("money-decimal-separator") == "," {
        for field in [
            &mut posted.label_width,
            &mut posted.label_height,
            &mut posted.top_margin,
            &mut posted.left_margin,
            &mut posted.column_gap,
        ] {
            *field = field.replace('.', ",");
        }
    }
    let form = form(
        t,
        &posted,
        Context {
            action: format!("{LIST}/nova"),
            stored: None,
            adjustments: &adjustments,
            marks: Marks::default(),
            confirm_delete: false,
        },
    );
    sheet_page(t, &session, t.get("print-sheets-new"), Vec::new(), form)
}

/// Query string of one sheet's page: set after a save.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    salvo: Option<String>,
}

/// `GET /equipe/etiquetas/folhas/{id}` (items 22 and 23).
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
    let id = SheetId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let adjustments = match adjustments(settings).await {
        Ok(adjustments) => adjustments,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("print-settings-saved"))])
        .unwrap_or_default();
    let posted = Posted::of(t, &stored);
    let form = form(
        t,
        &posted,
        Context {
            action: page_of(id),
            stored: Some(&stored),
            adjustments: &adjustments,
            marks: Marks::default(),
            confirm_delete: false,
        },
    );
    sheet_page(t, &session, shown_name(t, &stored), notices, form)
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
    stored: Option<&'a StoredSheet>,
    adjustments: &'a [StoredAdjustment],
}

impl Request<'_> {
    /// The form with `posted`, marked as `marks` says; 422 when it carries a refusal.
    fn page(&self, posted: &Posted, marks: Marks, confirm_delete: bool) -> Response {
        let notices = marks.notice.clone().map(refused).into_iter().collect();
        let form = form(
            self.t,
            posted,
            Context {
                action: self.action.clone(),
                stored: self.stored,
                adjustments: self.adjustments,
                marks,
                confirm_delete,
            },
        );
        sheet_page(self.t, self.session, self.title.clone(), notices, form)
    }

    /// The fields to save, checked before the writer, or the page that refuses them;
    /// `None` for a form no page sends.
    fn checked(&self, posted: &Posted) -> Option<Result<SheetFields, Response>> {
        let factory = self.stored.is_some_and(|sheet| sheet.factory.is_some());
        let unit = posted.units()?.0;
        Some(match posted.fields()? {
            Err(bad) => Err(self.page(posted, Marks::not_numbers(self.t, bad), false)),
            Ok(fields) => match fields.checked(factory) {
                Ok((fields, _)) => Ok(fields),
                Err(refusal) => {
                    Err(self.page(posted, Marks::of_refusal(self.t, unit, &refusal), false))
                }
            },
        })
    }

    /// The answer to the writer's answer.
    fn answered(
        &self,
        posted: &Posted,
        done: Result<PrintSettingsOutput, PrintSettingsRefusal>,
    ) -> Response {
        match done {
            Ok(PrintSettingsOutput::SheetSaved { id, .. }) => {
                Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
            }
            Ok(PrintSettingsOutput::SheetDeleted(_)) => {
                let query = serde_urlencoded::to_string([("apagado", self.title.as_str())])
                    .unwrap_or_default();
                Redirect::to(&format!("{LIST}?{query}")).into_response()
            }
            Err(refusal) => {
                let unit = posted
                    .units()
                    .map_or(LengthUnit::Millimetre, |(unit, _)| unit);
                self.page(posted, Marks::of_refusal(self.t, unit, &refusal), false)
            }
            // The sheet commands never answer for an adjustment.
            Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

/// `POST /equipe/etiquetas/folhas/nova`: adds a sheet, or draws the preview again
/// (items 10 and 23).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let adjustments = match adjustments(Arc::clone(&settings)).await {
        Ok(adjustments) => adjustments,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: t.get("print-sheets-new"),
        action: format!("{LIST}/nova"),
        stored: None,
        adjustments: &adjustments,
    };
    let Some(kind) = kind_from(&posted.kind) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match posted.action.as_deref() {
        Some("preview") if posted.units().is_some() => {
            return request.page(&posted.converted(t), Marks::default(), false);
        }
        None | Some("save") => {}
        Some(_) => return StatusCode::BAD_REQUEST.into_response(),
    }
    let fields = match request.checked(&posted) {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Err(page)) => return page,
        Some(Ok(fields)) => fields,
    };
    match submit(
        &session,
        settings,
        PrintSettingsCommand::AddSheet { kind, fields },
    )
    .await
    {
        Ok(done) => request.answered(&posted, done),
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/folhas/{id}`: saves, draws the preview again, retires, brings
/// back or deletes (items 18, 19, 22 and 23).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = SheetId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let adjustments = match adjustments(Arc::clone(&settings)).await {
        Ok(adjustments) => adjustments,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let request = Request {
        t,
        session: &session,
        title: shown_name(t, &stored),
        action: page_of(id),
        stored: Some(&stored),
        adjustments: &adjustments,
    };
    // The kind is fixed once added (item 10).
    let posted = Posted {
        kind: kind_code(stored.kind).to_owned(),
        ..posted
    };
    let command = match posted.action.as_deref().unwrap_or("save") {
        "save" => match request.checked(&posted) {
            None => return StatusCode::BAD_REQUEST.into_response(),
            Some(Err(page)) => return page,
            Some(Ok(fields)) => PrintSettingsCommand::EditSheet {
                id,
                row_version,
                fields,
            },
        },
        "preview" if posted.units().is_some() => {
            return request.page(&posted.converted(t), Marks::default(), false);
        }
        "retire" | "restore" => PrintSettingsCommand::SetSheetState {
            id,
            row_version,
            state: if posted.action.as_deref() == Some("retire") {
                RowState::Retired
            } else {
                RowState::InUse
            },
        },
        // The first click only asks for the second (item 22).
        "delete" => return request.page(&Posted::of(t, &stored), Marks::default(), true),
        "delete-confirmed" => PrintSettingsCommand::DeleteSheet { id, row_version },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let shown = if matches!(command, PrintSettingsCommand::EditSheet { .. }) {
        posted
    } else {
        // A refused state change or delete shows the stored row, not what was posted.
        Posted::of(t, &stored)
    };
    match submit(&session, settings, command).await {
        Ok(done) => request.answered(&shown, done),
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn um(micrometres: i64) -> Length {
        Length::from_micrometres(micrometres)
    }

    #[test]
    fn page_sizes_fill_the_page_and_are_found_again() {
        assert_eq!(page_size("a4"), Some((um(210_000), um(297_000))));
        assert_eq!(
            page_size("letter-sideways"),
            Some((um(279_400), um(215_900)))
        );
        assert_eq!(page_size("a3"), None);
        assert_eq!(size_code(um(297_000), um(210_000)), "a4-sideways");
        assert_eq!(size_code(um(85_600), um(54_000)), "other");
    }

    #[test]
    fn a_chosen_page_size_wins_over_typed_sizes() {
        let posted = Posted {
            page_size: "a5".to_owned(),
            page_width: "nove".to_owned(),
            ..blank()
        };
        let Some(Ok(fields)) = posted.fields() else {
            panic!("expected fields")
        };
        assert_eq!(fields.geometry.page_width, um(148_000));
        assert_eq!(fields.geometry.label_width, um(38_100));
        assert_eq!(fields.geometry.columns, 5);
    }

    #[test]
    fn lengths_and_counts_that_are_not_numbers_are_named() {
        let posted = Posted {
            page_size: "other".to_owned(),
            page_width: "nove".to_owned(),
            columns: "-1".to_owned(),
            ..blank()
        };
        assert_eq!(posted.fields(), Some(Err(vec!["page_width", "columns"])));
        let unknown = Posted {
            page_size: "a3".to_owned(),
            ..blank()
        };
        assert_eq!(unknown.fields(), None);
        let adjustment = Posted {
            adjustment: "laser".to_owned(),
            ..blank()
        };
        assert_eq!(adjustment.fields(), None);
    }

    #[test]
    fn lengths_typed_in_another_unit_keep_their_size() {
        let posted = Posted {
            unit: "in".to_owned(),
            typed_in: "mm".to_owned(),
            ..blank()
        };
        let Some(Ok(fields)) = posted.fields() else {
            panic!("expected fields")
        };
        assert_eq!(fields.unit, LengthUnit::Inch);
        assert_eq!(fields.geometry.top_margin, um(10_700));
    }
}
