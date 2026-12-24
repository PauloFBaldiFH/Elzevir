// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of printer adjustments, the second tab of labels and cards
//! (docs/specs/catalog/labels.md, items 15 to 25).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::print_settings::{
    AdjustmentFields, AdjustmentId, FieldProblem, PrintSettings, PrintSettingsCommand,
    PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState, StoredAdjustment,
};
use elzevir_app::staff::Permission;
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{AdjustmentLength, AdjustmentRefusal};
use elzevir_web_templates::{
    AdjustmentForm, AdjustmentRow, I18n, LengthInput, Notice, PrintChoice, PrintTab,
    StaffPrintAdjustment, StaffPrintAdjustments,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of printer adjustments.
const LIST: &str = "/equipe/etiquetas/ajustes";

/// The pages of labels and cards (item 22).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/etiquetas", get(home))
        .route(LIST, get(list))
        .route("/equipe/etiquetas/ajustes/nova", get(new).post(add))
        .route("/equipe/etiquetas/ajustes/{id}", get(show).post(change))
        .merge(crate::print_sheets::routes())
        .merge(crate::label_designs::routes())
        .merge(crate::card_designs::routes())
        .merge(crate::print_images::routes())
        .merge(crate::label_batches::routes())
        .merge(crate::card_batches::routes())
}

/// Whether the operator may keep sheets and adjustments (item 25).
pub(crate) fn keeps_settings(state: &AppState, session: &ActiveSession) -> bool {
    state.print_settings.is_some() && session.identity.can(Permission::LabelsAndCards)
}

/// Whether the operator may open labels and cards, for the drawer: the settings, or the
/// batches with cataloguing alone (labels.md, item 58).
pub(crate) fn keeps_print_settings(state: &AppState, session: &ActiveSession) -> bool {
    keeps_settings(state, session)
        || crate::label_batches::keeps_batches(state, session)
        || crate::card_batches::keeps_card_batches(state, session)
}

/// The signed-in operator with the permission and the store, or the answer that ends the
/// request (item 25).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn PrintSettings>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(settings) = state.print_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::LabelsAndCards) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::LabelsAndCards,
        ])));
    }
    Ok((session, settings))
}

/// The tabs of the labels and cards pages the operator may open, `current` marked: the
/// Batches tab needs cataloguing, the others the Labels and cards permission (item 58).
pub(crate) fn tabs(t: &I18n, session: &ActiveSession, current: &str) -> Vec<PrintTab> {
    let batches = session.identity.can(Permission::Cataloguing);
    let settings = session.identity.can(Permission::LabelsAndCards);
    let cards = crate::patrons::sees_patrons(session);
    [
        (crate::label_batches::LIST, "label-batches-title", batches),
        (crate::spine_labels::LIST, "spine-labels-title", batches),
        (crate::card_batches::LIST, "card-batches-title", cards),
        (crate::label_designs::LIST, "label-designs-title", settings),
        (crate::print_images::LIST, "library-images-title", settings),
        (crate::print_sheets::LIST, "print-sheets-title", settings),
        (LIST, "print-adjustments-title", settings),
    ]
    .into_iter()
    .filter(|(_, _, shown)| *shown)
    .map(|(url, key, _)| PrintTab {
        url,
        label: t.get(key),
        current: url == current,
    })
    .collect()
}

/// The decimal separator of the page's language.
pub(crate) fn separator(t: &I18n) -> char {
    if t.get("money-decimal-separator") == "," {
        ','
    } else {
        '.'
    }
}

/// The display units, `chosen` selected (item 9).
pub(crate) fn unit_choices(t: &I18n, chosen: LengthUnit) -> Vec<PrintChoice> {
    LengthUnit::ALL
        .into_iter()
        .map(|unit| PrintChoice {
            value: unit.code().to_owned(),
            label: t.get(&format!("print-unit-{}", unit.code())),
            selected: unit == chosen,
        })
        .collect()
}

