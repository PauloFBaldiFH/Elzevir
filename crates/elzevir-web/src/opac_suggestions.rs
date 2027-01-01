// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader's purchase suggestions on the OPAC: the list, the form and deleting
//! (docs/specs/acquisitions/suggestions.md, items 5 to 11).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::material::ContentKind;
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::purchase_suggestions::{
    MAX_ISBN_CHARS, MAX_NOTE_CHARS, MAX_QUANTITY, MAX_TEXT_CHARS, MAX_YEAR, NewSuggestion,
    PurchaseSuggestions, ReaderStanding, ReasonList, Suggestion, SuggestionField, SuggestionFields,
    SuggestionForm as ShownFields, SuggestionId, SuggestionRefusal, SuggestionSettings,
    checked_fields, identical,
};
use elzevir_app::suggestion_catalog::{find_duplicate, prefill};
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::suggestion::{LimitRefusal, OwnSuggestion, SuggestionStatus, check_limits};
use elzevir_web_templates::{
    I18n, Notice, OpacSuggestionForm, OpacSuggestions, OwnSuggestionRow, SuggestionChoice,
    SuggestionDuplicate, SuggestionHoldRow, SuggestionInput, SuggestionInputKind,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::icons::content_badge;
use crate::opac_holds::{SuggestedRecord, suggested_record};
use crate::opac_rules::Viewer;
use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::security::{sending, tokens_match};
use crate::session::Live;
use crate::{AppState, render};

/// The signed-in reader who may suggest, with what the pages need.
struct Reader {
    session: Live<PatronIdentity>,
    /// The same reader, for what the OPAC shows them.
    viewer: Viewer,
    port: Arc<dyn PurchaseSuggestions>,
    settings: SuggestionSettings,
    standing: ReaderStanding,
}

/// The reader, or the answer that ends the request: 404 while suggestions are off or for
/// an excluded category, the sign-in page without a session (item 5).
async fn reader(state: &AppState, headers: &HeaderMap) -> Result<Reader, Response> {
    let (Some(port), Some(_), true) = (
        state.suggestions.clone(),
        state.accounts.as_ref(),
        state.takes_suggestions(),
    ) else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Redirect::to("/conta/entrar").into_response());
    };
    let patron = session.identity.id;
    let reading = Arc::clone(&port);
    let standing = match tokio::task::spawn_blocking(move || reading.standing(patron)).await {
        Ok(Ok(Some(standing))) => standing,
        Ok(Ok(None)) => return Err(Redirect::to("/conta/entrar").into_response()),
        Ok(Err(_)) | Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    if !standing.admitted(&state.suggestions_left_out) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let settings = settings(state).await?;
    Ok(Reader {
        viewer: Viewer::of(Some(patron), headers),
        session,
        port,
        settings,
        standing,
    })
}

/// Whether a patron of `standing` may suggest, for the account page's link.
pub(crate) fn offers(state: &AppState, standing: Option<ReaderStanding>) -> bool {
    state.takes_suggestions()
        && standing.is_some_and(|standing| standing.admitted(&state.suggestions_left_out))
}

/// What the library chose for the form, read at each request (item 4a).
pub(crate) async fn settings(state: &AppState) -> Result<SuggestionSettings, Response> {
    match crate::policy_in_force::read_opac(state).await {
        Ok(policy) => Ok(SuggestionSettings::of(&policy)),
        Err(status) => Err(status.into_response()),
    }
}

/// The Fluent key and pill class of a status, in the reader's words (item 15).
const fn status_of(status: SuggestionStatus) -> (&'static str, &'static str) {
    match status {
        SuggestionStatus::Pending => ("suggestion-status-pending", "status-scheduled"),
        SuggestionStatus::Checked => ("suggestion-status-checked", "status-scheduled"),
        SuggestionStatus::Accepted => ("suggestion-status-accepted", "status-published"),
        SuggestionStatus::Rejected => ("suggestion-status-rejected", "status-expired"),
        SuggestionStatus::Ordered => ("suggestion-status-ordered", "status-published"),
        SuggestionStatus::Available => ("suggestion-status-available", "status-published"),
    }
}

