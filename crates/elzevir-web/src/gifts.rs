// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of what enters without a purchase (docs/specs/acquisitions/gifts.md,
//! items 27 to 29): the list of entries and the page of one, with its titles. The page of a
//! title is in [`crate::gift_titles`].

use std::sync::Arc;

use axum::Form;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::accounts::SendId;
use elzevir_app::catalog::CodeLists;
use elzevir_app::donors::{DonorId, DonorLine, DonorName, DonorQuery, Donors};
use elzevir_app::gifts::{
    CopyCounts, Decision, EntryLine, EntryQuery, GiftChangeRefusal, GiftCommand, GiftEntry,
    GiftEntryId, GiftOutput, GiftTitleId, Gifts, GiftsError, PAGE_SIZE, StoredEntry,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::gift::{GiftField, GiftKind, GiftRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    ContentChoice, GiftDonorChoice, GiftEntryFields, GiftEntryRow, GiftTitleFields, GiftTitles,
    GiftView, I18n, StaffGiftEntries, StaffGiftEntry,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::donors::{called, kind_text};
use crate::patrons::{names_for, shown, today};
use crate::security::{sending, tokens_match};
use crate::serials::subscription_form::branches;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, gift_papers, gift_titles, render};

/// Where the list is.
pub(crate) const LIST: &str = "/equipe/aquisicao/doacoes";

/// The most donors offered when the name typed is of several.
const MAX_CHOICES: usize = 20;

/// The addresses of the entries' pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/aquisicao/doacoes", get(list))
        .route("/equipe/aquisicao/doacoes/nova", get(new).post(create))
        .route("/equipe/aquisicao/doacoes/{id}", get(show).post(save))
        .route("/equipe/aquisicao/doacoes/{id}/apagar", post(delete))
        .merge(gift_papers::routes())
        .merge(gift_titles::routes())
}

/// Whether the operator may keep the entries, for the menus and the History.
pub(crate) fn keeps_gifts(state: &AppState, session: &ActiveSession) -> bool {
    state.gifts.is_some() && crate::donors::keeps_donors(state, session)
}

/// The page of entry `id`.
pub(crate) fn page_of(id: GiftEntryId) -> String {
    format!("{LIST}/{}", id.0)
}

/// A request to the entries' pages by someone who may keep them.
pub(crate) struct Opened {
    pub(crate) session: ActiveSession,
    pub(crate) gifts: Arc<dyn Gifts>,
    pub(crate) donors: Arc<dyn Donors>,
}

/// The signed-in operator with the gifts permission, or the answer that ends the request.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(gifts), Some(donors)) = (state.gifts.clone(), state.donors.clone()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Gifts) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Gifts])));
    }
    Ok(Opened {
        session,
        gifts,
        donors,
    })
}

