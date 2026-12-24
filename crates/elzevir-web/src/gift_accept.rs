// SPDX-License-Identifier: GPL-3.0-or-later
//! Accepting a title of an entry without a purchase (docs/specs/acquisitions/gifts.md,
//! items 22 and 31): its record, found, brought from a source or typed as for an order
//! line, and the place of the Items it makes.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::gifts::{
    Acceptance, AcceptedAs, Decision, GiftChangeRefusal, GiftCommand, GiftEntryId, GiftOutput,
    GiftTitleId, ItemPlace, StoredEntry, StoredTitle,
};
use elzevir_app::listing::scanned_isbn;
use elzevir_app::source_servers::ServerId;
use elzevir_domain::acquisitions::gift::{GiftRefusal, GiftTitle};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{
    GiftAccept, GiftAcceptForm, GiftRecord, GiftSearch, I18n, OrderLineDuplicate,
};
use serde::Deserialize;

use crate::circulation::refused;
use crate::gift_titles::{page, read, title_page_of};
use crate::gifts::{Opened, Refused, blocking, codes, open, page_of, unprocessable};
use crate::order_line_items::{self, ItemsTyped};
use crate::order_line_record::{TypedRecord, duplicates, field_of};
use crate::order_line_source::{self, Asked};
use crate::patrons::today;
use crate::{AppState, render};

/// Most fields the form may post.
const MAX_FIELDS: usize = 30;

/// The longest search kept.
const MAX_SEARCH_CHARS: usize = 200;

/// What the title's page is asked about its record.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Choosing {
    /// The words searched.
    busca: Option<String>,
    /// The source asked, and its page.
    fonte: Option<i64>,
    pagina: Option<u32>,
    /// Whether the source itself is asked, not the answer kept.
    denovo: Option<String>,
    /// The record chosen.
    registro: Option<i64>,
    /// The draft chosen.
    rascunho: Option<String>,
    /// Whether the record is typed.
    novo: Option<String>,
}

/// Where the record of an accepted title comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Described {
    /// The catalog has it.
    Stored(InstanceId),
    /// A source describes it: the key of the draft.
    Draft(String),
    /// It is typed.
    Typed(TypedRecord),
}

/// The form as it starts or was posted.
#[derive(Debug)]
struct Accepting {
    described: Described,
    accepted: String,
    items: ItemsTyped,
    /// Whether "Create anyway" was chosen over the records it may repeat.
    confirmed: bool,
}

/// The fields of the record to type, from what was written down.
fn typed_from(title: &GiftTitle) -> TypedRecord {
    let mut typed = TypedRecord::default();
    for (name, value) in [
        ("title", &title.title),
        ("author", &title.author),
        ("isbn", &title.isbn),
        ("year", &title.year),
    ] {
        typed.read(name, value);
    }
    typed
}

/// What the page of a title still to decide offers to accept it (item 31): the search for
/// its record or, once there is one, the form; and why the draft chosen is not there.
pub(crate) async fn offer(
    state: &AppState,
    opened: &Opened,
    entry: &StoredEntry,
    stored: &StoredTitle,
    asked: Choosing,
) -> Result<(GiftAccept, Option<&'static str>), Box<Response>> {
    let mut expired = None;
    let described = if let Some(id) = asked.registro {
        Some(Described::Stored(InstanceId(id)))
    } else if asked.novo.is_some() {
        Some(Described::Typed(typed_from(&stored.title)))
    } else if let Some(key) = asked.rascunho {
        let found = order_line_source::shown(state, &key).is_some();
        expired = (!found).then_some("draft-expired");
        found.then_some(Described::Draft(key))
    } else {
        None
    };
    let described = if let Some(described) = described {
        described
    } else {
        let action = title_page_of(entry.id, stored.id);
        let words = asked.busca.unwrap_or_else(|| {
            scanned_isbn(&stored.title.isbn).unwrap_or_else(|| stored.title.title.clone())
        });
        let words: String = words.trim().chars().take(MAX_SEARCH_CHARS).collect();
        let source = Asked {
            source: asked.fonte.map(ServerId),
            page: asked.pagina,
            again: asked.denovo.is_some(),
            suggestion: None,
        };
        let waits = stored.decision == Decision::Waiting;
        let found = order_line_source::look(
            state,
            opened.session.identity.id,
            &action,
            &words,
            source,
            waits,
        )
        .await
        .map_err(|()| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))?;
        let Some(record) = found.only else {
            let search = GiftSearch {
                type_url: format!("{action}?novo=1"),
                action,
                words,
                choices: found.choices,
                sources: found.sources,
            };
            return Ok((GiftAccept::Search(search), expired));
        };
        Described::Stored(record)
    };
    let gifts = Arc::clone(&opened.gifts);
    let id = entry.id;
    let place = blocking(move || gifts.last_place(id))
        .await?
        .unwrap_or(ItemPlace {
            branch: entry.entry.branch,
            policy: None,
            location: None,
            collection: None,
        });
    let accepting = Accepting {
        described,
        accepted: stored.title.copies.to_string(),
        items: ItemsTyped::at(place),
        confirmed: false,
    };
    let form = form(state, (entry.id, stored), &accepting, Vec::new()).await?;
    Ok((GiftAccept::Form(Box::new(form)), expired))
}

