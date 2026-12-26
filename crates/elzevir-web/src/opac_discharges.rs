// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/nada-consta`: the patron asks for the statement that they owe nothing, follows the
//! request and prints what was issued (docs/specs/circulation/discharge.md, items 21 to 22).
//!
//! Koha: `opac/opac-discharge.pl`

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationRefusal};
use elzevir_app::discharges::{
    AskDischarge, Discharge, DischargeCommand, DischargeId, DischargeRefusal, Discharges,
    PatronRequests, WithdrawDischarge,
};
use elzevir_app::loans::{LoanDesk, PatronLoan};
use elzevir_domain::catalog::Money;
use elzevir_domain::discharge::{DischargeFacts, DischargeKind, discharge_obstacles};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_web_templates::{I18n, Notice, OpacDischargeRow, OpacDischargeWaiting, OpacDischarges};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{now, ok, refused};
use crate::discharge_requests::obstacle_text;
use crate::discharges::{kind_key, loan_text, paper, shown_paper};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page.
const PATH: &str = "/conta/nada-consta";

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(page).post(ask))
        .route("/conta/nada-consta/{discharge}/desistir", post(withdraw))
        .route("/conta/nada-consta/{discharge}/declaracao", get(print))
}

/// What the page reads and writes with.
#[derive(Clone)]
struct Ports {
    loans: Arc<dyn LoanDesk>,
    discharges: Arc<dyn Discharges>,
}

/// `None` where patrons have no account or the library keeps no loans.
fn ports(state: &AppState) -> Option<Ports> {
    state.accounts.as_ref()?;
    Some(Ports {
        loans: state.loans.clone()?,
        discharges: state.loan_words.discharges.clone()?,
    })
}

/// Where the account leads to: the page, while the library issues statements or the patron
/// has one or a request (item 21b). A failed reading leaves the link out.
pub(crate) async fn link(
    state: &AppState,
    patron: PatronId,
    policy: &CirculationPolicy,
) -> Option<&'static str> {
    let ports = ports(state)?;
    if policy.use_discharge().value {
        return Some(PATH);
    }
    let has = tokio::task::spawn_blocking(move || {
        let issued = ports.discharges.discharges(patron).ok()?;
        let requests = ports.discharges.requests(patron).ok()?;
        Some(!issued.is_empty() || requests.waiting.is_some())
    });
    has.await.ok().flatten()?.then_some(PATH)
}

/// What the page shows of the patron.
struct Own {
    loans: Vec<PatronLoan>,
    owed: Money,
    issued: Vec<Discharge>,
    requests: PatronRequests,
}

fn read(ports: &Ports, patron: PatronId, today: Date) -> Result<Own, CirculationDeskError> {
    Ok(Own {
        loans: ports.loans.loans(patron, None, today)?,
        owed: ports.loans.owed(patron)?,
        issued: ports.discharges.discharges(patron)?,
        requests: ports.discharges.requests(patron)?,
    })
}

/// What a form did, before the redirect.
#[derive(Clone, Copy)]
enum Done {
    /// Asked: it waits, or was issued at once.
    Asked,
    Withdrawn,
}

/// Query string of the page after a form.
#[derive(Deserialize)]
struct PageParams {
    /// `pedido` or `retirado`.
    aviso: Option<String>,
}

/// `GET /conta/nada-consta`.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(PATH);
    };
    let done = match params.aviso.as_deref() {
        Some("pedido") => Some(Done::Asked),
        Some("retirado") => Some(Done::Withdrawn),
        _ => None,
    };
    show(&state, (session.identity.id, &session.csrf), done, None).await
}