/// Runs `read` where it may wait for the storage; the answer that ends the request when it
/// fails.
pub(crate) async fn blocking<T: Send + 'static, E: Send + 'static>(
    read: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, Box<Response>> {
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

impl Opened {
    /// Refuses a form sent from another place than the operator's own page.
    pub(crate) fn sent_here(&self, csrf: &str) -> Result<(), Box<Response>> {
        if tokens_match(&self.session.csrf, csrf) {
            Ok(())
        } else {
            Err(Box::new(StatusCode::FORBIDDEN.into_response()))
        }
    }

    /// Reads one entry; the answer that ends the request when it is unknown.
    pub(crate) async fn entry(&self, id: GiftEntryId) -> Result<StoredEntry, Box<Response>> {
        let gifts = Arc::clone(&self.gifts);
        let names_for = names_for(&self.session);
        blocking(move || gifts.gift_entry(id, names_for))
            .await?
            .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
    }

    /// Sends `command`: the refusal is the caller's to show, any other failure ends the
    /// request.
    pub(crate) async fn change(
        &self,
        command: GiftCommand,
    ) -> Result<Result<GiftOutput, GiftChangeRefusal>, Box<Response>> {
        let actor = self.session.identity.id;
        let gifts = Arc::clone(&self.gifts);
        blocking(move || match gifts.change_gifts(actor, command) {
            Ok(output) => Ok(Ok(output)),
            Err(GiftsError::Refused(refusal)) => Ok(Err(refusal)),
            Err(error @ (GiftsError::Busy | GiftsError::Unavailable(_))) => Err(error),
        })
        .await
    }

    /// The donor `id` as the pages call them, when there is one.
    async fn donor(&self, t: &I18n, id: DonorId) -> Result<Option<String>, Box<Response>> {
        Ok(self
            .donors_like(id.0.to_string())
            .await?
            .into_iter()
            .find(|line| line.id == id)
            .map(|line| called(t, line.id, &line.name)))
    }

    /// The first donors with `text` in the name, or with that number.
    async fn donors_like(&self, text: String) -> Result<Vec<DonorLine>, Box<Response>> {
        let donors = Arc::clone(&self.donors);
        let query = DonorQuery {
            text,
            names_for: names_for(&self.session),
            page: 0,
        };
        Ok(blocking(move || donors.donors(&query)).await?.lines)
    }
}

/// The library's branches and other places.
pub(crate) async fn codes(state: &AppState) -> Result<CodeLists, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    blocking(move || catalog.codes_for_new_items()).await
}

/// A refusal in words with the field it names.
pub(crate) struct Refused {
    pub(crate) text: String,
    pub(crate) field: &'static str,
}

impl Refused {
    pub(crate) fn new(t: &I18n, refusal: GiftChangeRefusal) -> Self {
        let key = refusal.message_key();
        let (text, field) = match refusal {
            GiftChangeRefusal::Invalid(refusal) => match refusal {
                GiftRefusal::TooLong(field) => {
                    let (label, name) = match field {
                        GiftField::Note => ("gift-note", "note"),
                        GiftField::Title => ("gift-title-title", "title"),
                        GiftField::Author => ("gift-title-author", "author"),
                        GiftField::Isbn => ("gift-title-isbn", "isbn"),
                        GiftField::Year => ("gift-title-year", "year"),
                    };
                    let limit = field.limit().to_string();
                    let texts = [("field", t.get(label)), ("limit", limit)];
                    let texts = texts.each_ref().map(|(name, text)| (*name, text.as_str()));
                    (t.get_texts(key, &texts), name)
                }
                GiftRefusal::NotYet => (t.get(key), "received_on"),
                GiftRefusal::ExchangeWithoutDonor => (t.get(key), "donor"),
                GiftRefusal::TitleMissing => (t.get(key), "title"),
                GiftRefusal::Copies => (t.get(key), "copies"),
            },
            GiftChangeRefusal::UnknownDonor | GiftChangeRefusal::ErasedDonor => {
                (t.get(key), "donor")
            }
            GiftChangeRefusal::UnknownBranch => (t.get(key), "branch"),
            GiftChangeRefusal::HasAccepted { titles: count }
            | GiftChangeRefusal::HasItems { items: count } => {
                (t.get_numbers(key, &[("count", u64::from(count))]), "")
            }
            GiftChangeRefusal::AlreadySent
            | GiftChangeRefusal::AlreadyOpened(_)
            | GiftChangeRefusal::UnknownEntry(_)
            | GiftChangeRefusal::UnknownTitle
            | GiftChangeRefusal::Stale
            | GiftChangeRefusal::TooManyTitles
            | GiftChangeRefusal::AlreadyAccepted
            | GiftChangeRefusal::AlreadyWaiting
            | GiftChangeRefusal::UnknownRecord
            | GiftChangeRefusal::RecordRefused
            | GiftChangeRefusal::AuthorNotInCatalog
            | GiftChangeRefusal::Items(_) => (t.get(key), ""),
        };
        Self { text, field }
    }
}

/// `response`, saying that what was sent was refused.
pub(crate) fn unprocessable(mut response: Response) -> Response {
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the list (item 27).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    /// `todas` for every entry; the ones that wait otherwise.
    #[serde(default)]
    ver: String,
    /// Only the entries of this donor.
    #[serde(default)]
    doador: Option<i64>,
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// The number of the entry just deleted.
    #[serde(default)]
    apagada: Option<i64>,
}

/// The list's address.
fn list_url(all: bool, donor: Option<DonorId>, page: usize) -> String {
    let mut query = Vec::new();
    if all {
        query.push(("ver", "todas".to_owned()));
    }
    query.extend(donor.map(|donor| ("doador", donor.0.to_string())));
    if page > 0 {
        query.push(("pagina", page.saturating_add(1).to_string()));
    }
    match serde_urlencoded::to_string(query) {
        Ok(query) if !query.is_empty() => format!("{LIST}?{query}"),
        _ => LIST.to_owned(),
    }
}

/// Where everything that came from donor `id` is, and where more is registered.
pub(crate) fn of_donor(id: DonorId) -> (String, String) {
    (
        list_url(true, Some(id), 0),
        format!("{LIST}/nova?doador={}", id.0),
    )
}

/// An entry as the pages call it: "Gift 12", "Exchange 13".
pub(crate) fn entry_name(t: &I18n, id: GiftEntryId, kind: GiftKind) -> String {
    let key = match kind {
        GiftKind::Gift => "gift-called",
        GiftKind::Exchange => "gift-called-exchange",
    };
    t.get_with(key, "number", &id.0.to_string())
}

fn row(t: &I18n, codes: &CodeLists, line: &EntryLine) -> GiftEntryRow {
    let CopyCounts {
        waiting,
        accepted,
        refused,
    } = line.copies;
    GiftEntryRow {
        href: page_of(line.id),
        name: entry_name(t, line.id, line.kind),
        received: shown(t, line.received_on),
        donor: line.donor.as_ref().map_or_else(
            || t.get("gift-anonymous"),
            |(id, name)| called(t, *id, name),
        ),
        branch: codes
            .branches
            .iter()
            .find(|branch| branch.id == line.branch)
            .map(|branch| branch.name.clone())
            .unwrap_or_default(),
        copies: [waiting, accepted, refused],
    }
}

/// `GET /equipe/aquisicao/doacoes` (item 27).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    match list_page(&state, &headers, params).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

async fn list_page(
    state: &AppState,
    headers: &HeaderMap,
    params: ListParams,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    let donor = params.doador.map(DonorId);
    let all = params.ver == "todas";
    let mut query = EntryQuery {
        waiting: !all,
        donor,
        names_for: names_for(&opened.session),
        page: params.pagina.unwrap_or(1).saturating_sub(1),
    };
    let gifts = Arc::clone(&opened.gifts);
    let (found, page, none) = blocking(move || {
        let mut found = gifts.gift_entries(&query)?;
        // A page past the end, such as after deciding the last title of one, shows the last.
        if found.lines.is_empty() && found.total > 0 {
            query.page = found.total.saturating_sub(1) / PAGE_SIZE;
            found = gifts.gift_entries(&query)?;
        }
        let page = query.page;
        let any = found.total > 0 || gifts.gift_entries(&EntryQuery::default())?.total > 0;
        Ok::<_, GiftsError>((found, page, !any))
    })
    .await?;
    let codes = codes(state).await?;
    let t = &state.inner.i18n;
    let named = match donor {
        Some(id) => opened
            .donor(t, id)
            .await?
            .map(|name| (name, crate::donors::page_of(id))),
        None => None,
    };
    let pages = found.total.div_ceil(PAGE_SIZE).max(1);
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let view = |label: &str, every: bool| GiftView {
        label: t.get(label),
        url: list_url(every, donor, 0),
        current: every == all,
    };
    Ok(render(&StaffGiftEntries {
        t,
        notices: params
            .apagada
            .map(|id| ok(t.get_with("gifts-deleted", "number", &id.to_string())))
            .into_iter()
            .collect(),
        donor: named,
        new_url: donor.map_or_else(
            || format!("{LIST}/nova"),
            |donor| format!("{LIST}/nova?doador={}", donor.0),
        ),
        views: vec![view("gifts-waiting", false), view("gifts-all", true)],
        rows: found
            .lines
            .iter()
            .map(|line| row(t, &codes, line))
            .collect(),
        none,
        count: t.get_numbers(
            "gifts-count",
            &[
                ("total", number(found.total)),
                ("page", number(page + 1)),
                ("pages", number(pages)),
            ],
        ),
        previous: (page > 0).then(|| list_url(all, donor, page - 1)),
        next: (page + 1 < pages).then(|| list_url(all, donor, page + 1)),
    }))
}

/// An entry's form as posted (item 28).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    kind: String,
    donor: String,
    /// The donor chosen among those the name typed may mean.
    chosen: Option<i64>,
    branch: String,
    received_on: String,
    note: String,
    send: String,
}

