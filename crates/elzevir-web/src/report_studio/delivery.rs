// SPDX-License-Identifier: GPL-3.0-or-later
//! The results sent to an account, and the destinations outside the accounts
//! (docs/specs/operations/reports.md, "Delivery of a report").

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::reports::delivery::{
    DESTINATION_NAME, DestinationChange, DestinationFields, DestinationId, mail_address,
};
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    DestinationForm, DestinationRow, Notice, ReportDestinations, ReportsSent, SentRow,
};
use serde::Deserialize;

use super::institution::{Opened, shown, status_of, told};
use super::questions::kept;
use crate::circulation::refused;
use crate::label_batches::moment;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where an account finds what is sent to it.
pub(super) const SENT: &str = "/equipe/relatorios/entregas";

/// Where the destinations are.
pub(crate) const DESTINATIONS: &str = "/equipe/relatorios/destinos";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(SENT, get(sent).post(set_address))
        .route(DESTINATIONS, get(destinations).post(change))
}

/// Whether the operator keeps the destinations.
pub(crate) fn keeps_destinations(state: &AppState, session: &ActiveSession) -> bool {
    state.reports.is_some() && session.identity.can(Permission::System)
}

fn done(state: &AppState, key: &str) -> Notice {
    Notice {
        text: state.inner.i18n.get(key),
        refused: false,
    }
}

/// `GET /equipe/relatorios/entregas`.
async fn sent(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match Opened::to_run(&state, &headers).await {
        Ok(opened) => show_sent(&state, &opened, None, None).await,
        Err(response) => response,
    }
}

