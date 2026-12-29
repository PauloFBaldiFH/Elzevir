// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of an entry without a purchase (docs/specs/acquisitions/gifts.md, items 20,
//! 21, 23, 29 and 30): written down on the entry's page, and each corrected, refused, put
//! back or taken out on its own.

use std::sync::Arc;

use axum::Form;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::accounts::SendId;
use elzevir_app::gifts::{
    Decision, GiftChangeRefusal, GiftCommand, GiftEntryId, GiftOutput, GiftTitleId, StoredEntry,
    StoredTitle,
};
use elzevir_app::listing::{CatalogListing, ScanCode, scanned_isbn};
use elzevir_domain::acquisitions::gift::{Destination, GiftTitle};
use elzevir_web_templates::{GiftTitleFields, GiftTitleRow, GiftTitleState, I18n, StaffGiftTitle};
use serde::Deserialize;

use crate::circulation::refused;
use crate::gifts::{
    Opened, Refused, Versioned, entry_name, open, option, page_of, title_refused, unprocessable,
};
use crate::patrons::{shown, today};
use crate::security::sending;
use crate::{AppState, gift_accept, render};

/// The addresses of the titles.
pub(crate) fn routes() -> Router<AppState> {
    const TITLE: &str = "/equipe/aquisicao/doacoes/{id}/titulos/{title}";
    Router::new()
        .route("/equipe/aquisicao/doacoes/{id}/titulos", post(add))
        .route(
            "/equipe/aquisicao/doacoes/{id}/titulos/{title}",
            get(show).post(save),
        )
        .route(&format!("{TITLE}/aceitar"), post(gift_accept::accept))
        .route(&format!("{TITLE}/recusar"), post(refuse))
        .route(&format!("{TITLE}/reabrir"), post(reopen))
        .route(&format!("{TITLE}/retirar"), post(remove))
}

/// The page of title `title` of entry `entry`.
pub(crate) fn title_page_of(entry: GiftEntryId, title: GiftTitleId) -> String {
    format!("{}/titulos/{}", page_of(entry), title.0)
}

pub(crate) fn destination_text(t: &I18n, destination: Destination) -> String {
    t.get(match destination {
        Destination::Returned => "gift-destination-returned",
        Destination::PassedOn => "gift-destination-passed-on",
        Destination::Discarded => "gift-destination-discarded",
    })
}

/// What became of a title, in words.
pub(crate) fn decision_text(t: &I18n, decision: &Decision) -> String {
    match decision {
        Decision::Waiting => t.get("gift-decision-waiting"),
        Decision::Accepted { items, on, .. } => t.get_texts(
            "gift-decision-accepted",
            &[
                ("day", &shown(t, *on)),
                (
                    "items",
                    &t.get_numbers("gift-decision-items", &[("count", u64::from(*items))]),
                ),
            ],
        ),
        Decision::Refused { destination, on } => t.get_texts(
            "gift-decision-refused",
            &[
                ("day", &shown(t, *on)),
                ("destination", &destination_text(t, *destination)),
            ],
        ),
    }
}

/// A title as the entry's page lists it.
pub(crate) fn row(
    t: &I18n,
    entry: GiftEntryId,
    stored: &StoredTitle,
    focused: Option<GiftTitleId>,
) -> GiftTitleRow {
    let title = &stored.title;
    GiftTitleRow {
        id: stored.id.0,
        href: title_page_of(entry, stored.id),
        title: title.title.clone(),
        detail: [&title.author, &title.year, &title.isbn]
            .into_iter()
            .filter(|text| !text.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · "),
        copies: title.copies,
        decision: decision_text(t, &stored.decision),
        waiting: stored.decision == Decision::Waiting,
        focused: focused == Some(stored.id),
    }
}

/// A title's form as posted (item 20).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    /// The name of this sending of a new title's form (orders.md, item 29).
    send: String,
    isbn: String,
    title: String,
    author: String,
    year: String,
    copies: String,
}

impl Posted {
    /// The title typed; a number of copies that is not one is refused as none.
    fn title(&self) -> GiftTitle {
        GiftTitle {
            title: self.title.clone(),
            author: self.author.clone(),
            isbn: self.isbn.clone(),
            year: self.year.clone(),
            copies: self.copies.trim().parse().unwrap_or(0),
        }
    }

    fn fields(&self) -> GiftTitleFields {
        GiftTitleFields {
            send: match self.row_version {
                Some(_) => String::new(),
                None => sending(&self.send),
            },
            isbn: self.isbn.clone(),
            title: self.title.clone(),
            author: self.author.clone(),
            year: self.year.clone(),
            copies: self.copies.clone(),
            ..GiftTitleFields::default()
        }
    }
}

/// The title, author and year of the record with the ISBN `isbn`, read from the catalog
/// itself: one accepted a moment ago may not be in the index yet.
fn described(listing: &dyn CatalogListing, isbn: &str) -> Option<GiftTitle> {
    let owner = listing.scanned(ScanCode::Isbn(isbn)).ok()??;
    let family = listing.families(&[owner.head]).ok()?.into_iter().next()?;
    family.works.into_iter().find_map(|work| {
        let instance = work
            .instances
            .into_iter()
            .find(|instance| instance.id == owner.instance)?;
        Some(GiftTitle {
            title: instance.title,
            author: work
                .main_contributor
                .map(|(_, name)| name)
                .unwrap_or_default(),
            isbn: isbn.to_owned(),
            year: instance.date.unwrap_or_default(),
            copies: 1,
        })
    })
}