/// The donor a form names.
enum Named {
    Nobody,
    One(DonorId),
    Several(Vec<DonorLine>),
    Unknown,
}

/// The number at the start of what the form shows for a stored donor: "12", "12 · Ana".
fn numbered(text: &str) -> Option<DonorId> {
    let number = text.split_once(" · ").map_or(text, |(number, _)| number);
    number.trim().parse().ok().map(DonorId)
}

/// What the form shows for donor `id`: the number, with the name when it is known.
fn donor_field(id: DonorId, name: Option<&DonorName>) -> String {
    match name {
        Some(DonorName::Known(name)) => format!("{} · {name}", id.0),
        Some(DonorName::Patron | DonorName::Erased) | None => id.0.to_string(),
    }
}

impl Posted {
    /// The donor typed: by number, or by a name that is one donor's alone.
    async fn donor(&self, opened: &Opened) -> Result<Named, Box<Response>> {
        let typed = self.donor.trim();
        if typed.is_empty() {
            return Ok(Named::Nobody);
        }
        if let Some(donor) = self.chosen.map(DonorId).or_else(|| numbered(typed)) {
            return Ok(Named::One(donor));
        }
        let mut found = opened.donors_like(typed.to_owned()).await?;
        found.retain(|line| line.name != DonorName::Erased);
        let whole = typed.to_lowercase();
        let exact = found
            .iter()
            .filter(|line| matches!(&line.name, DonorName::Known(n) if n.to_lowercase() == whole))
            .map(|line| line.id)
            .collect::<Vec<_>>();
        Ok(match (exact.as_slice(), found.as_slice()) {
            ([one], _) => Named::One(*one),
            (_, []) => Named::Unknown,
            (_, [one]) => Named::One(one.id),
            _ => {
                found.truncate(MAX_CHOICES);
                Named::Several(found)
            }
        })
    }

