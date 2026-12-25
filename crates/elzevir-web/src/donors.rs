// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the donors (docs/specs/acquisitions/gifts.md, items 15 and 16).
//!
//! A donor who is a patron is named only to staff who may see patrons, and never with more
//! than the name: the address and contacts are read in the patron's record, whose opening is
//! logged (item 9).

use std::sync::Arc;

use axum::Form;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::donors::{
    DonorChangeRefusal, DonorCommand, DonorEdit, DonorId, DonorLine, DonorName, DonorOutput,
    DonorQuery, Donors, DonorsError, PAGE_SIZE, StoredDonor, StoredIdentity,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::donor::{DonorField, DonorForm, DonorKind, DonorRefusal};
use elzevir_web_templates::{
    DonorFields, DonorPatron, DonorRow, DonorState, I18n, StaffDonor, StaffDonors,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patron_sight::Elsewhere;
use crate::patrons::{names_for, sees_patrons, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where the list is.
pub(crate) const LIST: &str = "/equipe/aquisicao/doadores";

/// The most characters read from the list's box.
const MAX_FILTER: usize = 200;

/// The addresses of the donors' pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/aquisicao/doadores", get(list))
        .route("/equipe/aquisicao/doadores/novo", get(new).post(add))
        .route("/equipe/aquisicao/doadores/{id}", get(show).post(save))
        .route("/equipe/aquisicao/doadores/{id}/apagar-dados", post(erase))
        .route("/equipe/aquisicao/doadores/{id}/apagar", post(delete))
}

/// Whether the operator may keep the donors, for the menus and the History.
pub(crate) fn keeps_donors(state: &AppState, session: &ActiveSession) -> bool {
    state.donors.is_some() && session.identity.can(Permission::Gifts)
}

/// The page of donor `id`.
pub(crate) fn page_of(id: DonorId) -> String {
    format!("{LIST}/{}", id.0)
}

/// The signed-in operator with the gifts permission and the donors, or the answer that ends
/// the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Donors>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(donors) = state.donors.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Gifts) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Gifts])));
    }
    Ok((session, donors))
}

/// Query string of the list (item 15).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    busca: String,
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// The number of the donor just deleted.
    #[serde(default)]
    apagado: Option<i64>,
}

/// The list's address at `page`, from 0, with what the box holds.
fn list_url(filter: &str, page: usize) -> String {
    let page = page.saturating_add(1).to_string();
    let query = serde_urlencoded::to_string([("busca", filter), ("pagina", &page)]);
    format!("{LIST}?{}", query.unwrap_or_default())
}

/// The kind of a donor, in words.
pub(crate) fn kind_text(t: &I18n, kind: DonorKind) -> String {
    t.get(match kind {
        DonorKind::Person => "donor-kind-person",
        DonorKind::Institution => "donor-kind-institution",
    })
}

/// How the pages call a donor: by the name, or by the number when it is erased or is a
/// patron the operator may not see.
pub(crate) fn called(t: &I18n, id: DonorId, name: &DonorName) -> String {
    let number = id.0.to_string();
    match name {
        DonorName::Known(name) => name.clone(),
        DonorName::Patron => t.get_with("donor-called-patron", "number", &number),
        DonorName::Erased => t.get_with("donor-called-erased", "number", &number),
    }
}

fn row(t: &I18n, line: &DonorLine) -> DonorRow {
    DonorRow {
        href: page_of(line.id),
        name: called(t, line.id, &line.name),
        named: matches!(line.name, DonorName::Known(_)),
        kind: kind_text(t, line.kind),
    }
}

/// `GET /equipe/aquisicao/doadores` (item 15).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, donors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let filter: String = params.busca.trim().chars().take(MAX_FILTER).collect();
    let mut query = DonorQuery {
        text: filter.clone(),
        names_for: names_for(&session),
        page: params.pagina.unwrap_or(1).saturating_sub(1),
    };
    let read = tokio::task::spawn_blocking(move || {
        let mut found = donors.donors(&query)?;
        // A page past the end, such as after deleting the last donor of one, shows the last.
        if found.lines.is_empty() && found.total > 0 {
            query.page = found.total.saturating_sub(1) / PAGE_SIZE;
            found = donors.donors(&query)?;
        }
        Ok::<_, DonorsError>((found, query.page))
    });
    let Ok(Ok((found, page))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let pages = found.total.div_ceil(PAGE_SIZE).max(1);
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    render(&StaffDonors {
        t,
        notices: params
            .apagado
            .map(|id| ok(t.get_with("donors-deleted", "number", &id.to_string())))
            .into_iter()
            .collect(),
        rows: found.lines.iter().map(|line| row(t, line)).collect(),
        none: found.total == 0 && filter.is_empty(),
        count: t.get_numbers(
            "donors-count",
            &[
                ("total", number(found.total)),
                ("page", number(page + 1)),
                ("pages", number(pages)),
            ],
        ),
        previous: (page > 0).then(|| list_url(&filter, page - 1)),
        next: (page + 1 < pages).then(|| list_url(&filter, page + 1)),
        filter,
    })
}