/// What an ISBN read with nothing else typed says (item 29): the title of the record that
/// has it, or why there is none.
async fn scanned(state: &AppState, posted: &Posted) -> Result<GiftTitle, &'static str> {
    let isbn = scanned_isbn(&posted.isbn).ok_or("gift-error-isbn")?;
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let found = tokio::task::spawn_blocking(move || described(listing.as_ref(), &isbn)).await;
    let found = found.ok().flatten().ok_or("gift-error-isbn-new")?;
    let short = |text: String, most: usize| text.chars().take(most).collect::<String>();
    Ok(GiftTitle {
        // A record's title may be longer than an entry's.
        title: short(found.title, elzevir_domain::acquisitions::gift::MAX_TITLE),
        author: short(found.author, elzevir_domain::acquisitions::gift::MAX_AUTHOR),
        year: short(found.year, elzevir_domain::acquisitions::gift::MAX_SHORT),
        isbn: posted.isbn.trim().to_owned(),
        copies: posted.title().copies,
    })
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos` (item 29).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    match added(&state, &headers, GiftEntryId(id), &posted).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

async fn added(
    state: &AppState,
    headers: &HeaderMap,
    entry: GiftEntryId,
    posted: &Posted,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    opened.sent_here(&posted.csrf)?;
    let t = &state.inner.i18n;
    let only_isbn = posted.title.trim().is_empty() && !posted.isbn.trim().is_empty();
    let title = if only_isbn {
        scanned(state, posted).await
    } else {
        Ok(posted.title())
    };
    let refusal = match title {
        Ok(title) => match opened
            .change(GiftCommand::AddTitle {
                entry,
                title,
                send: SendId::parse(&posted.send),
            })
            .await?
        {
            Ok(GiftOutput::TitleSaved(_, title)) => {
                let page = format!("{}?incluido={}", page_of(entry), title.0);
                return Ok(Redirect::to(&page).into_response());
            }
            Ok(_) => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
            // The same form sent twice: the title is already there.
            Err(GiftChangeRefusal::AlreadySent) => {
                return Ok(Redirect::to(&page_of(entry)).into_response());
            }
            Err(refusal) => Refused::new(t, refusal),
        },
        Err(key) => Refused {
            text: t.get(key),
            field: "title",
        },
    };
    title_refused(state, &opened, entry, posted.fields(), refusal).await
}

/// The entry and the title of a page; the answer that ends the request when either is
/// unknown.
pub(crate) async fn read(
    opened: &Opened,
    entry: GiftEntryId,
    title: GiftTitleId,
) -> Result<(StoredEntry, StoredTitle), Box<Response>> {
    let mut stored = opened.entry(entry).await?;
    let at = stored.titles.iter().position(|found| found.id == title);
    let Some(at) = at else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let title = stored.titles.swap_remove(at);
    Ok((stored, title))
}

/// The page of a title as stored (item 30).
pub(crate) fn page<'a>(
    t: &'a I18n,
    opened: &'a Opened,
    entry: &StoredEntry,
    stored: &StoredTitle,
) -> StaffGiftTitle<'a> {
    let title = &stored.title;
    let (state, record) = match stored.decision {
        Decision::Waiting => (GiftTitleState::Waiting, None),
        Decision::Refused { .. } => (GiftTitleState::Refused, None),
        Decision::Accepted { items: 0, .. } => (GiftTitleState::Emptied, None),
        Decision::Accepted { instance, .. } => (GiftTitleState::Accepted, instance),
    };
    StaffGiftTitle {
        t,
        csrf: &opened.session.csrf,
        entry: (page_of(entry.id), entry_name(t, entry.id, entry.entry.kind)),
        heading: title.title.clone(),
        notices: Vec::new(),
        action: title_page_of(entry.id, stored.id),
        row_version: stored.row_version,
        state,
        accept: None,
        decision: decision_text(t, &stored.decision),
        record: record.map(|id| format!("/equipe/acervo/instancia/{}/exemplares", id.0)),
        fields: GiftTitleFields {
            isbn: title.isbn.clone(),
            title: title.title.clone(),
            author: title.author.clone(),
            year: title.year.clone(),
            copies: title.copies.to_string(),
            ..GiftTitleFields::default()
        },
        destinations: Destination::ALL
            .into_iter()
            .map(|place| option(place.as_str(), destination_text(t, place)))
            .collect(),
        no_destination: false,
        unsaved: false,
    }
}

/// `GET /equipe/aquisicao/doacoes/{id}/titulos/{title}` (item 30).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Query(asked): Query<gift_accept::Choosing>,
) -> Response {
    let shown = async {
        let opened = open(&state, &headers)?;
        let (entry, stored) = read(&opened, GiftEntryId(entry), GiftTitleId(title)).await?;
        let t = &state.inner.i18n;
        let mut page = page(t, &opened, &entry, &stored);
        if !matches!(stored.decision, Decision::Accepted { .. }) {
            let (accept, notice) =
                gift_accept::offer(&state, &opened, &entry, &stored, asked).await?;
            page.accept = Some(accept);
            page.notices.extend(notice.map(|key| refused(t.get(key))));
        }
        Ok::<_, Box<Response>>(render(&page))
    };
    shown.await.unwrap_or_else(|response| *response)
}

/// Sends `command`: back to the entry with `done` in the address, or the title's page with
/// the refusal and, in its form, what was typed.
async fn change(
    state: &AppState,
    opened: &Opened,
    command: GiftCommand,
    (entry, title): (GiftEntryId, GiftTitleId),
    (done, typed): (&str, Option<&Posted>),
) -> Result<Response, Box<Response>> {
    let Err(refusal) = opened.change(command).await? else {
        return Ok(Redirect::to(&format!("{}?{done}", page_of(entry))).into_response());
    };
    refuse_page(state, opened, (entry, title), typed, refusal).await
}

async fn refuse_page(
    state: &AppState,
    opened: &Opened,
    (entry, title): (GiftEntryId, GiftTitleId),
    typed: Option<&Posted>,
    refusal: GiftChangeRefusal,
) -> Result<Response, Box<Response>> {
    let t = &state.inner.i18n;
    let (entry, stored) = read(opened, entry, title).await?;
    let mut page = page(t, opened, &entry, &stored);
    let refusal = Refused::new(t, refusal);
    page.notices = vec![refused(refusal.text)];
    if let Some(typed) = typed {
        page.fields = GiftTitleFields {
            refused: refusal.field,
            ..typed.fields()
        };
        page.unsaved = true;
        if let Some(row_version) = typed.row_version {
            page.row_version = row_version;
        }
    }
    Ok(unprocessable(render(&page)))
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos/{title}` (item 20).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Form(posted): Form<Posted>,
) -> Response {
    let (entry, id) = (GiftEntryId(entry), GiftTitleId(title));
    let saved = async {
        let opened = open(&state, &headers)?;
        opened.sent_here(&posted.csrf)?;
        let Some(row_version) = posted.row_version else {
            return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
        };
        let command = GiftCommand::EditTitle {
            entry,
            id,
            row_version,
            title: posted.title(),
        };
        let done = ("salvo=1", Some(&posted));
        change(&state, &opened, command, (entry, id), done).await
    };
    saved.await.unwrap_or_else(|response| *response)
}