    fn fields(&self, codes: &CodeLists) -> GiftEntryFields {
        GiftEntryFields {
            exchange: self.kind == GiftKind::Exchange.as_str(),
            donor: self.donor.clone(),
            branches: branches(codes, &self.branch),
            received_on: self.received_on.clone(),
            note: self.note.clone(),
        }
    }
}

/// The page of an entry being registered.
fn blank<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    fields: GiftEntryFields,
) -> StaffGiftEntry<'a> {
    StaffGiftEntry {
        t,
        csrf: &session.csrf,
        heading: t.get("gifts-new"),
        notices: Vec::new(),
        action: format!("{LIST}/nova"),
        row_version: None,
        send: sending(""),
        donor_url: None,
        fields,
        choices: Vec::new(),
        refused: "",
        unsaved: false,
        titles: None,
        papers: None,
    }
}

/// Which title of an entry's page takes the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    /// The ISBN of the next title to write down.
    Next,
    /// The first title that waits, after one was decided.
    Waiting,
    /// Neither: a refusal has it.
    Elsewhere,
}

/// The page of an entry as stored.
fn stored_page<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    codes: &CodeLists,
    stored: &StoredEntry,
    focus: Focus,
) -> StaffGiftEntry<'a> {
    let entry = &stored.entry;
    let fields = GiftEntryFields {
        exchange: entry.kind == GiftKind::Exchange,
        donor: entry
            .donor
            .map(|donor| donor_field(donor, stored.donor.as_ref()))
            .unwrap_or_default(),
        branches: branches(codes, &entry.branch.0.to_string()),
        received_on: entry.received_on.to_string(),
        note: entry.note.clone(),
    };
    let first_waiting = stored
        .titles
        .iter()
        .find(|title| title.decision == Decision::Waiting)
        .filter(|_| focus == Focus::Waiting)
        .map(|title| title.id);
    StaffGiftEntry {
        heading: entry_name(t, stored.id, entry.kind),
        action: page_of(stored.id),
        row_version: Some(stored.row_version),
        send: String::new(),
        donor_url: entry.donor.map(crate::donors::page_of),
        titles: Some(GiftTitles {
            rows: stored
                .titles
                .iter()
                .map(|title| gift_titles::row(t, stored.id, title, first_waiting))
                .collect(),
            summary: summary(t, stored),
            fields: GiftTitleFields {
                send: sending(""),
                copies: "1".to_owned(),
                lead: focus != Focus::Elsewhere && first_waiting.is_none(),
                ..GiftTitleFields::default()
            },
        }),
        papers: Some(gift_papers::offered(t, stored)),
        ..blank(t, session, fields)
    }
}