/// The CSS class of a status's chip.
/// The name of a suggestion's status.
pub(crate) const fn status_key(status: SuggestionStatus) -> &'static str {
    status_of(status).0
}

pub(crate) const fn status_class(status: SuggestionStatus) -> &'static str {
    status_of(status).1
}

/// What a refusal says to the reader.
pub(crate) fn refusal_text(t: &I18n, refusal: SuggestionRefusal) -> String {
    let key = refusal.message_key();
    match refusal {
        SuggestionRefusal::BadField(field) | SuggestionRefusal::Missing(field) => {
            t.get_with(key, "field", &t.get(&field_key(field)))
        }
        SuggestionRefusal::Limit(LimitRefusal::TooManyInPeriod { limit, days }) => t.get_numbers(
            key,
            &[("limit", u64::from(limit)), ("days", u64::from(days))],
        ),
        SuggestionRefusal::VisitorsReachedLimit { limit }
        | SuggestionRefusal::Limit(LimitRefusal::TooManyOpen { limit }) => {
            t.get_numbers(key, &[("limit", u64::from(limit))])
        }
        _ => t.get(key),
    }
}

fn field_key(field: SuggestionField) -> String {
    format!("suggestion-field-{}", field.name())
}

/// Query string of `/conta/sugestoes`.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    /// What the last action did: `enviada` or `removida`.
    aviso: Option<String>,
}

/// `GET /conta/sugestoes` (item 6).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let reader = match reader(&state, &headers).await {
        Ok(reader) => reader,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let notice = match params.aviso.as_deref() {
        Some("enviada") => Some(ok(t.get("opac-suggestion-sent"))),
        Some("removida") => Some(ok(t.get("opac-suggestion-deleted"))),
        _ => None,
    };
    list_page(&state, &reader, notice).await
}

/// The reader's suggestions, each available one with where the reader stands with the
/// record that arrived (item 6).
fn arrived(
    state: &AppState,
    patron: &PatronIdentity,
    viewer: Viewer,
    own: Vec<Suggestion>,
    today: jiff::civil::Date,
) -> Result<Vec<(Suggestion, Option<SuggestedRecord>)>, ()> {
    let holds = match &state.loans {
        Some(desk) => desk.holds(patron.id, today).map_err(drop)?,
        None => Vec::new(),
    };
    own.into_iter()
        .map(|suggestion| {
            let record = match suggestion.instance {
                Some(instance) if suggestion.status == SuggestionStatus::Available => {
                    suggested_record(state, patron, viewer, &holds, instance)?
                }
                _ => None,
            };
            Ok((suggestion, record))
        })
        .collect()
}