/// `GET /equipe/etiquetas`: the first tab the operator may open, the batches from part c
/// on (item 58), then the card batches (patron-cards.md, item 37), else the label designs
/// (item 48).
async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(session) = current_session(&state, &headers)
        && crate::label_batches::keeps_batches(&state, &session)
    {
        return Redirect::to(crate::label_batches::LIST).into_response();
    }
    if let Some(session) = current_session(&state, &headers)
        && crate::card_batches::keeps_card_batches(&state, &session)
    {
        return Redirect::to(crate::card_batches::LIST).into_response();
    }
    match open(&state, &headers) {
        Ok(_) => Redirect::to(crate::label_designs::LIST).into_response(),
        Err(response) => *response,
    }
}

/// Each length of an adjustment: field name, which length, label and hint keys.
const LENGTHS: [(&str, AdjustmentLength); 4] = [
    ("offset_across", AdjustmentLength::OffsetAcross),
    ("offset_down", AdjustmentLength::OffsetDown),
    ("creep_across", AdjustmentLength::CreepAcross),
    ("creep_down", AdjustmentLength::CreepDown),
];

/// A length of the stored fields.
const fn stored_length(fields: &AdjustmentFields, which: AdjustmentLength) -> Length {
    match which {
        AdjustmentLength::OffsetAcross => fields.offset_across,
        AdjustmentLength::OffsetDown => fields.offset_down,
        AdjustmentLength::CreepAcross => fields.creep_across,
        AdjustmentLength::CreepDown => fields.creep_down,
    }
}

/// The four lengths in the adjustment's unit, as the list shows them (item 22).
fn summary(t: &I18n, fields: &AdjustmentFields) -> String {
    let shown = |which| stored_length(fields, which).format(fields.unit, separator(t));
    t.get_texts(
        "print-adjustments-summary",
        &[
            ("across", &shown(AdjustmentLength::OffsetAcross)),
            ("down", &shown(AdjustmentLength::OffsetDown)),
            ("creep_across", &shown(AdjustmentLength::CreepAcross)),
            ("creep_down", &shown(AdjustmentLength::CreepDown)),
            ("unit", fields.unit.code()),
        ],
    )
}

fn page_of(id: AdjustmentId) -> String {
    format!("{LIST}/{}", id.0)
}

fn sheets_text(t: &I18n, sheets: u32) -> String {
    t.get_numbers(
        "print-adjustments-used-by",
        &[("sheets", u64::from(sheets))],
    )
}

/// Query string of the list: the name of the adjustment just deleted.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    apagado: Option<String>,
}

/// `GET /equipe/etiquetas/ajustes` (item 22).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || settings.adjustments()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows = stored
        .iter()
        .map(|adjustment| AdjustmentRow {
            url: page_of(adjustment.id),
            name: adjustment.fields.name.clone(),
            tray: adjustment.fields.tray.clone(),
            summary: summary(t, &adjustment.fields),
            retired: adjustment.state == RowState::Retired,
            uses: adjustment.sheets.to_string(),
        })
        .collect();
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("print-settings-deleted", "name", &name))])
        .unwrap_or_default();
    render(&StaffPrintAdjustments {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        rows,
    })
}

/// The form as posted (item 24).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Posted {
    csrf: String,
    #[serde(default)]
    row_version: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tray: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    typed_in: String,
    #[serde(default)]
    offset_across: String,
    #[serde(default)]
    offset_down: String,
    #[serde(default)]
    creep_across: String,
    #[serde(default)]
    creep_down: String,
    #[serde(default)]
    action: Option<String>,
}

impl Posted {
    /// The fields of a stored adjustment, written in its unit.
    fn of(t: &I18n, stored: &StoredAdjustment) -> Self {
        let fields = &stored.fields;
        let shown = |which| stored_length(fields, which).format(fields.unit, separator(t));
        Self {
            csrf: String::new(),
            row_version: Some(stored.row_version),
            name: fields.name.clone(),
            tray: fields.tray.clone().unwrap_or_default(),
            unit: fields.unit.code().to_owned(),
            typed_in: fields.unit.code().to_owned(),
            offset_across: shown(AdjustmentLength::OffsetAcross),
            offset_down: shown(AdjustmentLength::OffsetDown),
            creep_across: shown(AdjustmentLength::CreepAcross),
            creep_down: shown(AdjustmentLength::CreepDown),
            action: None,
        }
    }