/// A donor's form as posted (item 16).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Posted {
    csrf: String,
    row_version: Option<i64>,
    /// Absent from the form of a patron the operator may not see, which has only the notes.
    kind: Option<String>,
    cardnumber: String,
    name: String,
    address: String,
    email: String,
    phone: String,
    notes: String,
    /// "Register anyway", for a second donor with the name (item 5).
    same_name: Option<String>,
}

impl Posted {
    fn form(&self, kind: DonorKind) -> DonorForm {
        DonorForm {
            kind,
            cardnumber: self.cardnumber.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            email: self.email.clone(),
            phone: self.phone.clone(),
            notes: self.notes.clone(),
        }
    }

    fn fields(&self) -> DonorFields {
        DonorFields {
            institution: self.kind.as_deref() == Some(DonorKind::Institution.as_str()),
            cardnumber: self.cardnumber.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            email: self.email.clone(),
            phone: self.phone.clone(),
            notes: self.notes.clone(),
        }
    }
}

/// A refusal in words, the field it names and the other donor it points to.
struct Refused {
    text: String,
    field: &'static str,
    other: Option<DonorId>,
    same_name: bool,
}

impl Refused {
    fn new(t: &I18n, refusal: DonorChangeRefusal) -> Self {
        let key = refusal.message_key();
        let (text, field, other) = match refusal {
            DonorChangeRefusal::Invalid(DonorRefusal::NameMissing) => (t.get(key), "name", None),
            DonorChangeRefusal::Invalid(DonorRefusal::BadEmail) => (t.get(key), "email", None),
            DonorChangeRefusal::Invalid(
                DonorRefusal::InstitutionWithCard | DonorRefusal::DataBesidesCard,
            )
            | DonorChangeRefusal::NoCardholder => (t.get(key), "cardnumber", None),
            DonorChangeRefusal::Invalid(DonorRefusal::TooLong(field)) => {
                let (label, name) = match field {
                    DonorField::Name => ("donor-name", "name"),
                    DonorField::Address => ("donor-address", "address"),
                    DonorField::Email => ("donor-email", "email"),
                    DonorField::Phone => ("donor-phone", "phone"),
                    DonorField::Notes => ("donor-notes", "notes"),
                };
                let limit = field.limit().to_string();
                let text = t.get_texts(key, &[("field", &t.get(label)), ("limit", &limit)]);
                (text, name, None)
            }
            DonorChangeRefusal::AlreadyDonor(other) => (
                t.get_with(key, "number", &other.0.to_string()),
                "cardnumber",
                Some(other),
            ),
            DonorChangeRefusal::SameName(other) => (
                t.get_with(key, "number", &other.0.to_string()),
                "name",
                Some(other),
            ),
            DonorChangeRefusal::HasEntries { entries } => (
                t.get_numbers(key, &[("count", u64::from(entries))]),
                "",
                None,
            ),
            DonorChangeRefusal::Unknown(_)
            | DonorChangeRefusal::Stale
            | DonorChangeRefusal::Erased
            | DonorChangeRefusal::NotAPatron => (t.get(key), "", None),
        };
        Self {
            text,
            field,
            other,
            same_name: matches!(refusal, DonorChangeRefusal::SameName(_)),
        }
    }
}

/// The page of a donor being registered, before anything is typed.
fn blank<'a>(t: &'a I18n, session: &'a ActiveSession) -> StaffDonor<'a> {
    StaffDonor {
        t,
        csrf: &session.csrf,
        heading: t.get("donors-new"),
        notices: Vec::new(),
        other: None,
        same_name: false,
        action: format!("{LIST}/novo"),
        row_version: None,
        state: DonorState::New,
        patron: None,
        gifts: None,
        registered: None,
        fields: DonorFields::default(),
        refused: "",
        unsaved: false,
    }
}

