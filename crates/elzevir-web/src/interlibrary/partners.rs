// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/parceiras`: the libraries books and copies are exchanged with
//! (docs/specs/circulation/interlibrary-loan.md, items 5 to 13).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::partners::{
    MAX_LOAN_DAYS, PARTNERS_PAGE_SIZE, Partner, PartnerCommand, PartnerDetails, PartnerError,
    PartnerField, PartnerId, PartnerRefusal, Partners,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, Notice, PartnerPage, PartnerRow, PartnerTyped, PartnersPage, url_encode,
};
use serde::Deserialize;

use super::PARTNERS;
use crate::after_post::{self, Kept};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const NEEDED: Permission = Permission::InterlibraryPartners;

pub(super) type Port = Arc<dyn Partners>;

/// The page of a partner.
pub(super) fn address(partner: PartnerId) -> String {
    format!("{PARTNERS}/{}", partner.0)
}

/// The session and the partners, for who keeps them; else the answer to who does not.
pub(super) fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.partners().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(NEEDED) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(&[NEEDED])))
    }
}

/// Does `what` with the port away from the async threads.
pub(super) async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn Partners) -> Result<T, PartnerError> + Send + 'static,
) -> Result<T, PartnerError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(PartnerError::Unavailable(error.to_string())))
}