async fn list_page(state: &AppState, reader: &Reader, notice: Option<Notice>) -> Response {
    let port = Arc::clone(&reader.port);
    let patron = reader.session.identity.id;
    let worker = state.clone();
    let (identity, viewer) = (reader.session.identity.clone(), reader.viewer);
    let today = today(state);
    let read = tokio::task::spawn_blocking(move || {
        let own = port.own(patron).map_err(drop)?;
        arrived(&worker, &identity, viewer, own, today)
    });
    let Ok(Ok(own)) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows = own
        .into_iter()
        .map(|(suggestion, record)| {
            let (status, status_class) = status_of(suggestion.status);
            OwnSuggestionRow {
                id: suggestion.id.0,
                title: suggestion.fields.title,
                author: suggestion.fields.author,
                suggested_on: shown(t, suggestion.suggested_on),
                status: t.get(status),
                status_class,
                reason: suggestion.staff_reason,
                deletable: suggestion.status.deletable_by_reader(),
                record: record
                    .as_ref()
                    .and(suggestion.instance)
                    .map(|instance| instance.0),
                hold: match record {
                    Some(SuggestedRecord::Waiting) => SuggestionHoldRow::Waiting,
                    Some(SuggestedRecord::MayHold(pickup)) => SuggestionHoldRow::Offered {
                        pickup: pickup.id,
                        branch: pickup.name,
                        send: sending(""),
                    },
                    Some(SuggestedRecord::InCatalog) | None => SuggestionHoldRow::None,
                },
            }
        })
        .collect();
    let status = if notice.as_ref().is_some_and(|notice| notice.refused) {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = no_store(render(&OpacSuggestions {
        t,
        csrf: &reader.session.csrf,
        notice,
        rows,
    }));
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// Query string of `/conta/sugestoes/nova`.
#[derive(Deserialize)]
pub(crate) struct FormParams {
    /// The Instance the reader suggests from (item 8).
    registro: Option<String>,
}

/// The choices of a select: the formats from the official list with their icons, the
/// reader reasons, or the branches.
pub(crate) struct Choices {
    reasons: Vec<String>,
    branches: Vec<(BranchId, String)>,
}

impl Choices {
    /// The choices with `reason` offered too when the list no longer has it, so that
    /// saving a suggestion keeps the reason it was made with (item 13).
    pub(crate) fn keeping(mut self, reason: Option<&str>) -> Self {
        if let Some(reason) = reason
            && !self.reasons.iter().any(|name| name == reason)
        {
            self.reasons.push(reason.to_owned());
        }
        self
    }
}

/// Reads the reader reasons and the branches the form offers.
pub(crate) async fn choices(
    state: &AppState,
    port: Arc<dyn PurchaseSuggestions>,
) -> Option<Choices> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let reasons = port.reasons().ok()?;
        let codes = catalog.codes().ok()?;
        Some(Choices {
            reasons: reasons
                .into_iter()
                .filter(|reason| reason.list == ReasonList::Reader)
                .map(|reason| reason.name)
                .collect(),
            branches: codes
                .branches
                .into_iter()
                .map(|branch| (branch.id, branch.name))
                .collect(),
        })
    });
    read.await.ok().flatten()
}

/// The form's inputs for `fields`, as `form` shows them (items 7 and 12).
pub(crate) fn inputs(
    t: &I18n,
    form: &ShownFields,
    choices: &Choices,
    fields: &SuggestionFields,
) -> Vec<SuggestionInput> {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let number = |value: Option<u16>| value.map(|n| n.to_string()).unwrap_or_default();
    SuggestionField::ALL
        .into_iter()
        .filter(|field| form.shows(*field))
        .map(|field| {
            let (value, kind) = match field {
                SuggestionField::Title => (
                    fields.title.clone(),
                    SuggestionInputKind::Text(MAX_TEXT_CHARS),
                ),
                SuggestionField::Author => (
                    text(&fields.author),
                    SuggestionInputKind::Text(MAX_TEXT_CHARS),
                ),
                SuggestionField::Publisher => (
                    text(&fields.publisher),
                    SuggestionInputKind::Text(MAX_TEXT_CHARS),
                ),
                SuggestionField::Place => (
                    text(&fields.place),
                    SuggestionInputKind::Text(MAX_TEXT_CHARS),
                ),
                SuggestionField::Series => (
                    text(&fields.series),
                    SuggestionInputKind::Text(MAX_TEXT_CHARS),
                ),
                SuggestionField::Isbn => (
                    text(&fields.isbn),
                    SuggestionInputKind::Text(MAX_ISBN_CHARS),
                ),
                SuggestionField::Year => (
                    number(fields.year),
                    SuggestionInputKind::Number(1, MAX_YEAR),
                ),
                SuggestionField::Quantity => (
                    number(fields.quantity),
                    SuggestionInputKind::Number(1, MAX_QUANTITY),
                ),
                SuggestionField::Note => (
                    text(&fields.note),
                    SuggestionInputKind::Note(MAX_NOTE_CHARS),
                ),
                SuggestionField::Format => (
                    String::new(),
                    SuggestionInputKind::Select(formats(t, fields.format.as_deref())),
                ),
                SuggestionField::Reason => (
                    String::new(),
                    SuggestionInputKind::Select(
                        choices
                            .reasons
                            .iter()
                            .map(|name| SuggestionChoice {
                                value: name.clone(),
                                label: name.clone(),
                                icon: None,
                                selected: fields.reason.as_ref() == Some(name),
                            })
                            .collect(),
                    ),
                ),
                SuggestionField::Branch => (
                    String::new(),
                    SuggestionInputKind::Select(
                        choices
                            .branches
                            .iter()
                            .map(|(id, name)| SuggestionChoice {
                                value: id.0.to_string(),
                                label: name.clone(),
                                icon: None,
                                selected: fields.branch == Some(*id),
                            })
                            .collect(),
                    ),
                ),
            };
            SuggestionInput {
                name: field.name(),
                label: t.get(&field_key(field)),
                required: form.requires(field),
                value,
                kind,
            }
        })
        .collect()
}