    fn typed(&self, which: AdjustmentLength) -> &str {
        match which {
            AdjustmentLength::OffsetAcross => &self.offset_across,
            AdjustmentLength::OffsetDown => &self.offset_down,
            AdjustmentLength::CreepAcross => &self.creep_across,
            AdjustmentLength::CreepDown => &self.creep_down,
        }
    }

    /// The display unit chosen, and the unit the lengths were typed in, which differ when
    /// the unit was changed without script (item 9); `None` for a unit no page sends.
    fn units(&self) -> Option<(LengthUnit, LengthUnit)> {
        let unit = LengthUnit::from_code(&self.unit)?;
        let typed_in = if self.typed_in.is_empty() {
            unit
        } else {
            LengthUnit::from_code(&self.typed_in)?
        };
        Some((unit, typed_in))
    }

    /// The fields the form describes, or the lengths that are not numbers. An empty length
    /// is zero, as in Koha's default profile (item 17).
    fn fields(&self) -> Option<Result<AdjustmentFields, Vec<AdjustmentLength>>> {
        let (unit, typed_in) = self.units()?;
        let mut bad = Vec::new();
        let mut read = |which| {
            let text = self.typed(which).trim();
            if text.is_empty() {
                return Length::ZERO;
            }
            Length::parse(text, typed_in).unwrap_or_else(|_| {
                bad.push(which);
                Length::ZERO
            })
        };
        let fields = AdjustmentFields {
            name: self.name.clone(),
            tray: Some(self.tray.clone()),
            unit,
            offset_across: read(AdjustmentLength::OffsetAcross),
            offset_down: read(AdjustmentLength::OffsetDown),
            creep_across: read(AdjustmentLength::CreepAcross),
            creep_down: read(AdjustmentLength::CreepDown),
        };
        Some(if bad.is_empty() { Ok(fields) } else { Err(bad) })
    }
}

/// What a refusal marks on the form: field errors, and a notice for the page.
#[derive(Debug, Default)]
struct Marks {
    name: Option<String>,
    tray: Option<String>,
    lengths: Vec<(AdjustmentLength, String)>,
    notice: Option<String>,
}

impl Marks {
    fn of_problems(t: &I18n, problems: &[FieldProblem]) -> Self {
        let mut marks = Self {
            notice: Some(t.get("print-settings-error-invalid")),
            ..Self::default()
        };
        for problem in problems {
            let text = t.get(problem.message_key());
            match problem {
                FieldProblem::NameMissing | FieldProblem::NameTooLong => marks.name = Some(text),
                FieldProblem::TrayTooLong => marks.tray = Some(text),
                FieldProblem::Adjustment(AdjustmentRefusal(which)) => {
                    marks.lengths.push((*which, text));
                }
                // A sheet's or a design's problems never come from this form.
                FieldProblem::DescriptionTooLong
                | FieldProblem::Geometry(_)
                | FieldProblem::Design(_)
                | FieldProblem::Card(_) => {
                    marks.notice = Some(text);
                }
            }
        }
        marks
    }

    fn of_refusal(t: &I18n, refusal: &PrintSettingsRefusal) -> Self {
        match refusal {
            PrintSettingsRefusal::Invalid(problems) => Self::of_problems(t, problems),
            PrintSettingsRefusal::NameTaken => Self {
                name: Some(t.get(refusal.message_key())),
                notice: Some(t.get("print-settings-error-invalid")),
                ..Self::default()
            },
            PrintSettingsRefusal::AdjustmentInUse { sheets } => Self {
                notice: Some(t.get_numbers(
                    refusal.message_key(),
                    &[("sheets", u64::try_from(*sheets).unwrap_or(u64::MAX))],
                )),
                ..Self::default()
            },
            _ => Self {
                notice: Some(t.get(refusal.message_key())),
                ..Self::default()
            },
        }
    }
}