/// The page of `patron`, after what a form did or with why it was refused.
async fn show(
    state: &AppState,
    (patron, csrf): (PatronId, &str),
    done: Option<Done>,
    refusal: Option<Notice>,
) -> Response {
    let Some(ports) = ports(state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let offered = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy.use_discharge().value,
        Err(status) => return status.into_response(),
    };
    let today = now(state).date();
    let own = tokio::task::spawn_blocking(move || read(&ports, patron, today)).await;
    let Ok(Ok(own)) = own else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if !offered && own.issued.is_empty() && own.requests.waiting.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let t = &state.inner.i18n;
    let status = if refusal.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let said = done.map(|done| {
        ok(t.get(match done {
            Done::Asked if own.requests.waiting.is_some() => "opac-discharge-asked",
            Done::Asked => "opac-discharge-issued-now",
            Done::Withdrawn => "opac-discharge-withdrawn",
        }))
    });
    let mut response = render(&view(
        t,
        csrf,
        &own,
        View {
            offered,
            prints: state.printer.is_some() && state.patrons.is_some(),
            notice: refusal.or(said),
        },
    ));
    *response.status_mut() = status;
    no_store(response)
}

/// What the page needs besides the patron's own.
struct View {
    offered: bool,
    prints: bool,
    notice: Option<Notice>,
}

fn view<'a>(t: &'a I18n, csrf: &'a str, own: &Own, said: View) -> OpacDischarges<'a> {
    let stopped = discharge_obstacles(&DischargeFacts {
        loans: own.loans.len(),
        owed: own.owed,
    });
    let closed = own.issued.iter().find(|issued| issued.closes());
    let asks = said.offered && closed.is_none() && own.requests.waiting.is_none();
    OpacDischarges {
        t,
        csrf,
        notice: said.notice,
        closed: closed.map(|closed| t.get_with("opac-discharge-closed", "date", &day(t, closed))),
        waiting: own
            .requests
            .waiting
            .as_ref()
            .map(|waiting| OpacDischargeWaiting {
                id: waiting.id.0,
                text: t.get_texts(
                    "opac-discharge-waiting",
                    &[
                        ("kind", &t.get(kind_key(waiting.kind))),
                        ("date", &shown(t, waiting.asked.date())),
                    ],
                ),
            }),
        declined: own.requests.declined.as_ref().map(|declined| {
            (
                t.get_texts(
                    "opac-discharge-declined",
                    &[
                        ("kind", &t.get(kind_key(declined.kind))),
                        ("date", &shown(t, declined.at.date())),
                    ],
                ),
                declined.reason.clone(),
            )
        }),
        asks: asks && stopped.is_empty(),
        stopped: if asks {
            stopped
                .iter()
                .map(|obstacle| obstacle_text(t, *obstacle))
                .collect()
        } else {
            Vec::new()
        },
        loans: own.loans.iter().map(|loan| loan_text(t, loan)).collect(),
        issued: own.issued.iter().map(|issued| row(t, issued)).collect(),
        prints: said.prints,
    }
}

fn day(t: &I18n, issued: &Discharge) -> String {
    shown(t, issued.issued.date())
}

fn row(t: &I18n, issued: &Discharge) -> OpacDischargeRow {
    let on = t.get_with("discharges-issued-on", "date", &day(t, issued));
    OpacDischargeRow {
        id: issued.id.0,
        kind: t.get(kind_key(issued.kind)),
        issued: match &issued.branch {
            Some(branch) => format!("{on} · {branch}"),
            None => on,
        },
        code: issued.code.as_ref().map_or_else(
            || t.get("discharges-no-code"),
            |code| t.get_with("discharges-code", "code", &code.to_string()),
        ),
        reversed: issued.reversed.as_ref().map(|reversal| {
            if crate::discharges::lifted_before(issued) {
                return t.get("opac-discharge-lifted-before");
            }
            t.get_with(
                "opac-discharge-reversed",
                "date",
                &shown(t, reversal.at.date()),
            )
        }),
    }
}