/// The official content categories, each with its icon (complete-bibframe.md, items 14
/// and 15).
pub(crate) fn formats(t: &I18n, chosen: Option<&str>) -> Vec<SuggestionChoice> {
    ContentKind::all()
        .iter()
        .map(|kind| {
            let badge = content_badge(*kind);
            SuggestionChoice {
                value: kind.name().to_owned(),
                label: t.get(badge.label_key),
                icon: Some(badge.icon),
                selected: chosen == Some(kind.name()),
            }
        })
        .collect()
}

/// What the form page shows besides the fields.
pub(crate) struct FormPage {
    pub(crate) fields: SuggestionFields,
    pub(crate) record: Option<InstanceId>,
    pub(crate) notice: Option<Notice>,
    pub(crate) duplicate: Option<SuggestionDuplicate>,
    pub(crate) status: StatusCode,
}

async fn form_page(state: &AppState, reader: &Reader, page: FormPage) -> Response {
    let port = Arc::clone(&reader.port);
    let form = &reader.settings.form;
    draw_form(state, port, form, (&reader.session.csrf, false), page).await
}

/// Draws the form, with the token it sends back and whether it is the one of who has no
/// account (item 5a).
pub(crate) async fn draw_form(
    state: &AppState,
    port: Arc<dyn PurchaseSuggestions>,
    form: &ShownFields,
    (csrf, visitor): (&str, bool),
    page: FormPage,
) -> Response {
    let Some(choices) = choices(state, port).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let mut response = no_store(render(&OpacSuggestionForm {
        t,
        csrf,
        visitor,
        notice: page.notice,
        inputs: inputs(t, form, &choices, &page.fields),
        record: page.record.map(|id| id.0),
        duplicate: page.duplicate,
    }));
    if response.status() == StatusCode::OK {
        *response.status_mut() = page.status;
    }
    response
}

/// The Instance's fields when the OPAC shows it to `viewer` (item 8); `Err` with the
/// answer otherwise.
pub(crate) async fn from_record(
    state: &AppState,
    viewer: Viewer,
    id: InstanceId,
) -> Result<SuggestionFields, Response> {
    let worker_state = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let sight = crate::opac_rules::sight_of(&worker_state, viewer);
        elzevir_app::opac::standing_record(&*worker_state.inner.opac.catalog, id, sight)
    });
    match read.await {
        Ok(Ok(Some(page))) => Ok(prefill(&page.instance)),
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The Instance named by `registro`; `Err` for a value that names none, which answers 404.
pub(crate) fn record_of(text: Option<&str>) -> Result<Option<InstanceId>, std::num::ParseIntError> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.parse::<i64>().map(InstanceId))
        .transpose()
}

