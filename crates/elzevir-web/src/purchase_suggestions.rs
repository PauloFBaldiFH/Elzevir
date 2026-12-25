// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of purchase suggestions (docs/specs/acquisitions/suggestions.md,
//! items 12, 13 and 23).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::purchase_suggestions::{
    CardHolder, NewSuggestion, PurchaseSuggestions, ReasonChange, ReasonId, ReasonList,
    SuggestionFields, SuggestionForm as ShownFields, SuggestionRefusal, checked_fields, identical,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::suggestion_catalog::queue_suggestion;
use elzevir_app::suggestion_cost::{CostRead, SuggestionCost};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::hold_queue::items_to_buy;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    Notice, ReasonListView, StaffSuggestionForm, StaffSuggestionReasons, SuggestionDuplicate,
    SuggestionHolder,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::opac_suggestions::{
    TypedSuggestion, choices, duplicate, inputs, record_of, refusal_text,
};
use crate::patrons::{full_name, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::suggestion_cost::{TypedCost, cost_fields};
use crate::{AppState, render};

/// The signed-in operator with the purchase suggestions permission and the store, or the
/// answer that ends the request (item 23).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn PurchaseSuggestions>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(suggestions) = state.suggestions.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::PurchaseSuggestions) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::PurchaseSuggestions,
        ])));
    }
    Ok((session, suggestions))
}

