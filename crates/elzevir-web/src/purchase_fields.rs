// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own fields on baskets and invoices
//! (docs/specs/acquisitions/purchase-fields.md): their registry, and the page that fills
//! them on one basket or invoice. Koha: `admin/additional-fields.pl`,
//! `acqui/basketheader.pl` and `acqui/invoice.pl`.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::baskets::BasketId;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::patron_fields::{MAX_OPTIONS, MAX_VALUES_PER_FIELD};
use elzevir_app::purchase_fields::{
    FieldPlace, FieldValue, HeldValue, MAX_PURCHASE_FIELDS, PurchaseField, PurchaseFieldCommand,
    PurchaseFieldId, PurchaseFieldKind, PurchaseFieldRefusal, PurchaseFields, PurchaseFieldsError,
    PurchaseOption, PurchaseOptionId, StoredPurchaseField,
};
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    BasketChoice, BasketFact, FieldBox, FilledField, I18n, PurchaseFieldRow, PurchaseFieldSection,
    PurchaseFilesLink, StaffPurchaseField, StaffPurchaseFields, StaffPurchaseFilling,
};
use serde::Deserialize;

use crate::baskets::{basket_page, blocking, orders};
use crate::circulation::{ok, refused};
use crate::invoices::invoice_page;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The registry's address.
const PAGE: &str = "/equipe/aquisicao/campos";

/// Most parts of a form: every value of every field, and the few others.
const MAX_PARTS: usize = MAX_PURCHASE_FIELDS * (MAX_VALUES_PER_FIELD + 1) + 8;

type Answer<T> = Result<T, Box<Response>>;

/// The pages of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list).post(add))
        .route("/equipe/aquisicao/campos/novo", get(new))
        .route("/equipe/aquisicao/campos/{id}", get(show).post(save))
        .route("/equipe/aquisicao/campos/{id}/apagar", post(delete))
        .route(
            "/equipe/aquisicao/cestas/{id}/campos",
            get(basket_filling).post(fill_basket),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/campos",
            get(invoice_filling).post(fill_invoice),
        )
}

impl AppState {
    /// Connects the library's own fields on purchases
    /// (docs/specs/acquisitions/purchase-fields.md). Without them their pages answer 404.
    #[must_use]
    pub fn with_purchase_fields(mut self, fields: Arc<dyn PurchaseFields>) -> Self {
        self.purchases.fields = Some(fields);
        self
    }
}

/// Whether the person may change the fields of `place` (item 3).
fn changes(session: &ActiveSession, place: FieldPlace) -> bool {
    match place {
        FieldPlace::Basket => orders(session),
        FieldPlace::Invoice => session.identity.can(Permission::Invoices),
    }
}

/// Whether the person changes the fields of some place, for the screen registry.
pub(crate) fn keeps_fields(state: &AppState, session: &ActiveSession) -> bool {
    state.purchases.fields.is_some()
        && FieldPlace::ALL
            .into_iter()
            .any(|place| changes(session, place))
}

/// The person who changes fields, and the fields; or the answer that ends the request.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Answer<(ActiveSession, Arc<dyn PurchaseFields>)> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(fields) = state.purchases.fields.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !keeps_fields(state, &session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, fields))
}

async fn all(fields: &Arc<dyn PurchaseFields>) -> Answer<Vec<StoredPurchaseField>> {
    let fields = Arc::clone(fields);
    blocking(move || fields.purchase_fields()).await
}

/// The words of a refusal.
fn refusal_text(t: &I18n, refusal: PurchaseFieldRefusal) -> String {
    match refusal {
        PurchaseFieldRefusal::InUse(purchases) => {
            t.get_numbers(refusal.message_key(), &[("count", u64::from(purchases))])
        }
        _ => t.get(refusal.message_key()),
    }
}