/// The partner, or the answer when it is not there or could not be read.
pub(super) async fn there(port: &Port, partner: PartnerId) -> Result<Partner, Box<Response>> {
    match with(port, move |port| port.partner(partner)).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// The answer to what the person did not get wrong.
pub(super) fn failed(error: &PartnerError) -> Response {
    match error {
        PartnerError::Denied => crate::refusal::lacks(&[NEEDED]),
        PartnerError::Refused(_) | PartnerError::Busy | PartnerError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// What the last operation left for `page`.
pub(super) fn notice(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Leaves `said` for the page at `address` and goes there.
pub(super) fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Notice,
) -> Response {
    let kept = Kept::Notices(vec![said]);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    after_post::see_other(state, (headers, session), (address, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

/// What the address of the list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    q: String,
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/parceiras`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = asked.pagina.unwrap_or(1).max(1);
    let words: String = asked.q.trim().chars().take(200).collect();
    let (query, offset) = (words.clone(), (page - 1).saturating_mul(PARTNERS_PAGE_SIZE));
    let read = match with(&port, move |port| port.partners(&query, offset)).await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let at = |page: usize| format!("{PARTNERS}?q={}&pagina={page}", url_encode(&words));
    let more = page.saturating_mul(PARTNERS_PAGE_SIZE) < read.total;
    render(&PartnersPage {
        t,
        notice: notice(&state, &headers, &session, PARTNERS),
        total: counted(t, "partners-total", read.total),
        rows: read.partners.iter().map(|one| row(t, one)).collect(),
        previous: (page > 1).then(|| at(page - 1)),
        next: more.then(|| at(page + 1)),
        asked: words,
    })
}

fn counted(t: &I18n, key: &str, count: usize) -> String {
    t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))])
}

fn row(t: &I18n, partner: &Partner) -> PartnerRow {
    let details = &partner.details;
    PartnerRow {
        href: address(partner.id),
        name: details.name.clone(),
        code: details.code.clone(),
        supplies: t.get(match (details.lends_books, details.sends_copies) {
            (true, true) => "partners-supplies-both",
            (true, false) => "partners-supplies-books",
            (false, true) => "partners-supplies-copies",
            (false, false) => "partners-supplies-nothing",
        }),
        email: details.email.clone(),
        state: t.get(if details.in_use {
            "partners-in-use"
        } else {
            "partners-out-of-use"
        }),
    }
}

/// `GET /equipe/circulacao/parceiras/nova`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok((session, _)) => page(&state, &session, None, (None, None)),
        Err(response) => *response,
    }
}

/// `GET /equipe/circulacao/parceiras/{partner}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let partner = match there(&port, PartnerId(number)).await {
        Ok(partner) => partner,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, &address(partner.id));
    page(&state, &session, Some(&partner), (notice, None))
}

/// `GET /equipe/circulacao/parceiras/{partner}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    crate::entity_trail::of_partner(&state, &headers, number, &query).await
}

/// What the form shows of a partner.
fn typed(details: &PartnerDetails) -> PartnerTyped {
    PartnerTyped {
        name: details.name.clone(),
        code: details.code.clone(),
        contact: details.contact.clone(),
        email: details.email.clone(),
        phone: details.phone.clone(),
        address: details.address.clone(),
        lends_books: details.lends_books,
        sends_copies: details.sends_copies,
        loan_days: details
            .loan_days
            .map_or_else(String::new, |days| days.to_string()),
        borrow_days: details
            .borrow_days
            .map_or_else(String::new, |days| days.to_string()),
        note: details.note.clone(),
        in_use: details.in_use,
    }
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    partner: Option<&Partner>,
    (notice, sent): (Option<Notice>, Option<PartnerTyped>),
) -> Response {
    let warns = sent.is_some();
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    // A new one is in use and lends, as most do.
    let fresh = || PartnerDetails {
        lends_books: true,
        in_use: true,
        ..PartnerDetails::default()
    };
    let details = partner.map_or_else(fresh, |partner| partner.details.clone());
    let page = PartnerPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        url: partner.map_or_else(|| format!("{PARTNERS}/nova"), |one| address(one.id)),
        notice,
        title: partner.map(|partner| partner.details.name.clone()),
        row_version: partner.map_or(0, |partner| partner.row_version),
        no_email: partner.is_some_and(|partner| partner.details.email.is_empty()),
        typed: sent.unwrap_or_else(|| typed(&details)),
        most_days: MAX_LOAN_DAYS,
        system: partner
            .filter(|_| state.modules.partner_systems().is_some())
            .map(|one| format!("{}/sistema", address(one.id))),
        warns,
    };
    let mut response = render(&page);
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Sent {
    csrf: String,
    /// `salvar` or `apagar`.
    acao: String,
    #[serde(default)]
    versao: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    contato: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    telefone: String,
    #[serde(default)]
    endereco: String,
    /// Any value when it is ticked.
    empresta: Option<String>,
    /// Any value when it is ticked.
    copias: Option<String>,
    #[serde(default)]
    dias: String,
    #[serde(default)]
    dias_nossos: String,
    #[serde(default)]
    nota: String,
    /// Any value when it is ticked.
    em_uso: Option<String>,
}

impl Sent {
    fn typed(&self) -> PartnerTyped {
        PartnerTyped {
            name: self.nome.clone(),
            code: self.codigo.clone(),
            contact: self.contato.clone(),
            email: self.email.clone(),
            phone: self.telefone.clone(),
            address: self.endereco.clone(),
            lends_books: self.empresta.is_some(),
            sends_copies: self.copias.is_some(),
            loan_days: self.dias.clone(),
            borrow_days: self.dias_nossos.clone(),
            note: self.nota.clone(),
            in_use: self.em_uso.is_some(),
        }
    }

    fn details(&self) -> Result<PartnerDetails, PartnerRefusal> {
        let days = |typed: &str| match typed.trim() {
            "" => Ok(None),
            days => days.parse().map(Some).map_err(|_| PartnerRefusal::LoanDays),
        };
        Ok(PartnerDetails {
            name: self.nome.clone(),
            code: self.codigo.clone(),
            contact: self.contato.clone(),
            email: self.email.clone(),
            phone: self.telefone.clone(),
            address: self.endereco.clone(),
            lends_books: self.empresta.is_some(),
            sends_copies: self.copias.is_some(),
            loan_days: days(&self.dias)?,
            borrow_days: days(&self.dias_nossos)?,
            note: self.nota.clone(),
            in_use: self.em_uso.is_some(),
        })
    }
}

/// `POST /equipe/circulacao/parceiras/nova`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    act(&state, &headers, None, sent).await
}

/// `POST /equipe/circulacao/parceiras/{partner}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Sent>,
) -> Response {
    act(&state, &headers, Some(PartnerId(number)), sent).await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    partner: Option<PartnerId>,
    sent: Sent,
) -> Response {
    let (session, port) = match opened(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row_version = sent.versao;
    let (command, done) = match (sent.acao.as_str(), partner) {
        ("salvar", None) => (sent.details().map(PartnerCommand::Add), "partners-added"),
        ("salvar", Some(partner)) => (
            sent.details().map(|details| PartnerCommand::Change {
                partner,
                row_version,
                details,
            }),
            "partners-saved",
        ),
        ("apagar", Some(partner)) => (
            Ok(PartnerCommand::Delete {
                partner,
                row_version,
            }),
            "partners-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, Ok(PartnerCommand::Delete { .. }));
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    let answer = match command {
        Ok(command) => with(&port, move |port| port.change_partner(actor, command)).await,
        Err(refusal) => Err(refusal.into()),
    };
    match answer {
        Ok(_) if deletes => go(state, (headers, &session), PARTNERS, ok(t.get(done))),
        Ok(partner) => go(
            state,
            (headers, &session),
            &address(partner),
            ok(t.get(done)),
        ),
        Err(PartnerError::Refused(refusal)) => {
            let said = said(t, &refusal);
            if refusal == PartnerRefusal::Unknown {
                return go(state, (headers, &session), PARTNERS, said);
            }
            // Read again, with the version of now: somebody may have changed it meanwhile.
            let kept = match partner {
                None => None,
                Some(partner) => match there(&port, partner).await {
                    Ok(kept) => Some(kept),
                    Err(response) => return *response,
                },
            };
            let typed = (!deletes).then(|| sent.typed());
            page(state, &session, kept.as_ref(), (Some(said), typed))
        }
        Err(error) => failed(&error),
    }
}

/// Why a partner was not changed.
pub(super) fn said(t: &I18n, refusal: &PartnerRefusal) -> Notice {
    refused(match refusal {
        PartnerRefusal::Unknown => t.get("partners-refused-unknown"),
        PartnerRefusal::Stale => t.get("partners-refused-stale"),
        PartnerRefusal::NoName => t.get("partners-refused-name"),
        PartnerRefusal::BadText(field) => t.get_texts(
            "partners-refused-text",
            &[
                ("field", &t.get(field_key(*field))),
                ("most", &field.most().to_string()),
            ],
        ),
        PartnerRefusal::BadEmail(email) => t.get_with("partners-refused-email", "email", email),
        PartnerRefusal::LoanDays => {
            t.get_with("partners-refused-days", "most", &MAX_LOAN_DAYS.to_string())
        }
        PartnerRefusal::Repeated(name) => t.get_with("partners-refused-repeated", "name", name),
        PartnerRefusal::HasRequests(requests) => {
            t.get_numbers("partners-refused-requests", &[("requests", *requests)])
        }
        PartnerRefusal::System(problem) => super::partner_system::said(t, *problem),
        PartnerRefusal::NoSystem => t.get("partner-system-refused-none"),
    })
}

/// The label of a field.
const fn field_key(field: PartnerField) -> &'static str {
    match field {
        PartnerField::Name => "partners-name",
        PartnerField::Code => "partners-code",
        PartnerField::Contact => "partners-contact",
        PartnerField::Email => "partners-email",
        PartnerField::Phone => "partners-phone",
        PartnerField::Address => "partners-address",
        PartnerField::Note => "partners-note",
    }
}

/// What a command did, for the History.
pub(super) fn logged(t: &I18n, command: &PartnerCommand) -> String {
    match command {
        PartnerCommand::Add(details) => {
            t.get_with("trail-partner-added", "name", details.name.trim())
        }
        PartnerCommand::Change { details, .. } => {
            let key = if details.in_use {
                "trail-partner-changed"
            } else {
                "trail-partner-out-of-use"
            };
            t.get_with(key, "name", details.name.trim())
        }
        PartnerCommand::Delete { .. } => t.get("trail-partner-deleted"),
        PartnerCommand::SetSystem {
            system, new_code, ..
        } => {
            let key = match (new_code, system.own_network) {
                (true, false) => "trail-partner-system-code",
                (true, true) => "trail-partner-system-code-own-network",
                (false, false) => "trail-partner-system",
                (false, true) => "trail-partner-system-own-network",
            };
            t.get_with(key, "address", &system.address)
        }
        PartnerCommand::RemoveSystem { .. } => t.get("trail-partner-system-removed"),
    }
}