/// The form that asks for a statement.
#[derive(Deserialize)]
struct AskForm {
    csrf: String,
    /// `on_date` or `closing`.
    #[serde(default)]
    tipo: String,
    /// That the patron is leaving the library, checked for a closing.
    saindo: Option<String>,
}

/// `POST /conta/nada-consta`: the patron asks (item 21).
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AskForm>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(PATH);
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let Some(kind) = DischargeKind::from_name(&form.tipo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let own = (session.identity.id, session.csrf.as_str());
    if kind == DischargeKind::Closing && form.saindo.is_none() {
        let unsaid = refused(state.inner.i18n.get("opac-discharge-closing-unconfirmed"));
        return show(&state, own, None, Some(unsaid)).await;
    }
    let command = DischargeCommand::Ask(AskDischarge {
        patron: own.0,
        kind,
        desk: None,
        at: now(&state),
    });
    send(&state, own, command, "pedido").await
}

/// The form that takes a request back.
#[derive(Deserialize)]
struct WithdrawForm {
    csrf: String,
}

/// `POST /conta/nada-consta/{id}/desistir`: the patron takes the request back (item 21).
async fn withdraw(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(request): Path<i64>,
    Form(form): Form<WithdrawForm>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(PATH);
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let own = (session.identity.id, session.csrf.as_str());
    let command = DischargeCommand::Withdraw(WithdrawDischarge {
        patron: own.0,
        request: DischargeId(request),
        at: now(&state),
    });
    send(&state, own, command, "retirado").await
}

/// Sends the patron's own command and answers with the page: `done` names its message.
async fn send(
    state: &AppState,
    own: (PatronId, &str),
    command: DischargeCommand,
    done: &str,
) -> Response {
    let Some(ports) = ports(state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::task::spawn_blocking(move || ports.discharges.send_own(command)).await {
        Ok(Ok(_)) => Redirect::to(&format!("{PATH}?aviso={done}")).into_response(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Discharge(refusal)))) => {
            let why = refused(refusal_text(&state.inner.i18n, &refusal));
            show(state, own, None, Some(why)).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Why the patron's command was refused, said to the patron.
fn refusal_text(t: &I18n, refusal: &DischargeRefusal) -> String {
    match refusal {
        DischargeRefusal::Obstacles(_) => t.get("opac-discharge-refused"),
        DischargeRefusal::ClosedAlready { on, .. } => {
            t.get_with("opac-discharge-closed", "date", &shown(t, *on))
        }
        DischargeRefusal::AskedAlready { on } => {
            t.get_with("opac-discharge-asked-already", "date", &shown(t, *on))
        }
        DischargeRefusal::NotOffered => t.get("opac-discharge-not-offered"),
        // The others are of the staff's commands and do not come here.
        _ => t.get("opac-discharge-not-waiting"),
    }
}

/// `GET /conta/nada-consta/{id}/declaracao`: the patron's own statement as a PDF. One
/// reversed is no longer printed (item 17).
///
/// Koha: `Koha::Patron::Discharge::generate_as_pdf`
async fn print(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(discharge): Path<i64>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(PATH);
    };
    let (Some(ports), Some(patrons), Some(printer)) =
        (ports(&state), state.patrons.clone(), state.printer.clone())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let patron = session.identity.id;
    let words = state.clone();
    let typeset = tokio::task::spawn_blocking(move || {
        let issued = ports.discharges.discharges(patron).ok()?;
        let issued = issued
            .iter()
            .find(|issued| issued.id.0 == discharge && issued.reversed.is_none());
        let (Some(issued), Some(patron)) = (issued, patrons.patron(patron).ok()?) else {
            return Some(None);
        };
        let site = words.inner.config.public_address.as_deref();
        let paper = paper(&words.inner.i18n, site, &patron, issued);
        printer.discharge(&paper).ok().map(Some)
    })
    .await;
    no_store(match typeset {
        Ok(Some(Some(pdf))) => shown_paper(pdf),
        Ok(Some(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(None) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    })
}