/// Applies `command` as the person signed in; the refusal, if it was refused.
async fn send(
    session: &ActiveSession,
    fields: &Arc<dyn PurchaseFields>,
    command: PurchaseFieldCommand,
) -> Answer<Option<PurchaseFieldRefusal>> {
    let (actor, fields) = (session.identity.id, Arc::clone(fields));
    let sent = tokio::task::spawn_blocking(move || fields.change_fields(Some(actor), command));
    match sent.await {
        Ok(Ok(_)) => Ok(None),
        Ok(Err(PurchaseFieldsError::Refused(refusal))) => Ok(Some(refusal)),
        Ok(Err(PurchaseFieldsError::Unavailable(_))) | Err(_) => {
            Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))
        }
    }
}

const fn status_of(refusal: PurchaseFieldRefusal) -> StatusCode {
    match refusal {
        PurchaseFieldRefusal::Unknown | PurchaseFieldRefusal::UnknownOwner => StatusCode::NOT_FOUND,
        PurchaseFieldRefusal::NotYours => StatusCode::FORBIDDEN,
        PurchaseFieldRefusal::Stale
        | PurchaseFieldRefusal::NameTaken
        | PurchaseFieldRefusal::KindInUse
        | PurchaseFieldRefusal::HasRepeats
        | PurchaseFieldRefusal::OptionInUse
        | PurchaseFieldRefusal::InUse(_) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// `response` with the status of `refusal`, when the page was drawn.
fn with_status(mut response: Response, refusal: Option<PurchaseFieldRefusal>) -> Response {
    if let Some(refusal) = refusal
        && response.status() == StatusCode::OK
    {
        *response.status_mut() = status_of(refusal);
    }
    response
}

/// What the last change did, in the registry's address.
#[derive(Deserialize)]
struct Done {
    salvo: Option<String>,
    apagado: Option<String>,
}

fn place_text(t: &I18n, place: FieldPlace) -> String {
    t.get(match place {
        FieldPlace::Basket => "purchase-fields-of-baskets",
        FieldPlace::Invoice => "purchase-fields-of-invoices",
    })
}

fn kind_text(t: &I18n, kind: &str) -> String {
    t.get(&format!("purchase-field-kind-{kind}"))
}

/// `GET /equipe/aquisicao/campos`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let (session, fields) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match all(&fields).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    if done.salvo.is_some() {
        notices.push(ok(t.get("purchase-field-saved")));
    }
    if done.apagado.is_some() {
        notices.push(ok(t.get("purchase-field-deleted")));
    }
    let sections = FieldPlace::ALL
        .into_iter()
        .filter(|place| changes(&session, *place))
        .map(|place| PurchaseFieldSection {
            title: place_text(t, place),
            place: place.as_str(),
            new: format!("{PAGE}/novo?lugar={}", place.as_str()),
            rows: stored
                .iter()
                .filter(|stored| stored.field.place == place)
                .map(|stored| PurchaseFieldRow {
                    href: format!("{PAGE}/{}", stored.id.0),
                    name: stored.field.name.clone(),
                    kind: kind_text(t, stored.field.kind.as_str()),
                    repeatable: stored.field.repeatable,
                    searchable: stored.field.searchable,
                    used: stored.used,
                })
                .collect(),
        })
        .collect();
    render(&StaffPurchaseFields {
        t,
        csrf: &session.csrf,
        notices,
        sections,
    })
}

/// A field's form as typed.
#[derive(Clone)]
struct Typed {
    csrf: String,
    row_version: i64,
    place: FieldPlace,
    name: String,
    kind: String,
    repeatable: bool,
    searchable: bool,
    /// The options there are, with their labels; an empty one is taken out.
    options: Vec<(i64, String)>,
    /// New options, one a line.
    new_options: String,
}

impl Typed {
    fn new(place: FieldPlace) -> Self {
        Self {
            csrf: String::new(),
            row_version: 0,
            place,
            name: String::new(),
            kind: "text".to_owned(),
            repeatable: false,
            searchable: true,
            options: Vec::new(),
            new_options: String::new(),
        }
    }

    fn of(stored: &StoredPurchaseField) -> Self {
        let options = match &stored.field.kind {
            PurchaseFieldKind::List(options) => options
                .iter()
                .filter_map(|option| Some((option.id?.0, option.label.clone())))
                .collect(),
            PurchaseFieldKind::Text | PurchaseFieldKind::Date => Vec::new(),
        };
        Self {
            row_version: stored.row_version,
            name: stored.field.name.clone(),
            kind: stored.field.kind.as_str().to_owned(),
            repeatable: stored.field.repeatable,
            searchable: stored.field.searchable,
            options,
            ..Self::new(stored.field.place)
        }
    }