/// The form, filled with what was posted or stored.
fn form(
    t: &I18n,
    action: String,
    posted: &Posted,
    stored: Option<&StoredAdjustment>,
    marks: Marks,
    confirm_delete: bool,
) -> AdjustmentForm {
    let unit = posted
        .units()
        .map_or(LengthUnit::Millimetre, |(unit, _)| unit);
    let typed_in = posted.units().map_or(unit, |(_, typed_in)| typed_in);
    AdjustmentForm {
        action,
        row_version: posted.row_version,
        name: posted.name.clone(),
        name_error: marks.name,
        tray: posted.tray.clone(),
        tray_error: marks.tray,
        units: unit_choices(t, unit),
        typed_in: typed_in.code(),
        lengths: LENGTHS
            .into_iter()
            .map(|(name, which)| LengthInput {
                name,
                label: t.get(&format!("print-adjustments-{name}")),
                hint: t.get(&format!("print-adjustments-{name}-hint")),
                value: posted.typed(which).to_owned(),
                error: marks
                    .lengths
                    .iter()
                    .find(|(marked, _)| *marked == which)
                    .map(|(_, text)| text.clone()),
                inputmode: "decimal",
            })
            .collect(),
        retired: stored.map(|stored| stored.state == RowState::Retired),
        uses: stored.map(|stored| sheets_text(t, stored.sheets)),
        confirm_delete,
    }
}

/// The page of one adjustment; 422 when it shows a refusal.
fn adjustment_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    notices: Vec<Notice>,
    form: AdjustmentForm,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPrintAdjustment {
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

/// `GET /equipe/etiquetas/ajustes/nova` (item 22).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let posted = Posted {
        unit: LengthUnit::Millimetre.code().to_owned(),
        ..Posted::default()
    };
    let form = form(
        t,
        format!("{LIST}/nova"),
        &posted,
        None,
        Marks::default(),
        false,
    );
    adjustment_page(
        t,
        &session,
        t.get("print-adjustments-new"),
        Vec::new(),
        form,
    )
}

/// The stored adjustment, or the answer that ends the request.
async fn read(
    settings: Arc<dyn PrintSettings>,
    id: AdjustmentId,
) -> Result<StoredAdjustment, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.adjustment(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Query string of one adjustment's page: set after a save.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    salvo: Option<String>,
}

/// `GET /equipe/etiquetas/ajustes/{id}` (items 22 and 24).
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
    let id = AdjustmentId(id);
    let stored = match read(settings, id).await {
        Ok(stored) => stored,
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
        page_of(id),
        &posted,
        Some(&stored),
        Marks::default(),
        false,
    );
    adjustment_page(t, &session, stored.fields.name.clone(), notices, form)
}

/// Sends `command` as the operator, waiting for the writer.
pub(crate) async fn submit(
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

/// The form again with `posted` and what `marks` says, after a refusal.
fn refused_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    action: String,
    posted: &Posted,
    stored: Option<&StoredAdjustment>,
    marks: Marks,
) -> Response {
    let notices = marks.notice.clone().map(refused).into_iter().collect();
    let form = form(t, action, posted, stored, marks, false);
    adjustment_page(t, session, title, notices, form)
}

/// The command to save the form, or the page that refuses its fields before the writer.
fn save_command(
    t: &I18n,
    posted: &Posted,
    make: impl FnOnce(AdjustmentFields) -> PrintSettingsCommand,
) -> Option<Result<PrintSettingsCommand, Marks>> {
    let fields = match posted.fields()? {
        Ok(fields) => fields,
        Err(bad) => {
            return Some(Err(Marks {
                lengths: bad
                    .into_iter()
                    .map(|which| (which, t.get("print-settings-error-number")))
                    .collect(),
                notice: Some(t.get("print-settings-error-invalid")),
                ..Marks::default()
            }));
        }
    };
    Some(match fields.checked() {
        Ok(fields) => Ok(make(fields)),
        Err(refusal) => Err(Marks::of_refusal(t, &refusal)),
    })
}