/// The page, with the notices of the last change.
async fn reasons_page(
    state: &AppState,
    session: &ActiveSession,
    suggestions: Arc<dyn PurchaseSuggestions>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(reasons)) = tokio::task::spawn_blocking(move || suggestions.reasons()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let lists = [
        (ReasonList::Reader, "suggestion-reasons-reader"),
        (ReasonList::Staff, "suggestion-reasons-staff"),
    ]
    .into_iter()
    .map(|(list, key)| ReasonListView {
        list: list.as_str(),
        title: t.get(key),
        hint: t.get(&format!("{key}-hint")),
        reasons: reasons
            .iter()
            .filter(|reason| reason.list == list)
            .map(|reason| (reason.id.0, reason.name.clone()))
            .collect(),
    })
    .collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffSuggestionReasons {
        t,
        csrf: &session.csrf,
        notices,
        lists,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/motivos`.
pub(crate) async fn reasons(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, suggestions)) => reasons_page(&state, &session, suggestions, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A reason added to a list, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct ReasonForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    list: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

impl ReasonForm {
    /// The change the form asks for; `None` for a form no page sends.
    fn change(self) -> Option<ReasonChange> {
        let list = self.list.as_deref().map(ReasonList::from_name);
        match (self.id.map(ReasonId), list, self.remove.is_some()) {
            (Some(id), None, true) => Some(ReasonChange::Remove { id }),
            (Some(id), None, false) => Some(ReasonChange::Rename {
                id,
                name: self.name,
            }),
            (None, Some(Some(list)), false) => Some(ReasonChange::Add {
                list,
                name: self.name,
            }),
            _ => None,
        }
    }
}

/// `POST /equipe/aquisicao/motivos`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let (session, suggestions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = form.change() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&suggestions);
    let done = tokio::task::spawn_blocking(move || writer.change_reason(actor, change)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(Ok(()))) => vec![ok(t.get("suggestion-reasons-saved"))],
        Ok(Ok(Err(refusal))) => vec![refused(t.get(refusal.message_key()))],
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    reasons_page(&state, &session, suggestions, notices).await
}

/// Query string of the staff form: the patron's record or the hold queue it comes from, or
/// the notice of the last save.
#[derive(Deserialize)]
pub(crate) struct StaffFormParams {
    leitor: Option<i64>,
    fila: Option<i64>,
    aviso: Option<String>,
    /// The title and the ISBN of what the public searched for and did not find
    /// (docs/specs/opac/searches-without-result.md, item 15).
    #[serde(default)]
    titulo: String,
    isbn: Option<String>,
}

/// What the staff form shows besides the fields.
struct StaffPage {
    fields: SuggestionFields,
    /// The Instance it is suggested from (item 12a).
    record: Option<InstanceId>,
    card: String,
    holder: Option<CardHolder>,
    notice: Option<Notice>,
    duplicate: Option<SuggestionDuplicate>,
    cost: TypedCost,
    status: StatusCode,
}

async fn staff_page(
    state: &AppState,
    session: &ActiveSession,
    port: Arc<dyn PurchaseSuggestions>,
    page: StaffPage,
) -> Response {
    let staff = session.identity.id;
    let cost_port = Arc::clone(&port);
    let Ok(Ok(cost_choices)) = tokio::task::spawn_blocking(move || {
        cost_port.cost_choices(staff, SuggestionCost::default())
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(choices) = choices(state, port).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let mut response = render(&StaffSuggestionForm {
        t,
        csrf: &session.csrf,
        notice: page.notice,
        record: page.record.map(|record| record.0),
        card: page.card,
        holder: page.holder.map(|holder| SuggestionHolder {
            name: full_name(&holder.surname, holder.first_name.as_deref()),
            url: format!("/equipe/leitores/{}", holder.patron.0),
        }),
        inputs: inputs(t, &ShownFields::default(), &choices, &page.fields),
        duplicate: page.duplicate,
        cost: cost_fields(t, &cost_choices, &page.cost, &CostRead::default()),
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = page.status;
    }
    response
}

/// The card number of the patron whose record the form comes from (item 12); empty when
/// there is none or the patron pages are off.
async fn card_of(
    state: &AppState,
    actor: StaffId,
    patron: Option<i64>,
) -> Result<String, Response> {
    let (Some(id), Some(desk)) = (patron, state.patrons.clone()) else {
        return Ok(String::new());
    };
    let read = tokio::task::spawn_blocking(move || {
        // One the account does not see is answered as one that does not exist.
        if desk.out_of_sight(actor, PatronId(id))?.is_some() {
            return Ok(None);
        }
        desk.patron(PatronId(id))
    });
    match read.await {
        Ok(Ok(Some(patron))) => Ok(patron.fields.cardnumber),
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The patron a card names; `Ok(None)` for an empty card, a refusal for an unknown one.
async fn holder_of(
    port: &Arc<dyn PurchaseSuggestions>,
    actor: StaffId,
    card: &str,
) -> Result<Result<Option<CardHolder>, SuggestionRefusal>, Response> {
    let card = card.trim().to_owned();
    if card.is_empty() {
        return Ok(Ok(None));
    }
    let port = Arc::clone(port);
    match tokio::task::spawn_blocking(move || port.card_holder(actor, &card)).await {
        Ok(Ok(Some(holder))) => Ok(Ok(Some(holder))),
        Ok(Ok(None)) => Ok(Err(SuggestionRefusal::UnknownPatron)),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The fields read from the hold queue of `instance` (item 12a); `Err` with the answer
/// when there is no such title.
async fn from_queue(state: &AppState, instance: InstanceId) -> Result<SuggestionFields, Response> {
    let Some(loans) = state.loans.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let queue = loans.title_queue(instance).ok()?;
        Some(queue.zip(catalog.instance(instance).ok()?))
    })
    .await;
    match read {
        Ok(Some(Some((queue, view)))) => {
            let t = &state.inner.i18n;
            let (holds, copies) = (queue.queued(), queue.in_circulation());
            let note = t.get_numbers_and_texts(
                "staff-suggestion-queue-note",
                &[("holds", u64::from(holds)), ("copies", u64::from(copies))],
                &[("date", &shown(t, today(state)))],
            );
            Ok(queue_suggestion(&view, items_to_buy(holds, copies), note))
        }
        Ok(Some(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(None) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /equipe/aquisicao/sugestoes/nova` (items 12 and 12a).
pub(crate) async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<StaffFormParams>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let card = match card_of(&state, session.identity.id, params.leitor).await {
        Ok(card) => card,
        Err(response) => return response,
    };
    let holder = match holder_of(&port, session.identity.id, &card).await {
        Ok(found) => found.ok().flatten(),
        Err(response) => return response,
    };
    let record = params.fila.map(InstanceId);
    let mut fields = match record {
        Some(instance) => match from_queue(&state, instance).await {
            Ok(fields) => fields,
            Err(response) => return response,
        },
        None => SuggestionFields {
            title: params.titulo,
            isbn: params.isbn,
            ..SuggestionFields::default()
        },
    };
    fields.branch = holder.as_ref().map(|holder| holder.branch);
    let t = &state.inner.i18n;
    let page = StaffPage {
        fields,
        record,
        card,
        holder,
        notice: (params.aviso.as_deref() == Some("salva"))
            .then(|| ok(t.get("staff-suggestion-saved"))),
        duplicate: None,
        cost: TypedCost::default(),
        status: StatusCode::OK,
    };
    staff_page(&state, &session, port, page).await
}

/// The checks of item 12 before the writer: the fields and an identical suggestion of the
/// same patron; the limits are the OPAC's only.
async fn staff_checked(
    port: &Arc<dyn PurchaseSuggestions>,
    typed: SuggestionFields,
    holder: Option<&CardHolder>,
) -> Result<Result<SuggestionFields, SuggestionRefusal>, Response> {
    let fields = match checked_fields(typed) {
        Ok(fields) => fields,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let Some(holder) = holder else {
        return Ok(Ok(fields));
    };
    let port = Arc::clone(port);
    let patron = holder.patron;
    let Ok(Ok(own)) = tokio::task::spawn_blocking(move || port.own(patron)).await else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    Ok(
        match own.iter().find(|old| identical(&fields, &old.fields)) {
            Some(same) => Err(SuggestionRefusal::Identical(same.id)),
            None => Ok(fields),
        },
    )
}

/// The staff form as sent: the fields and card of item 12, with the fund, price and
/// currency of budgets.md, item 21.
#[derive(Deserialize)]
pub(crate) struct StaffSuggestionPost {
    #[serde(flatten)]
    typed: TypedSuggestion,
    #[serde(flatten)]
    cost: TypedCost,
}

/// `POST /equipe/aquisicao/sugestoes/nova` (item 12; budgets.md, item 21).
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(StaffSuggestionPost { typed: form, cost }): Form<StaffSuggestionPost>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(record) = record_of(form.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let card = form.cartao.clone().unwrap_or_default();
    let (typed, unreadable) = form.typed();
    let t = &state.inner.i18n;
    let refused_page = |fields, holder, refusal| StaffPage {
        fields,
        record,
        card: card.clone(),
        holder,
        notice: Some(refused(refusal_text(t, refusal))),
        duplicate: None,
        cost: cost.clone(),
        status: StatusCode::UNPROCESSABLE_ENTITY,
    };
    let holder = match holder_of(&port, session.identity.id, &card).await {
        Ok(Ok(holder)) => holder,
        Ok(Err(refusal)) => {
            let page = refused_page(typed, None, refusal);
            return staff_page(&state, &session, port, page).await;
        }
        Err(response) => return response,
    };
    let new_cost = match unreadable.map_or_else(|| cost.cost(t), Err) {
        Ok(new_cost) => new_cost,
        Err(refusal) => {
            let page = refused_page(typed, holder, refusal);
            return staff_page(&state, &session, port, page).await;
        }
    };
    let mut fields = match staff_checked(&port, typed.clone(), holder.as_ref()).await {
        Ok(Ok(fields)) => fields,
        Ok(Err(refusal)) => {
            let page = refused_page(typed, holder, refusal);
            return staff_page(&state, &session, port, page).await;
        }
        Err(response) => return response,
    };
    fields.branch = fields
        .branch
        .or(holder.as_ref().map(|holder| holder.branch));
    // From a record, the library knows that it has the title (item 12a).
    if record.is_none() && form.confirmar.is_none() {
        match duplicate(&state, &fields).await {
            Ok(None) => {}
            Ok(Some(found)) => {
                let page = StaffPage {
                    fields,
                    record,
                    card,
                    holder,
                    notice: None,
                    duplicate: Some(found),
                    cost: cost.clone(),
                    status: StatusCode::OK,
                };
                return staff_page(&state, &session, port, page).await;
            }
            Err(response) => return response,
        }
    }
    let new = NewSuggestion {
        patron: holder.as_ref().map(|holder| holder.patron),
        fields: fields.clone(),
        instance: record,
        today: today(&state),
        limits: None,
        cost: new_cost,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&port);
    match tokio::task::spawn_blocking(move || writer.create(Some(actor), new)).await {
        Ok(Ok(Ok(_))) => Redirect::to("/equipe/aquisicao/sugestoes?aviso=salva").into_response(),
        Ok(Ok(Err(refusal))) => {
            let page = refused_page(fields, holder, refusal);
            staff_page(&state, &session, port, page).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