    /// The form posted; `None` when it is not the page's.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        if pairs.len() > MAX_OPTIONS + 16 {
            return None;
        }
        let mut typed = Self {
            searchable: false,
            ..Self::new(FieldPlace::Basket)
        };
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "row_version" => typed.row_version = value.parse().ok()?,
                "place" => typed.place = FieldPlace::from_name(&value)?,
                "name" => typed.name = value,
                "kind" => typed.kind = value,
                "repeatable" => typed.repeatable = true,
                "searchable" => typed.searchable = true,
                "new_options" => typed.new_options = value,
                other => {
                    if let Some(id) = other.strip_prefix("option.") {
                        typed.options.push((id.parse().ok()?, value));
                    }
                }
            }
        }
        Some(typed)
    }

    /// The field typed; `None` for a kind there is not.
    fn field(&self) -> Option<PurchaseField> {
        let kind = match self.kind.as_str() {
            "text" => PurchaseFieldKind::Text,
            "date" => PurchaseFieldKind::Date,
            "list" => {
                let kept = self
                    .options
                    .iter()
                    .filter(|(_, label)| !label.trim().is_empty())
                    .map(|(id, label)| PurchaseOption {
                        id: Some(PurchaseOptionId(*id)),
                        label: label.clone(),
                    });
                let new = self
                    .new_options
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| PurchaseOption {
                        id: None,
                        label: line.to_owned(),
                    });
                PurchaseFieldKind::List(kept.chain(new).collect())
            }
            _ => return None,
        };
        Some(PurchaseField {
            place: self.place,
            name: self.name.clone(),
            kind,
            repeatable: self.repeatable,
            searchable: self.searchable,
        })
    }
}

/// The page of a field, or of a new one, with `typed` in its form.
fn form(
    state: &AppState,
    session: &ActiveSession,
    stored: Option<&StoredPurchaseField>,
    typed: Typed,
    refusal: Option<PurchaseFieldRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let response = render(&StaffPurchaseField {
        t,
        csrf: &session.csrf,
        title: stored.map_or_else(
            || t.get("purchase-field-new"),
            |stored| stored.field.name.clone(),
        ),
        place: typed.place.as_str(),
        place_text: place_text(t, typed.place),
        action: stored.map_or_else(
            || PAGE.to_owned(),
            |stored| format!("{PAGE}/{}", stored.id.0),
        ),
        notice: refusal.map(|refusal| refused(refusal_text(t, refusal))),
        row_version: typed.row_version,
        refused: refusal.and_then(|refusal| match refusal {
            PurchaseFieldRefusal::BadName | PurchaseFieldRefusal::NameTaken => Some("name"),
            PurchaseFieldRefusal::BadOptions | PurchaseFieldRefusal::OptionInUse => {
                Some("new_options")
            }
            _ => None,
        }),
        kinds: ["text", "date", "list"]
            .into_iter()
            .map(|kind| BasketChoice {
                value: kind.to_owned(),
                label: kind_text(t, kind),
                selected: typed.kind == kind,
            })
            .collect(),
        name: typed.name,
        repeatable: typed.repeatable,
        searchable: typed.searchable,
        options: typed.options,
        new_options: typed.new_options,
        delete: stored.map(|stored| format!("{PAGE}/{}/apagar", stored.id.0)),
        used: stored.map_or(0, |stored| stored.used),
    });
    with_status(response, refusal)
}

/// Which place a new field is for.
#[derive(Deserialize)]
struct NewField {
    #[serde(default)]
    lugar: String,
}

/// `GET /equipe/aquisicao/campos/novo`.
async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<NewField>,
) -> Response {
    let (session, _) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let mine = |place: &FieldPlace| changes(&session, *place);
    let place = FieldPlace::from_name(&asked.lugar)
        .filter(mine)
        .or_else(|| FieldPlace::ALL.into_iter().find(mine));
    match place {
        Some(place) => form(&state, &session, None, Typed::new(place), None),
        None => StatusCode::FORBIDDEN.into_response(),
    }
}