/// Whether the donor is a patron whom the account may not see, as one or because of their
/// branch (item 9; staff-profiles.md, item 42c).
pub(crate) async fn hides(
    state: &AppState,
    session: &ActiveSession,
    stored: &StoredDonor,
) -> Result<bool, Box<Response>> {
    let StoredIdentity::Patron { patron, .. } = &stored.identity else {
        return Ok(false);
    };
    if !sees_patrons(session) {
        return Ok(true);
    }
    let patron = *patron;
    match Elsewhere::among(state, session, vec![patron]).await {
        Ok(elsewhere) => Ok(elsewhere.words(patron).is_some()),
        Err(status) => Err(Box::new(status.into_response())),
    }
}

/// The page of a donor as stored, with what the operator may see of a patron (item 9).
fn stored_page<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    stored: &StoredDonor,
    hidden: bool,
) -> StaffDonor<'a> {
    let notes = stored.notes.clone();
    let empty = DonorFields {
        institution: stored.identity.kind() == DonorKind::Institution,
        notes: notes.clone(),
        ..DonorFields::default()
    };
    let (name, state, patron, fields) = match &stored.identity {
        StoredIdentity::Own(details) => (
            DonorName::Known(details.name.clone()),
            DonorState::Kept,
            None,
            DonorFields {
                name: details.name.clone(),
                address: details.address.clone(),
                email: details.email.clone(),
                phone: details.phone.clone(),
                ..empty
            },
        ),
        StoredIdentity::Patron {
            patron,
            cardnumber,
            details,
        } if !hidden => (
            DonorName::Known(details.name.clone()),
            DonorState::Kept,
            Some(DonorPatron {
                name: details.name.clone(),
                url: format!("/equipe/leitores/{}", patron.0),
            }),
            DonorFields {
                cardnumber: cardnumber.clone(),
                ..empty
            },
        ),
        StoredIdentity::Patron { .. } => (DonorName::Patron, DonorState::Withheld, None, empty),
        StoredIdentity::Erased(_) => (DonorName::Erased, DonorState::Erased, None, empty),
    };
    StaffDonor {
        heading: called(t, stored.id, &name),
        action: page_of(stored.id),
        row_version: Some(stored.row_version),
        state,
        patron,
        gifts: Some(crate::gifts::of_donor(stored.id)),
        registered: Some(t.get_texts(
            "donor-registered",
            &[
                ("number", &stored.id.0.to_string()),
                ("day", &shown(t, stored.created_on)),
            ],
        )),
        fields,
        ..blank(t, session)
    }
}