/// How many copies of the entry wait, stay and do not stay.
fn summary(t: &I18n, stored: &StoredEntry) -> String {
    let mut counts = CopyCounts::default();
    for title in &stored.titles {
        let count = match title.decision {
            Decision::Waiting => &mut counts.waiting,
            Decision::Accepted { .. } => &mut counts.accepted,
            Decision::Refused { .. } => &mut counts.refused,
        };
        *count = count.saturating_add(u32::from(title.title.copies));
    }
    if stored.titles.is_empty() {
        return t.get("gift-titles-none");
    }
    t.get_numbers(
        "gift-titles-summary",
        &[
            ("waiting", u64::from(counts.waiting)),
            ("accepted", u64::from(counts.accepted)),
            ("refused", u64::from(counts.refused)),
        ],
    )
}

/// `page` answering a refusal.
fn refusing(mut page: StaffGiftEntry<'_>, refusal: Refused) -> Response {
    page.notices = vec![refused(refusal.text)];
    page.refused = refusal.field;
    unprocessable(render(&page))
}

/// Query string of the page that registers an entry.
#[derive(Debug, Default, Deserialize)]
struct NewParams {
    /// The donor whose page led here.
    #[serde(default)]
    doador: Option<i64>,
}

/// `GET /equipe/aquisicao/doacoes/nova` (item 28).
async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NewParams>,
) -> Response {
    let prepared = async {
        let opened = open(&state, &headers)?;
        let found = match params.doador.map(DonorId) {
            Some(id) => opened
                .donors_like(id.0.to_string())
                .await?
                .into_iter()
                .find(|line| line.id == id && line.name != DonorName::Erased),
            None => None,
        };
        Ok::<_, Box<Response>>((opened, found, codes(&state).await?))
    };
    let (opened, donor, codes) = match prepared.await {
        Ok(prepared) => prepared,
        Err(response) => return *response,
    };
    // A library with one branch has nothing to choose; with more, the operator's own.
    let branch = opened.session.branch.or(match codes.branches.as_slice() {
        [only] => Some(only.id.0),
        _ => None,
    });
    let fields = GiftEntryFields {
        donor: donor
            .map(|line| donor_field(line.id, Some(&line.name)))
            .unwrap_or_default(),
        branches: branches(
            &codes,
            &branch.map(|branch| branch.to_string()).unwrap_or_default(),
        ),
        received_on: today(&state).to_string(),
        ..GiftEntryFields::default()
    };
    render(&blank(&state.inner.i18n, &opened.session, fields))
}

/// What a form that is not an entry yet answers.
enum Unread {
    Refused(Refused),
    /// The name typed may be any of these donors.
    Several(Vec<GiftDonorChoice>),
}

/// The entry `posted` describes.
async fn entry_of(
    t: &I18n,
    opened: &Opened,
    posted: &Posted,
) -> Result<Result<GiftEntry, Unread>, Box<Response>> {
    let refuse = |key: &str, field| {
        Ok(Err(Unread::Refused(Refused {
            text: t.get(key),
            field,
        })))
    };
    let Some(kind) = GiftKind::from_name(&posted.kind) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    let donor = match posted.donor(opened).await? {
        Named::Nobody => None,
        Named::One(donor) => Some(donor),
        Named::Unknown => return refuse("gift-error-donor-unknown", "donor"),
        Named::Several(lines) => {
            let choices = lines.iter().map(|line| choice(t, line)).collect();
            return Ok(Err(Unread::Several(choices)));
        }
    };
    let Ok(branch) = posted.branch.trim().parse().map(BranchId) else {
        return refuse("gift-error-branch", "branch");
    };
    let Ok(received_on) = posted.received_on.trim().parse::<Date>() else {
        return refuse("gift-error-day", "received_on");
    };
    Ok(Ok(GiftEntry {
        kind,
        donor,
        branch,
        received_on,
        note: posted.note.clone(),
    }))
}