/// `GET /conta/sugestoes/nova` (items 7 and 8).
pub(crate) async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<FormParams>,
) -> Response {
    let reader = match reader(&state, &headers).await {
        Ok(reader) => reader,
        Err(response) => return response,
    };
    let Ok(record) = record_of(params.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut fields = match record {
        Some(id) => match from_record(&state, reader.viewer, id).await {
            Ok(fields) => fields,
            Err(response) => return response,
        },
        None => SuggestionFields::default(),
    };
    fields.branch = Some(reader.standing.branch);
    let page = FormPage {
        fields,
        record,
        notice: None,
        duplicate: None,
        status: StatusCode::OK,
    };
    form_page(&state, &reader, page).await
}

/// The form as sent, by a reader or, with `cartao`, by the staff (item 12).
#[derive(Deserialize)]
pub(crate) struct TypedSuggestion {
    pub(crate) csrf: String,
    #[serde(default)]
    title: String,
    author: Option<String>,
    publisher: Option<String>,
    place: Option<String>,
    series: Option<String>,
    isbn: Option<String>,
    year: Option<String>,
    quantity: Option<String>,
    format: Option<String>,
    reason: Option<String>,
    note: Option<String>,
    branch: Option<String>,
    pub(crate) registro: Option<String>,
    pub(crate) confirmar: Option<String>,
    /// The field people leave empty, on the form of who has no account (item 5a).
    #[serde(default)]
    pub(crate) site: String,
    /// The patron's card number on the staff form; the reader's form has none.
    pub(crate) cartao: Option<String>,
}

/// A number typed in a field: `None` when empty, refused when not a number in `u16`.
fn number(text: Option<&str>, field: SuggestionField) -> Result<Option<u16>, SuggestionRefusal> {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<u16>()
            .map(Some)
            .map_err(|_| SuggestionRefusal::BadField(field)),
    }
}

impl TypedSuggestion {
    /// The fields as typed, before the checks; what does not parse is refused.
    pub(crate) fn typed(&self) -> (SuggestionFields, Option<SuggestionRefusal>) {
        let empty = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
        let mut refusal = None;
        let mut parsed = |text: &Option<String>, field| {
            number(text.as_deref(), field).unwrap_or_else(|error| {
                refusal.get_or_insert(error);
                None
            })
        };
        let year = parsed(&self.year, SuggestionField::Year);
        let quantity = parsed(&self.quantity, SuggestionField::Quantity);
        let branch = match self
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            None => None,
            Some(text) => {
                if let Ok(id) = text.parse::<i64>() {
                    Some(BranchId(id))
                } else {
                    refusal.get_or_insert(SuggestionRefusal::BadField(SuggestionField::Branch));
                    None
                }
            }
        };
        let fields = SuggestionFields {
            title: self.title.clone(),
            author: empty(&self.author),
            publisher: empty(&self.publisher),
            place: empty(&self.place),
            series: empty(&self.series),
            isbn: empty(&self.isbn),
            year,
            quantity,
            format: empty(&self.format),
            reason: empty(&self.reason),
            note: empty(&self.note),
            branch,
        };
        (fields, refusal)
    }
}

/// The checks of item 9 that the page makes before the writer, in Koha's order: the
/// fields, the limits, the identical suggestion. The writer checks the last two again.
fn pre_checked(
    reader: &Reader,
    typed: SuggestionFields,
    own: &[Suggestion],
    today: jiff::civil::Date,
) -> Result<SuggestionFields, SuggestionRefusal> {
    let fields = reader.settings.form.reader_fields(checked_fields(typed)?)?;
    let made: Vec<OwnSuggestion> = own
        .iter()
        .map(|suggestion| OwnSuggestion {
            suggested_on: suggestion.suggested_on,
            status: suggestion.status,
        })
        .collect();
    check_limits(reader.settings.limits, today, &made)?;
    if let Some(same) = own.iter().find(|old| identical(&fields, &old.fields)) {
        return Err(SuggestionRefusal::Identical(same.id));
    }
    Ok(fields)
}