/// The refusal of a title as posted (item 21).
#[derive(Debug, Deserialize)]
struct Refusing {
    #[serde(default)]
    csrf: String,
    row_version: i64,
    #[serde(default)]
    destination: String,
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos/{title}/recusar` (item 21).
async fn refuse(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Form(posted): Form<Refusing>,
) -> Response {
    let (entry, id) = (GiftEntryId(entry), GiftTitleId(title));
    let refused_title = async {
        let opened = open(&state, &headers)?;
        opened.sent_here(&posted.csrf)?;
        let Some(destination) = Destination::from_name(&posted.destination) else {
            let t = &state.inner.i18n;
            let (entry, stored) = read(&opened, entry, id).await?;
            let mut page = page(t, &opened, &entry, &stored);
            page.notices = vec![refused(t.get("gift-error-destination"))];
            page.no_destination = true;
            return Ok(unprocessable(render(&page)));
        };
        let command = GiftCommand::Refuse {
            entry,
            id,
            row_version: posted.row_version,
            destination,
            today: today(&state),
        };
        let done = format!("decidido={}", id.0);
        change(&state, &opened, command, (entry, id), (&done, None)).await
    };
    refused_title.await.unwrap_or_else(|response| *response)
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos/{title}/reabrir` (item 23).
async fn reopen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Form(posted): Form<Versioned>,
) -> Response {
    let (entry, id) = (GiftEntryId(entry), GiftTitleId(title));
    let reopened = async {
        let opened = open(&state, &headers)?;
        opened.sent_here(&posted.csrf)?;
        let command = GiftCommand::Reopen {
            entry,
            id,
            row_version: posted.row_version,
        };
        match opened.change(command).await? {
            Ok(_) => Ok(Redirect::to(&title_page_of(entry, id)).into_response()),
            Err(refusal) => refuse_page(&state, &opened, (entry, id), None, refusal).await,
        }
    };
    reopened
        .await
        .unwrap_or_else(|response: Box<Response>| *response)
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos/{title}/retirar` (item 20).
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Form(posted): Form<Versioned>,
) -> Response {
    let (entry, id) = (GiftEntryId(entry), GiftTitleId(title));
    let removed = async {
        let opened = open(&state, &headers)?;
        opened.sent_here(&posted.csrf)?;
        let command = GiftCommand::RemoveTitle {
            entry,
            id,
            row_version: posted.row_version,
        };
        change(&state, &opened, command, (entry, id), ("retirado=1", None)).await
    };
    removed.await.unwrap_or_else(|response| *response)
}