/// `POST /equipe/etiquetas/ajustes/nova` (items 15 and 24).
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
    let t = &state.inner.i18n;
    let title = t.get("print-adjustments-new");
    let action = format!("{LIST}/nova");
    let command = match save_command(t, &posted, PrintSettingsCommand::AddAdjustment) {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Err(marks)) => {
            return refused_page(t, &session, title, action, &posted, None, marks);
        }
        Some(Ok(command)) => command,
    };
    match submit(&session, settings, command).await {
        Ok(Ok(PrintSettingsOutput::AdjustmentSaved { id, .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Err(refusal)) => {
            let marks = Marks::of_refusal(t, &refusal);
            refused_page(t, &session, title, action, &posted, None, marks)
        }
        // A save never answers anything else.
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/ajustes/{id}`: saves, retires, brings back or deletes
/// (items 18, 19 and 22).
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
    let id = AdjustmentId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let title = stored.fields.name.clone();
    let command = match posted.action.as_deref().unwrap_or("save") {
        "save" => {
            let make = |fields| PrintSettingsCommand::EditAdjustment {
                id,
                row_version,
                fields,
            };
            match save_command(t, &posted, make) {
                None => return StatusCode::BAD_REQUEST.into_response(),
                Some(Err(marks)) => {
                    return refused_page(
                        t,
                        &session,
                        title,
                        page_of(id),
                        &posted,
                        Some(&stored),
                        marks,
                    );
                }
                Some(Ok(command)) => command,
            }
        }
        "retire" | "restore" => PrintSettingsCommand::SetAdjustmentState {
            id,
            row_version,
            state: if posted.action.as_deref() == Some("retire") {
                RowState::Retired
            } else {
                RowState::InUse
            },
        },
        "delete" => {
            // The first click only asks for the second (item 22).
            let posted = Posted::of(t, &stored);
            let form = form(
                t,
                page_of(id),
                &posted,
                Some(&stored),
                Marks::default(),
                true,
            );
            return adjustment_page(t, &session, title, Vec::new(), form);
        }
        "delete-confirmed" => PrintSettingsCommand::DeleteAdjustment { id, row_version },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match submit(&session, settings, command).await {
        Ok(Ok(PrintSettingsOutput::AdjustmentSaved { .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Ok(PrintSettingsOutput::AdjustmentDeleted(_))) => {
            let query =
                serde_urlencoded::to_string([("apagado", title.as_str())]).unwrap_or_default();
            Redirect::to(&format!("{LIST}?{query}")).into_response()
        }
        Ok(Err(refusal)) => {
            let marks = Marks::of_refusal(t, &refusal);
            // A refused state change or delete shows the stored row, not what was posted.
            let shown = if posted.action.as_deref() == Some("save") || posted.action.is_none() {
                posted
            } else {
                Posted::of(t, &stored)
            };
            refused_page(
                t,
                &session,
                title,
                page_of(id),
                &shown,
                Some(&stored),
                marks,
            )
        }
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posted(unit: &str, typed_in: &str, across: &str) -> Posted {
        Posted {
            name: "Laser".to_owned(),
            unit: unit.to_owned(),
            typed_in: typed_in.to_owned(),
            offset_across: across.to_owned(),
            ..Posted::default()
        }
    }

    #[test]
    fn lengths_are_read_in_the_unit_they_were_typed_in() {
        let Some(Ok(fields)) = posted("in", "mm", "1,5").fields() else {
            panic!("expected fields")
        };
        assert_eq!(fields.unit, LengthUnit::Inch);
        assert_eq!(fields.offset_across, Length::from_micrometres(1_500));
        assert_eq!(fields.creep_down, Length::ZERO, "an empty length is zero");
        let Some(Ok(fields)) = posted("cm", "", "-0.25").fields() else {
            panic!("expected fields")
        };
        assert_eq!(fields.offset_across, Length::from_micrometres(-2_500));
    }

    #[test]
    fn a_length_that_is_not_a_number_or_an_unknown_unit_is_refused() {
        assert_eq!(
            posted("mm", "mm", "dois").fields(),
            Some(Err(vec![AdjustmentLength::OffsetAcross]))
        );
        assert_eq!(posted("agate", "mm", "1").fields(), None);
        assert_eq!(posted("mm", "furlong", "1").fields(), None);
    }
}