/// The record `id` as the form names it; the answer that ends the request when the catalog
/// does not have it.
async fn record(state: &AppState, id: InstanceId) -> Result<GiftRecord, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Some(view) = blocking(move || catalog.instance(id)).await? else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(GiftRecord {
        id: id.0,
        title: view.title,
        detail: [view.publisher, view.date]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        url: format!("/equipe/acervo/instancia/{}/exemplares", id.0),
    })
}

/// The form of `accepting`, with the stored records its new one may repeat.
async fn form(
    state: &AppState,
    (entry, stored): (GiftEntryId, &StoredTitle),
    accepting: &Accepting,
    duplicates: Vec<OrderLineDuplicate>,
) -> Result<GiftAcceptForm, Box<Response>> {
    let t = &state.inner.i18n;
    let page = title_page_of(entry, stored.id);
    let (mut known, mut facts, mut draft, mut inputs) = (None, Vec::new(), None, None);
    match &accepting.described {
        Described::Stored(id) => {
            known = Some(record(state, *id).await?);
            if let Some(lines) = &state.order_lines {
                facts = order_line_source::held(state, lines, *id).await;
            }
        }
        Described::Draft(key) => draft = order_line_source::shown(state, key),
        Described::Typed(typed) => inputs = Some(typed.inputs(t)),
    }
    let codes = codes(state).await?;
    let auto_barcode = crate::catalog_settings::auto_barcode(state).await?;
    let typed = &accepting.items;
    let mut items = order_line_items::fields(t, &codes, typed, (0, None), auto_barcode);
    items.title = t.get("gift-accept-items");
    items.hint = t.get("gift-accept-items-hint");
    if duplicates.is_empty() {
        items.lead = typed.lead();
    }
    let words = [("busca", stored.title.title.as_str())];
    // Encoding pairs of text never fails.
    let words = serde_urlencoded::to_string(words).unwrap_or_default();
    Ok(GiftAcceptForm {
        action: format!("{page}/aceitar"),
        other_url: format!("{page}?{words}"),
        row_version: stored.row_version,
        record: known,
        facts,
        draft,
        inputs,
        accepted: accepting.accepted.clone(),
        came: stored.title.copies,
        items,
        duplicates,
        confirmed: accepting.confirmed,
        refused_field: "",
        unsaved: false,
    })
}

/// The form as posted.
struct Posted {
    csrf: String,
    row_version: i64,
    accepting: Accepting,
}

impl Posted {
    /// The fields as posted; `None` for a form that is not the page's.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        if pairs.len() > MAX_FIELDS {
            return None;
        }
        let (mut csrf, mut accepted) = (String::new(), String::new());
        let (mut row_version, mut stored, mut draft) = (None, None, None);
        let (mut typed, mut items) = (TypedRecord::default(), ItemsTyped::default());
        let (mut new, mut confirmed) = (false, false);
        for (name, value) in pairs {
            if typed.read(&name, &value) || items.read(&name, &value) {
                continue;
            }
            match name.as_str() {
                "csrf" => csrf = value,
                "accepted" => accepted = value,
                "row_version" => row_version = value.parse().ok(),
                "record" => stored = value.parse().ok().map(InstanceId),
                "rascunho" => draft = Some(value),
                "novo" => new = true,
                "confirmed" => confirmed = true,
                _ => {}
            }
        }
        let described = match (stored, draft, new) {
            (Some(id), _, _) => Described::Stored(id),
            (None, Some(key), _) => Described::Draft(key),
            (None, None, true) => Described::Typed(typed),
            (None, None, false) => return None,
        };
        Some(Self {
            csrf,
            row_version: row_version?,
            accepting: Accepting {
                described,
                accepted,
                items,
                confirmed,
            },
        })
    }
}

/// Why a title was not accepted.
enum Unaccepted {
    /// The form or the writer refused it.
    Refused(Refused),
    /// Its new record may repeat these.
    Repeats(Vec<OrderLineDuplicate>),
}

impl Unaccepted {
    fn new(t: &I18n, key: &str, field: &'static str) -> Self {
        let text = t.get(key);
        Self::Refused(Refused { text, field })
    }
}