/// `page` answering a refusal.
fn refusing(mut page: StaffDonor<'_>, refusal: Refused) -> Response {
    page.notices = vec![refused(refusal.text)];
    page.refused = refusal.field;
    page.other = refusal.other.map(page_of);
    page.same_name = refusal.same_name;
    let mut response = render(&page);
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Reads one donor; the answer that ends the request when it is unknown or storage fails.
async fn read(donors: Arc<dyn Donors>, id: DonorId) -> Result<StoredDonor, Box<Response>> {
    match tokio::task::spawn_blocking(move || donors.donor(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Sends `command`: the refusal is the caller's to show, any other failure ends the request.
async fn change(
    donors: Arc<dyn Donors>,
    session: &ActiveSession,
    command: DonorCommand,
) -> Result<Result<DonorOutput, DonorChangeRefusal>, Box<Response>> {
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || donors.change_donor(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(DonorsError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(DonorsError::Busy | DonorsError::Unavailable(_))) | Err(_) => {
            Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))
        }
    }
}

/// `GET /equipe/aquisicao/doadores/novo` (item 16).
pub(crate) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => render(&blank(&state.inner.i18n, &session)),
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/doadores/novo` (item 16).
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, donors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = posted.kind.as_deref().and_then(DonorKind::from_name) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let done = match posted.form(kind).checked() {
        Ok(donor) => {
            let command = DonorCommand::Add {
                donor,
                same_name: posted.same_name.is_some(),
                today: today(&state),
            };
            match change(donors, &session, command).await {
                Ok(done) => done,
                Err(response) => return *response,
            }
        }
        Err(refusal) => Err(refusal.into()),
    };
    let t = &state.inner.i18n;
    match done {
        Ok(output) => saved(output.donor()),
        Err(refusal) => {
            let page = StaffDonor {
                fields: posted.fields(),
                unsaved: true,
                ..blank(t, &session)
            };
            refusing(page, Refused::new(t, refusal))
        }
    }
}

/// The donor's page after a change.
fn saved(id: DonorId) -> Response {
    Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
}

/// Query string of a donor's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    salvo: Option<String>,
    #[serde(default)]
    apagados: Option<String>,
}

/// `GET /equipe/aquisicao/doadores/{id}` (item 16).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, donors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(donors, DonorId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let hidden = match hides(&state, &session, &stored).await {
        Ok(hidden) => hidden,
        Err(response) => return *response,
    };
    let mut page = stored_page(t, &session, &stored, hidden);
    if params.apagados.is_some() && page.state == DonorState::Erased {
        page.notices.push(ok(t.get("donor-erased")));
    } else if params.salvo.is_some() {
        page.notices.push(ok(t.get("donor-saved")));
    }
    render(&page)
}

/// `POST /equipe/aquisicao/doadores/{id}` (items 6 and 16).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, donors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = DonorId(id);
    let stored = match read(Arc::clone(&donors), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let hidden = match hides(&state, &session, &stored).await {
        Ok(hidden) => hidden,
        Err(response) => return *response,
    };
    let edit = match posted.kind.as_deref().map(DonorKind::from_name) {
        // Only the notes are on the form of a patron the operator may not see; a whole form
        // read before the donor became one would write over who they are.
        None => posted
            .form(DonorKind::Person)
            .checked_notes()
            .map(DonorEdit::Notes)
            .map_err(DonorChangeRefusal::from),
        Some(_) if hidden => Err(DonorChangeRefusal::Stale),
        Some(Some(kind)) => posted
            .form(kind)
            .checked()
            .map(DonorEdit::Whole)
            .map_err(DonorChangeRefusal::from),
        Some(None) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let done = match edit {
        Ok(donor) => {
            let command = DonorCommand::Edit {
                id,
                row_version,
                donor,
                same_name: posted.same_name.is_some(),
            };
            match change(donors, &session, command).await {
                Ok(done) => done,
                Err(response) => return *response,
            }
        }
        Err(refusal) => Err(refusal),
    };
    let t = &state.inner.i18n;
    match done {
        Ok(_) => saved(id),
        Err(refusal) => {
            let mut page = stored_page(t, &session, &stored, hidden);
            // What was typed stays, with the version it was typed over, so sending it again
            // does not write over someone else's change (item 6).
            page.row_version = Some(row_version);
            if posted.kind.is_some() && !hidden {
                page.fields = posted.fields();
            } else {
                page.fields.notes.clone_from(&posted.notes);
            }
            page.unsaved = true;
            refusing(page, Refused::new(t, refusal))
        }
    }
}

/// The forms that erase the data and delete the donor.
#[derive(Debug, Deserialize)]
pub(crate) struct RemoveForm {
    csrf: String,
    row_version: i64,
    /// The box that says the operator knows it cannot be undone.
    #[serde(default)]
    confirmed: Option<String>,
}

/// `POST /equipe/aquisicao/doadores/{id}/apagar-dados` (item 10).
pub(crate) async fn erase(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<RemoveForm>,
) -> Response {
    let command = DonorCommand::Erase {
        id: DonorId(id),
        row_version: form.row_version,
    };
    if form.confirmed.is_some() {
        remove(&state, &headers, &form.csrf, DonorId(id), Some(command)).await
    } else {
        remove(&state, &headers, &form.csrf, DonorId(id), None).await
    }
}

/// `POST /equipe/aquisicao/doadores/{id}/apagar` (item 8).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<RemoveForm>,
) -> Response {
    let command = DonorCommand::Delete {
        id: DonorId(id),
        row_version: form.row_version,
    };
    remove(&state, &headers, &form.csrf, DonorId(id), Some(command)).await
}

/// Erases or deletes a donor; without a command, the box was not ticked. A refusal shows the
/// donor as it is now.
async fn remove(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    id: DonorId,
    command: Option<DonorCommand>,
) -> Response {
    let (session, donors) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let refusal = match command {
        None => Refused {
            text: t.get("donor-erase-unconfirmed"),
            field: "confirmed",
            other: None,
            same_name: false,
        },
        Some(command) => match change(Arc::clone(&donors), &session, command).await {
            Ok(Ok(DonorOutput::Deleted(id))) => {
                return Redirect::to(&format!("{LIST}?apagado={}", id.0)).into_response();
            }
            Ok(Ok(DonorOutput::Erased(id) | DonorOutput::Saved(id))) => {
                return Redirect::to(&format!("{}?apagados=1", page_of(id))).into_response();
            }
            Ok(Err(refusal)) => Refused::new(t, refusal),
            Err(response) => return *response,
        },
    };
    match read(donors, id).await {
        Ok(stored) => match hides(state, &session, &stored).await {
            Ok(hidden) => refusing(stored_page(t, &session, &stored, hidden), refusal),
            Err(response) => *response,
        },
        Err(response) => *response,
    }
}