/// Field `id`, when the person may change it.
async fn stored_field(
    session: &ActiveSession,
    fields: &Arc<dyn PurchaseFields>,
    id: PurchaseFieldId,
) -> Answer<StoredPurchaseField> {
    let found = all(fields)
        .await?
        .into_iter()
        .find(|stored| stored.id == id);
    match found {
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Some(stored) if changes(session, stored.field.place) => Ok(stored),
        Some(_) => Err(Box::new(StatusCode::FORBIDDEN.into_response())),
    }
}

/// `GET /equipe/aquisicao/campos/{id}`.
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (session, fields) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match stored_field(&session, &fields, PurchaseFieldId(id)).await {
        Ok(stored) => form(&state, &session, Some(&stored), Typed::of(&stored), None),
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/campos`: creates a field.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    store(&state, &headers, None, pairs)
        .await
        .unwrap_or_else(|response| *response)
}

/// `POST /equipe/aquisicao/campos/{id}`: saves a field.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    store(&state, &headers, Some(PurchaseFieldId(id)), pairs)
        .await
        .unwrap_or_else(|response| *response)
}

async fn store(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<PurchaseFieldId>,
    pairs: Vec<(String, String)>,
) -> Answer<Response> {
    let (session, fields) = opened(state, headers)?;
    let bad = || Box::new(StatusCode::BAD_REQUEST.into_response());
    let typed = Typed::read(pairs).ok_or_else(bad)?;
    if !tokens_match(&session.csrf, &typed.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let field = typed.field().ok_or_else(bad)?;
    let (stored, command) = match id {
        None if changes(&session, field.place) => (None, PurchaseFieldCommand::Add(field)),
        None => return Err(Box::new(StatusCode::FORBIDDEN.into_response())),
        Some(id) => {
            let stored = stored_field(&session, &fields, id).await?;
            let command = PurchaseFieldCommand::Edit {
                id,
                row_version: typed.row_version,
                field,
            };
            (Some(stored), command)
        }
    };
    Ok(match send(&session, &fields, command).await? {
        None => Redirect::to(&format!("{PAGE}?salvo=1")).into_response(),
        refusal => form(state, &session, stored.as_ref(), typed, refusal),
    })
}

/// What deleting posts.
#[derive(Deserialize)]
struct Deleting {
    csrf: String,
    row_version: i64,
}

/// `POST /equipe/aquisicao/campos/{id}/apagar`.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Deleting>,
) -> Response {
    let deleted = async {
        let (session, fields) = opened(&state, &headers)?;
        if !tokens_match(&session.csrf, &posted.csrf) {
            return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
        }
        let id = PurchaseFieldId(id);
        let stored = stored_field(&session, &fields, id).await?;
        let command = PurchaseFieldCommand::Delete {
            id,
            place: stored.field.place,
            row_version: posted.row_version,
        };
        Ok(match send(&session, &fields, command).await? {
            None => Redirect::to(&format!("{PAGE}?apagado=1")).into_response(),
            refusal => {
                let typed = Typed::of(&stored);
                form(&state, &session, Some(&stored), typed, refusal)
            }
        })
    };
    deleted.await.unwrap_or_else(|response| *response)
}

/// What the page of a basket or invoice shows of the library's fields (items 6 and 7).
#[derive(Default)]
pub(crate) struct OnPage {
    /// The values, by field.
    pub(crate) facts: Vec<BasketFact>,
    /// The way to fill them, for who may.
    pub(crate) link: Option<PurchaseFilesLink>,
}

fn page_of(owner: PurchaseOwner) -> String {
    match owner {
        PurchaseOwner::Basket(id) => basket_page(id),
        PurchaseOwner::Invoice(id) => invoice_page(id),
    }
}

/// The fields of the place of `owner`, and what fills them.
async fn filled(
    fields: &Arc<dyn PurchaseFields>,
    owner: PurchaseOwner,
) -> Answer<(Vec<StoredPurchaseField>, Vec<FieldValue>)> {
    let fields = Arc::clone(fields);
    blocking(move || {
        let mut stored = fields.purchase_fields()?;
        stored.retain(|stored| stored.field.place == FieldPlace::of(owner));
        let values = if stored.is_empty() {
            Vec::new()
        } else {
            fields.field_values(owner)?
        };
        Ok::<_, PurchaseFieldsError>((stored, values))
    })
    .await
}

/// What the page of `owner` shows; `may` is whether the person fills the fields.
pub(crate) async fn on_page(state: &AppState, owner: PurchaseOwner, may: bool) -> Answer<OnPage> {
    let Some(fields) = state.purchases.fields.clone() else {
        return Ok(OnPage::default());
    };
    let (stored, values) = filled(&fields, owner).await?;
    let t = &state.inner.i18n;
    let mut facts = Vec::new();
    for field in &stored {
        let texts: Vec<String> = values
            .iter()
            .filter(|value| value.field == field.id)
            .map(|value| value_text(t, field, &value.value))
            .collect();
        if !texts.is_empty() {
            facts.push(BasketFact {
                label: field.field.name.clone(),
                value: texts.join("; "),
            });
        }
    }
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let link = (may && !stored.is_empty()).then(|| PurchaseFilesLink {
        href: format!("{}/campos", page_of(owner)),
        text: t.get_numbers(
            "purchase-filling-link",
            &[
                ("filled", count(facts.len())),
                ("count", count(stored.len())),
            ],
        ),
    });
    Ok(OnPage { facts, link })
}

/// Whether some field of baskets is searchable, so that the search of lines asks for it.
pub(crate) async fn searches_baskets(state: &AppState) -> Answer<bool> {
    let Some(fields) = state.purchases.fields.clone() else {
        return Ok(false);
    };
    Ok(all(&fields)
        .await?
        .iter()
        .any(|stored| stored.field.place == FieldPlace::Basket && stored.field.searchable))
}

/// A value in words: a day as the language writes it, an option by its label.
fn value_text(t: &I18n, stored: &StoredPurchaseField, value: &HeldValue) -> String {
    match value {
        HeldValue::Text(text) => text.clone(),
        HeldValue::Date(day) => shown(t, *day),
        HeldValue::Option(id) => match &stored.field.kind {
            PurchaseFieldKind::List(options) => options
                .iter()
                .find(|option| option.id == Some(*id))
                .map(|option| option.label.clone())
                .unwrap_or_default(),
            PurchaseFieldKind::Text | PurchaseFieldKind::Date => String::new(),
        },
    }
}

/// What a request to fill one purchase works on. It exists only for a person signed in who
/// may change the basket or invoice (item 6).
struct Place {
    session: ActiveSession,
    fields: Arc<dyn PurchaseFields>,
    owner: PurchaseOwner,
    /// The basket's name, or the invoice's number.
    name: String,
    row_version: i64,
}

async fn place(state: &AppState, headers: &HeaderMap, owner: PurchaseOwner) -> Answer<Place> {
    let (session, name, row_version, changes) = match owner {
        PurchaseOwner::Basket(id) => {
            let opened = crate::baskets::open(state, headers)?;
            let stored = crate::baskets::stored_basket(&opened, id).await?;
            let changes = crate::baskets::manages(&opened.session, &stored);
            let name = stored.basket.name.clone();
            (opened.session, name, stored.row_version, changes)
        }
        PurchaseOwner::Invoice(id) => {
            let opened = crate::invoices::open(state, headers)?;
            let invoices = Arc::clone(&opened.invoices);
            let Some(stored) = blocking(move || invoices.invoice(id)).await? else {
                return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
            };
            let changes = opened.session.identity.can(Permission::Invoices);
            let version = stored.row_version;
            (opened.session, stored.invoice.number, version, changes)
        }
    };
    let Some(fields) = state.purchases.fields.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !changes {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(Place {
        session,
        fields,
        owner,
        name,
        row_version,
    })
}

/// The page that fills the fields, with `typed` in its boxes by field.
fn filling(
    state: &AppState,
    place: &Place,
    stored: Vec<StoredPurchaseField>,
    typed: &[(PurchaseFieldId, String)],
    row_version: i64,
    refusal: Option<PurchaseFieldRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let page = page_of(place.owner);
    let marked = refusal.and_then(PurchaseFieldRefusal::field);
    let response = render(&StaffPurchaseFilling {
        t,
        csrf: &place.session.csrf,
        back: match place.owner {
            PurchaseOwner::Basket(_) => t.get_with("order-line-back", "basket", &place.name),
            PurchaseOwner::Invoice(_) => {
                t.get_with("purchase-files-back-invoice", "number", &place.name)
            }
        },
        action: format!("{page}/campos"),
        page,
        row_version,
        notice: refusal.map(|refusal| refused(refusal_text(t, refusal))),
        fields: stored
            .into_iter()
            .map(|stored| {
                let mut values: Vec<&str> = typed
                    .iter()
                    .filter(|(field, _)| *field == stored.id)
                    .map(|(_, value)| value.as_str())
                    .collect();
                if values.is_empty()
                    || (stored.field.repeatable && values.len() < MAX_VALUES_PER_FIELD)
                {
                    values.push("");
                }
                FilledField {
                    refused: marked == Some(stored.id),
                    boxes: values
                        .into_iter()
                        .map(|value| field_box(&stored.field.kind, value))
                        .collect(),
                    input: format!("campo.{}", stored.id.0),
                    kind: stored.field.kind.as_str(),
                    name: stored.field.name,
                }
            })
            .collect(),
    });
    with_status(response, refusal)
}

/// One box of a field with `value`; a list's box offers its options.
fn field_box(kind: &PurchaseFieldKind, value: &str) -> FieldBox {
    let choices = match kind {
        PurchaseFieldKind::List(options) => options
            .iter()
            .filter_map(|option| {
                let id = option.id?.0.to_string();
                Some(BasketChoice {
                    selected: id == value,
                    value: id,
                    label: option.label.clone(),
                })
            })
            .collect(),
        PurchaseFieldKind::Text | PurchaseFieldKind::Date => Vec::new(),
    };
    FieldBox {
        value: value.to_owned(),
        choices,
    }
}

/// `value` as its box holds it.
fn box_text(value: &HeldValue) -> String {
    match value {
        HeldValue::Text(text) => text.clone(),
        HeldValue::Date(day) => day.to_string(),
        HeldValue::Option(id) => id.0.to_string(),
    }
}

async fn show_filling(
    state: &AppState,
    headers: &HeaderMap,
    owner: PurchaseOwner,
) -> Answer<Response> {
    let place = place(state, headers, owner).await?;
    let (stored, values) = filled(&place.fields, owner).await?;
    let typed: Vec<_> = values
        .iter()
        .map(|value| (value.field, box_text(&value.value)))
        .collect();
    let version = place.row_version;
    Ok(filling(state, &place, stored, &typed, version, None))
}

/// What was typed in the boxes, by field.
type TypedValues = Vec<(PurchaseFieldId, String)>;

/// What was typed in the boxes, by field, the empty ones left out; the token and the
/// version.
fn read_boxes(pairs: Vec<(String, String)>) -> Option<(TypedValues, String, i64)> {
    if pairs.len() > MAX_PARTS {
        return None;
    }
    let (mut typed, mut csrf, mut version) = (Vec::new(), String::new(), 0);
    for (name, value) in pairs {
        match name.as_str() {
            "csrf" => csrf = value,
            "row_version" => version = value.parse().ok()?,
            other => {
                if let Some(id) = other.strip_prefix("campo.") {
                    let id = PurchaseFieldId(id.parse().ok()?);
                    if !value.trim().is_empty() {
                        typed.push((id, value));
                    }
                }
            }
        }
    }
    Some((typed, csrf, version))
}

/// The values typed, each of its field's kind.
fn values_of(
    stored: &[StoredPurchaseField],
    typed: &[(PurchaseFieldId, String)],
) -> Result<Vec<FieldValue>, PurchaseFieldRefusal> {
    typed
        .iter()
        .map(|(field, text)| {
            let kind = stored
                .iter()
                .find(|stored| stored.id == *field)
                .map(|stored| &stored.field.kind)
                .ok_or(PurchaseFieldRefusal::Unknown)?;
            let bad = PurchaseFieldRefusal::BadValue(*field);
            let value = match kind {
                PurchaseFieldKind::Text => HeldValue::Text(text.clone()),
                PurchaseFieldKind::Date => HeldValue::Date(text.trim().parse().map_err(|_| bad)?),
                PurchaseFieldKind::List(_) => {
                    HeldValue::Option(PurchaseOptionId(text.trim().parse().map_err(|_| bad)?))
                }
            };
            Ok(FieldValue {
                field: *field,
                value,
            })
        })
        .collect()
}

async fn fill(
    state: &AppState,
    headers: &HeaderMap,
    owner: PurchaseOwner,
    pairs: Vec<(String, String)>,
) -> Answer<Response> {
    let place = place(state, headers, owner).await?;
    let Some((typed, csrf, row_version)) = read_boxes(pairs) else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    if !tokens_match(&place.session.csrf, &csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let (stored, _) = filled(&place.fields, owner).await?;
    let refusal = match values_of(&stored, &typed) {
        Ok(values) => {
            let command = PurchaseFieldCommand::Fill {
                owner,
                row_version,
                values,
            };
            send(&place.session, &place.fields, command).await?
        }
        Err(refusal) => Some(refusal),
    };
    Ok(match refusal {
        None => Redirect::to(&page_of(owner)).into_response(),
        Some(PurchaseFieldRefusal::UnknownOwner) => StatusCode::NOT_FOUND.into_response(),
        refusal => filling(state, &place, stored, &typed, row_version, refusal),
    })
}

async fn basket_filling(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    show_filling(&state, &headers, PurchaseOwner::Basket(BasketId(id)))
        .await
        .unwrap_or_else(|response| *response)
}

async fn invoice_filling(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    show_filling(&state, &headers, PurchaseOwner::Invoice(InvoiceId(id)))
        .await
        .unwrap_or_else(|response| *response)
}

async fn fill_basket(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    fill(&state, &headers, PurchaseOwner::Basket(BasketId(id)), pairs)
        .await
        .unwrap_or_else(|response| *response)
}

async fn fill_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    fill(
        &state,
        &headers,
        PurchaseOwner::Invoice(InvoiceId(id)),
        pairs,
    )
    .await
    .unwrap_or_else(|response| *response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_list_keeps_its_options_drops_the_emptied_and_adds_the_new_lines() {
        let typed = Typed::read(pairs(&[
            ("place", "invoice"),
            ("row_version", "3"),
            ("name", "Modalidade"),
            ("kind", "list"),
            ("option.7", "Pregão"),
            ("option.8", " "),
            ("new_options", "Dispensa\r\n\r\nConvite"),
        ]))
        .unwrap();
        let field = typed.field().unwrap();
        assert_eq!((field.place, typed.row_version), (FieldPlace::Invoice, 3));
        assert!(!field.searchable && !field.repeatable);
        let PurchaseFieldKind::List(options) = field.kind else {
            panic!("not a list");
        };
        let ids: Vec<_> = options.iter().map(|option| option.id).collect();
        assert_eq!(ids, [Some(PurchaseOptionId(7)), None, None]);
        assert!(Typed::read(pairs(&[("place", "shelf")])).is_none());
    }

    #[test]
    fn a_box_left_empty_is_no_value_and_a_wrong_day_is_refused_on_its_field() {
        let (typed, _, version) = read_boxes(pairs(&[
            ("row_version", "4"),
            ("campo.1", " "),
            ("campo.2", "03/11/2026"),
        ]))
        .unwrap();
        assert_eq!((typed.len(), version), (1, 4));
        let stored = [StoredPurchaseField {
            id: PurchaseFieldId(2),
            field: PurchaseField {
                place: FieldPlace::Basket,
                name: "Dia".to_owned(),
                kind: PurchaseFieldKind::Date,
                repeatable: false,
                searchable: false,
            },
            used: 0,
            row_version: 1,
        }];
        assert_eq!(
            values_of(&stored, &typed),
            Err(PurchaseFieldRefusal::BadValue(PurchaseFieldId(2)))
        );
    }
}