async fn show_sent(
    state: &AppState,
    opened: &Opened,
    typed: Option<String>,
    notice: Option<Notice>,
) -> Response {
    let (account, today) = (opened.account.id, crate::patrons::today(state));
    let read = opened.read(move |reader| {
        Ok((
            reader.sent_to(account, today)?,
            reader.report_address(account)?,
        ))
    });
    let (sent, address) = match read.await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let unsaved = typed.is_some();
    let email = typed.or(address).unwrap_or_default();
    let rows = (sent.into_iter())
        .map(|sent| SentRow {
            address: format!("{}/{}", kept::list_of(sent.report_id), sent.result.id.0),
            title: sent.title,
            ran_at: moment(state, t, &sent.result.ran_at),
            lines: if sent.result.emptied {
                t.get("report-sent-emptied")
            } else {
                sent.result.lines.map_or_else(
                    || t.get("report-sent-closed"),
                    |lines| t.get_numbers("report-schedule-lines", &[("lines", lines)]),
                )
            },
            until: kept::until(t, &sent.result),
            from: (sent.result.ran_by).unwrap_or_else(|| t.get("trail-no-account")),
        })
        .collect();
    let page = ReportsSent {
        t,
        csrf: &opened.session.csrf,
        rows,
        email: &email,
        unsaved,
        mails: state.server.report_mail.is_some(),
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

#[derive(Deserialize)]
struct AddressForm {
    csrf: String,
    /// Empty takes the address away.
    #[serde(default)]
    email: String,
}

/// `POST /equipe/relatorios/entregas`: the address of the account.
async fn set_address(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AddressForm>,
) -> Response {
    let opened = match Opened::to_run(&state, &headers).await {
        Ok(opened) if opened.sent(&form.csrf) => opened,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let address = mail_address(&form.email);
    if address.is_none() && !form.email.trim().is_empty() {
        let notice = refused(t.get("report-sent-not-an-address"));
        return show_sent(&state, &opened, Some(form.email), Some(notice)).await;
    }
    let key = if address.is_some() {
        "report-sent-address-set"
    } else {
        "report-sent-address-gone"
    };
    let (reader, account) = (Arc::clone(&opened.reader), opened.account.id);
    let set = tokio::task::spawn_blocking(move || reader.set_report_address(account, address));
    match set.await.unwrap_or(Err(PreviewError::Unavailable)) {
        Ok(()) => show_sent(&state, &opened, None, Some(done(&state, key))).await,
        Err(failed) => match told(t, failed) {
            Ok(notice) => show_sent(&state, &opened, Some(form.email), Some(notice)).await,
            Err(response) => *response,
        },
    }
}

/// `GET /equipe/relatorios/destinos`.
async fn destinations(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match Opened::to_administer(&state, &headers).await {
        Ok(opened) => show(&state, &opened, None, None).await,
        Err(response) => response,
    }
}

/// The destinations, with the fields that were refused in the form they came from: that of a
/// new one without a number.
async fn show(
    state: &AppState,
    opened: &Opened,
    typed: Option<(Option<DestinationId>, DestinationForm)>,
    notice: Option<Notice>,
) -> Response {
    let listed = match opened.read(|reader| reader.destinations()).await {
        Ok(listed) => listed,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let typed_in = |of: Option<DestinationId>| {
        let typed = typed.as_ref().filter(|(typed_of, _)| *typed_of == of);
        typed.map(|(_, form)| form.clone())
    };
    let rows = (listed.into_iter())
        .map(|listed| {
            let read = listed.fields.mark();
            let DestinationFields {
                name,
                email,
                personal,
            } = listed.fields;
            DestinationRow {
                id: listed.id.0,
                personal: match (personal, listed.marked_by) {
                    (false, _) => t.get("report-destination-not-marked"),
                    (true, Some(who)) => t.get_with("report-destination-marked-by", "who", &who),
                    (true, None) => t.get("report-destination-marked"),
                },
                form: typed_in(Some(listed.id)).unwrap_or_else(|| DestinationForm {
                    name: name.clone(),
                    email: email.clone(),
                    personal,
                    unsaved: false,
                    read: read.as_str().to_owned(),
                }),
                name,
                email,
            }
        })
        .collect();
    let page = ReportDestinations {
        t,
        csrf: &opened.session.csrf,
        rows,
        new: typed_in(None).unwrap_or_default(),
        mails: state.server.report_mail.is_some(),
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

#[derive(Deserialize)]
struct ChangeForm {
    csrf: String,
    acao: Action,
    #[serde(default)]
    destino: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    email: String,
    pessoal: Option<String>,
    /// The mark of the destination as the form showed it.
    #[serde(default)]
    read: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Criar,
    Alterar,
    Apagar,
}

/// `POST /equipe/relatorios/destinos`.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ChangeForm>,
) -> Response {
    let opened = match Opened::to_administer(&state, &headers).await {
        Ok(opened) if opened.sent(&form.csrf) => opened,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let id = DestinationId(form.destino);
    let personal = form.pessoal.is_some();
    let fields = DestinationFields::typed(&form.nome, &form.email, personal);
    let (made, key) = match form.acao {
        Action::Criar => (
            fields.map(DestinationChange::Make),
            "report-destination-made",
        ),
        Action::Alterar => (
            fields.map(|fields| DestinationChange::Set(id, fields, ReadMark::sent(&form.read))),
            "report-destination-changed",
        ),
        Action::Apagar => (
            Some(DestinationChange::Delete(id, form.nome.clone())),
            "report-destination-deleted",
        ),
    };
    let typed = DestinationForm {
        name: form.nome,
        email: form.email,
        personal,
        unsaved: true,
        read: form.read,
    };
    let typed = match form.acao {
        Action::Criar => Some((None, typed)),
        Action::Alterar => Some((Some(id), typed)),
        Action::Apagar => None,
    };
    let Some(change) = made else {
        let most = DESTINATION_NAME.to_string();
        let notice = refused(t.get_with("report-destination-invalid", "most", &most));
        return show(&state, &opened, typed, Some(notice)).await;
    };
    let (reader, account) = (Arc::clone(&opened.reader), opened.account.id);
    let changed = tokio::task::spawn_blocking(move || reader.change_destination(account, change));
    match changed.await.unwrap_or(Err(PreviewError::Unavailable)) {
        Ok(()) => show(&state, &opened, None, Some(done(&state, key))).await,
        // Changed or deleted in another window.
        Err(PreviewError::Refused) => {
            let notice = refused(t.get("report-destination-gone"));
            show(&state, &opened, None, Some(notice)).await
        }
        Err(failed) => match told(t, failed) {
            Ok(notice) => show(&state, &opened, typed, Some(notice)).await,
            Err(response) => *response,
        },
    }
}