fn choice(t: &I18n, line: &DonorLine) -> GiftDonorChoice {
    let texts = [
        ("name", called(t, line.id, &line.name)),
        ("kind", kind_text(t, line.kind)),
        ("number", line.id.0.to_string()),
    ];
    let texts = texts.each_ref().map(|(name, text)| (*name, text.as_str()));
    GiftDonorChoice {
        id: line.id.0,
        label: t.get_texts("gift-donor-choice", &texts),
    }
}

/// `page`, with what was typed, answering why it is not saved.
fn unread(t: &I18n, mut page: StaffGiftEntry<'_>, unread: Unread) -> Response {
    let refusal = match unread {
        Unread::Refused(refusal) => refusal,
        Unread::Several(choices) => {
            page.choices = choices;
            Refused {
                text: t.get("gift-error-donor-several"),
                field: "donor",
            }
        }
    };
    refusing(page, refusal)
}

/// `POST /equipe/aquisicao/doacoes/nova` (item 28).
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    match created(&state, &headers, &posted).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

async fn created(
    state: &AppState,
    headers: &HeaderMap,
    posted: &Posted,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    opened.sent_here(&posted.csrf)?;
    let t = &state.inner.i18n;
    let refusal = match entry_of(t, &opened, posted).await? {
        Ok(entry) => {
            let command = GiftCommand::Create {
                entry,
                today: today(state),
                send: SendId::parse(&posted.send),
            };
            match opened.change(command).await? {
                Ok(output) => {
                    return Ok(Redirect::to(&page_of(output.entry())).into_response());
                }
                // The same form sent twice opens the entry the first one made.
                Err(GiftChangeRefusal::AlreadyOpened(id)) => {
                    return Ok(Redirect::to(&page_of(id)).into_response());
                }
                Err(refusal) => Unread::Refused(Refused::new(t, refusal)),
            }
        }
        Err(refusal) => refusal,
    };
    let mut page = blank(t, &opened.session, posted.fields(&codes(state).await?));
    page.send = sending(&posted.send);
    page.unsaved = true;
    Ok(unread(t, page, refusal))
}

/// Query string of an entry's page: what was just done.
#[derive(Debug, Default, Deserialize)]
struct PageParams {
    #[serde(default)]
    salvo: Option<String>,
    /// A title written down.
    #[serde(default)]
    incluido: Option<i64>,
    /// A title decided.
    #[serde(default)]
    decidido: Option<i64>,
    #[serde(default)]
    retirado: Option<String>,
}

/// `GET /equipe/aquisicao/doacoes/{id}` (item 29).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let read = async {
        let opened = open(&state, &headers)?;
        let stored = opened.entry(GiftEntryId(id)).await?;
        Ok::<_, Box<Response>>((opened, stored, codes(&state).await?))
    };
    let (opened, stored, codes) = match read.await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let focus = if params.decidido.is_some() {
        Focus::Waiting
    } else {
        Focus::Next
    };
    let mut page = stored_page(t, &opened.session, &codes, &stored, focus);
    let title = |id: i64| {
        stored
            .titles
            .iter()
            .find(|title| title.id == GiftTitleId(id))
    };
    let done = if let Some(title) = params.incluido.and_then(title) {
        Some(t.get_with("gift-title-added", "title", &title.title.title))
    } else if let Some(title) = params.decidido.and_then(title) {
        let decision = gift_titles::decision_text(t, &title.decision);
        let texts = [
            ("title", title.title.title.as_str()),
            ("decision", &decision),
        ];
        Some(t.get_texts("gift-title-decided", &texts))
    } else if params.retirado.is_some() {
        Some(t.get("gift-title-removed"))
    } else {
        params.salvo.is_some().then(|| t.get("gift-saved"))
    };
    page.notices.extend(done.map(ok));
    render(&page)
}

/// `POST /equipe/aquisicao/doacoes/{id}` (item 28).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    match saved(&state, &headers, GiftEntryId(id), &posted).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