/// `POST /conta/sugestoes/nova` (items 9 and 10).
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<TypedSuggestion>,
) -> Response {
    let reader = match reader(&state, &headers).await {
        Ok(reader) => reader,
        Err(response) => return response,
    };
    if !tokens_match(&reader.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(record) = record_of(form.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (typed, unreadable) = form.typed();
    let t = &state.inner.i18n;
    let refused_page = |fields: SuggestionFields, refusal: SuggestionRefusal| FormPage {
        fields,
        record,
        notice: Some(refused(refusal_text(t, refusal))),
        duplicate: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
    };
    if let Some(refusal) = unreadable {
        return form_page(&state, &reader, refused_page(typed, refusal)).await;
    }
    let port = Arc::clone(&reader.port);
    let patron = reader.session.identity.id;
    let Ok(Ok(own)) = tokio::task::spawn_blocking(move || port.own(patron)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let today = today(&state);
    let mut fields = match pre_checked(&reader, typed.clone(), &own, today) {
        Ok(fields) => fields,
        Err(refusal) => return form_page(&state, &reader, refused_page(typed, refusal)).await,
    };
    // Without a branch chosen, the patron's own (item 10).
    fields.branch = fields.branch.or(Some(reader.standing.branch));
    if record.is_none() && form.confirmar.is_none() {
        match duplicate(&state, &fields).await {
            Ok(None) => {}
            Ok(Some(found)) => {
                let page = FormPage {
                    fields,
                    record,
                    notice: None,
                    duplicate: Some(found),
                    status: StatusCode::OK,
                };
                return form_page(&state, &reader, page).await;
            }
            Err(response) => return response,
        }
    }
    let new = NewSuggestion {
        patron: Some(patron),
        fields: fields.clone(),
        instance: record,
        today,
        limits: Some(reader.settings.limits),
        cost: SuggestionCost::default(),
    };
    let port = Arc::clone(&reader.port);
    match tokio::task::spawn_blocking(move || port.create(None, new)).await {
        Ok(Ok(Ok(_))) => Redirect::to("/conta/sugestoes?aviso=enviada").into_response(),
        Ok(Ok(Err(refusal))) => form_page(&state, &reader, refused_page(fields, refusal)).await,
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The OPAC record the catalog already has for `fields` (item 9, check 5).
pub(crate) async fn duplicate(
    state: &AppState,
    fields: &SuggestionFields,
) -> Result<Option<SuggestionDuplicate>, Response> {
    let ports = state.inner.opac.clone();
    let asked = fields.clone();
    let found = tokio::task::spawn_blocking(move || {
        let Some(id) = find_duplicate(&*ports.index, &*ports.catalog, &asked)? else {
            return Ok(None);
        };
        let page = elzevir_app::opac::record(&*ports.catalog, id, OpacSight::Public)?;
        Ok::<_, elzevir_app::opac::OpacError>(page.map(|page| SuggestionDuplicate {
            title: page.instance.title,
            url: format!("/record/{}", id.0),
        }))
    })
    .await;
    match found {
        Ok(Ok(found)) => Ok(found),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The token of a delete.
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
}

/// `POST /conta/sugestoes/{id}/remover` (item 11).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<DeleteForm>,
) -> Response {
    let reader = match reader(&state, &headers).await {
        Ok(reader) => reader,
        Err(response) => return response,
    };
    if !tokens_match(&reader.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(id) = id.parse::<i64>().map(SuggestionId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let port = Arc::clone(&reader.port);
    let patron = reader.session.identity.id;
    match tokio::task::spawn_blocking(move || port.delete(None, id, Some(patron))).await {
        Ok(Ok(Ok(()))) => Redirect::to("/conta/sugestoes?aviso=removida").into_response(),
        Ok(Ok(Err(SuggestionRefusal::UnknownSuggestion))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Ok(Err(refusal))) => {
            let notice = refused(refusal_text(&state.inner.i18n, refusal));
            list_page(&state, &reader, Some(notice)).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