/// The acceptance the form asks for.
async fn acceptance(
    state: &AppState,
    entry: GiftEntryId,
    title: GiftTitleId,
    posted: &Posted,
) -> Result<Acceptance, Unaccepted> {
    let t = &state.inner.i18n;
    let accepting = &posted.accepting;
    let new = match &accepting.described {
        Described::Stored(_) => None,
        Described::Draft(key) => Some(
            order_line_source::record(state, key)
                .ok_or_else(|| Unaccepted::new(t, "draft-expired", ""))?,
        ),
        Described::Typed(typed) => Some(typed.short().record().map_err(|errors| {
            errors.first().map_or_else(
                || Unaccepted::new(t, "order-line-error-record-refused", ""),
                |error| Unaccepted::new(t, error.message_key, field_of(error)),
            )
        })?),
    };
    let accepted = accepting.accepted.trim().parse().map_err(|_| {
        let refusal = GiftChangeRefusal::Invalid(GiftRefusal::Copies);
        Unaccepted::new(t, refusal.message_key(), "accepted")
    })?;
    // When the catalog settings cannot be read the file's format numbers the Items; the
    // writer still refuses a barcode another Item has.
    let auto_barcode = crate::catalog_settings::auto_barcode(state)
        .await
        .unwrap_or(state.inner.config.auto_barcode);
    let copies = accepting
        .items
        .copies(auto_barcode, today(state))
        .and_then(|copies| copies.ok_or("item_branch"))
        .map_err(|field| Unaccepted::new(t, "receive-items-required", field))?;
    let record = match (new, &accepting.described) {
        (Some(new), _) => {
            if !accepting.confirmed {
                let form = format!("{}?registro=", title_page_of(entry, title));
                let found = duplicates(state, new.clone(), &form).await;
                if !found.is_empty() {
                    return Err(Unaccepted::Repeats(found));
                }
            }
            AcceptedAs::New(Box::new(new))
        }
        (None, Described::Stored(id)) => AcceptedAs::Stored(*id),
        (None, Described::Draft(_) | Described::Typed(_)) => {
            return Err(Unaccepted::new(t, "order-line-error-record-refused", ""));
        }
    };
    Ok(Acceptance {
        title,
        row_version: posted.row_version,
        record,
        accepted,
        copies,
        today: today(state),
    })
}

/// `POST /equipe/aquisicao/doacoes/{id}/titulos/{title}/aceitar` (items 22 and 31).
pub(crate) async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((entry, title)): Path<(i64, i64)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let ids = (GiftEntryId(entry), GiftTitleId(title));
    accepted(&state, &headers, ids, pairs)
        .await
        .unwrap_or_else(|response| *response)
}

async fn accepted(
    state: &AppState,
    headers: &HeaderMap,
    (entry, title): (GiftEntryId, GiftTitleId),
    pairs: Vec<(String, String)>,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    let Some(posted) = Posted::read(pairs) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    opened.sent_here(&posted.csrf)?;
    let t = &state.inner.i18n;
    let unaccepted = match acceptance(state, entry, title, &posted).await {
        Ok(acceptance) => {
            let acceptance = Box::new(acceptance);
            match opened
                .change(GiftCommand::Accept { entry, acceptance })
                .await?
            {
                Ok(GiftOutput::Accepted(_)) => {
                    let page = format!("{}?decidido={}", page_of(entry), title.0);
                    return Ok(Redirect::to(&page).into_response());
                }
                Ok(_) => return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
                Err(refusal) => Unaccepted::Refused(change_refused(t, refusal)),
            }
        }
        Err(unaccepted) => unaccepted,
    };
    refuse(state, &opened, (entry, title), posted, unaccepted).await
}

/// A refusal of the writer, with the field of this form it names.
fn change_refused(t: &I18n, refusal: GiftChangeRefusal) -> Refused {
    let field = match refusal {
        GiftChangeRefusal::Items(items) => order_line_items::refused_field(items),
        GiftChangeRefusal::Invalid(GiftRefusal::Copies) => "accepted",
        _ => "",
    };
    Refused {
        field,
        ..Refused::new(t, refusal)
    }
}

/// The title's page again, with what was typed and why it was not accepted.
async fn refuse(
    state: &AppState,
    opened: &Opened,
    (entry, title): (GiftEntryId, GiftTitleId),
    posted: Posted,
    unaccepted: Unaccepted,
) -> Result<Response, Box<Response>> {
    let (entry, stored) = read(opened, entry, title).await?;
    let mut page = page(&state.inner.i18n, opened, &entry, &stored);
    let (refusal, repeats) = match unaccepted {
        Unaccepted::Refused(refusal) => (Some(refusal), Vec::new()),
        Unaccepted::Repeats(repeats) => (None, repeats),
    };
    let field = refusal.as_ref().map_or("", |refusal| refusal.field);
    page.notices
        .extend(refusal.map(|refusal| refused(refusal.text)));
    let decided = matches!(stored.decision, Decision::Accepted { .. });
    let mut accepting = posted.accepting;
    if let Described::Draft(key) = &accepting.described
        && order_line_source::shown(state, key).is_none()
    {
        // The draft expired: its record is typed, or searched again.
        accepting.described = Described::Typed(typed_from(&stored.title));
    }
    if let Described::Stored(id) = accepting.described {
        let catalog = Arc::clone(&state.inner.opac.catalog);
        if blocking(move || catalog.instance(id)).await?.is_none() {
            accepting.described = Described::Typed(typed_from(&stored.title));
        }
    }
    if !decided {
        let mut form = form(state, (entry.id, &stored), &accepting, repeats).await?;
        form.row_version = posted.row_version;
        form.refused_field = field;
        form.unsaved = true;
        if !field.is_empty() {
            form.items.lead = field;
        }
        page.accept = Some(GiftAccept::Form(Box::new(form)));
    }
    Ok(unprocessable(render(&page)))
}