async fn saved(
    state: &AppState,
    headers: &HeaderMap,
    id: GiftEntryId,
    posted: &Posted,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    opened.sent_here(&posted.csrf)?;
    let Some(row_version) = posted.row_version else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    let t = &state.inner.i18n;
    let refusal = match entry_of(t, &opened, posted).await? {
        Ok(entry) => {
            let command = GiftCommand::Edit {
                id,
                row_version,
                entry,
                today: today(state),
            };
            match opened.change(command).await? {
                Ok(_) => {
                    let page = format!("{}?salvo=1", page_of(id));
                    return Ok(Redirect::to(&page).into_response());
                }
                Err(refusal) => Unread::Refused(Refused::new(t, refusal)),
            }
        }
        Err(refusal) => refusal,
    };
    let stored = opened.entry(id).await?;
    let codes = codes(state).await?;
    let mut page = stored_page(t, &opened.session, &codes, &stored, Focus::Elsewhere);
    // What was typed stays, with the version it was typed over, so sending it again does not
    // write over someone else's change.
    page.fields = posted.fields(&codes);
    page.row_version = Some(row_version);
    page.unsaved = true;
    Ok(unread(t, page, refusal))
}

/// The page of entry `id` with a title that was not written down: what was typed stays in
/// its form.
pub(crate) async fn title_refused(
    state: &AppState,
    opened: &Opened,
    id: GiftEntryId,
    fields: GiftTitleFields,
    refusal: Refused,
) -> Result<Response, Box<Response>> {
    let stored = opened.entry(id).await?;
    let codes = codes(state).await?;
    let t = &state.inner.i18n;
    let mut page = stored_page(t, &opened.session, &codes, &stored, Focus::Elsewhere);
    if let Some(titles) = page.titles.as_mut() {
        titles.fields = GiftTitleFields {
            refused: refusal.field,
            ..fields
        };
    }
    page.notices = vec![refused(refusal.text)];
    Ok(unprocessable(render(&page)))
}

/// A form with only the version read.
#[derive(Debug, Deserialize)]
pub(crate) struct Versioned {
    #[serde(default)]
    pub(crate) csrf: String,
    pub(crate) row_version: i64,
}

/// `POST /equipe/aquisicao/doacoes/{id}/apagar` (item 23).
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Versioned>,
) -> Response {
    let id = GiftEntryId(id);
    let deleted = async {
        let opened = open(&state, &headers)?;
        opened.sent_here(&posted.csrf)?;
        let command = GiftCommand::Delete {
            id,
            row_version: posted.row_version,
        };
        let Err(refusal) = opened.change(command).await? else {
            return Ok(Redirect::to(&format!("{LIST}?apagada={}", id.0)).into_response());
        };
        let stored = opened.entry(id).await?;
        let codes = codes(&state).await?;
        let t = &state.inner.i18n;
        let page = stored_page(t, &opened.session, &codes, &stored, Focus::Elsewhere);
        Ok::<_, Box<Response>>(refusing(page, Refused::new(t, refusal)))
    };
    match deleted.await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

/// A choice of a list of radio buttons or of a `<select>`.
pub(crate) fn option(value: &str, label: String) -> ContentChoice {
    ContentChoice {
        value: value.to_owned(),
        label,
        selected: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_donor_is_read_back_from_what_the_form_shows() {
        let name = DonorName::Known("Ana · Fictícia".to_owned());
        for shown in [
            donor_field(DonorId(12), Some(&name)),
            donor_field(DonorId(12), Some(&DonorName::Patron)),
            " 12 ".to_owned(),
        ] {
            assert_eq!(numbered(&shown), Some(DonorId(12)), "{shown}");
        }
        assert_eq!(numbered("Ana Fictícia"), None);
        assert_eq!(numbered("3 Irmãos"), None);
    }

    #[test]
    fn the_list_keeps_its_view_and_donor_from_page_to_page() {
        assert_eq!(list_url(false, None, 0), LIST);
        assert_eq!(
            list_url(true, Some(DonorId(7)), 1),
            format!("{LIST}?ver=todas&doador=7&pagina=2")
        );
    }
}
