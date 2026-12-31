// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/pedidos-de-devolucao`: the loans asked to be returned sooner; and
//! `/equipe/circulacao/pedidos-de-devolucao/{hold}`: asking for one for a hold, and taking the
//! request back (docs/specs/circulation/recall.md, items 19 to 24). Nothing here names a
//! patron: the queue of the title does.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::loans::LoanDesk;
use elzevir_app::recalls::{AskRecall, LoanId, OpenRecall, RecallCommand, RecallOfHold};
use elzevir_app::staff::Permission;
use elzevir_domain::hold::HoldId;
use elzevir_web_templates::{I18n, Notice, OpenRecallRow, RecallView, StaffRecall, StaffRecalls};
use jiff::Zoned;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{due_text, now, ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the list.
pub(crate) const PATH: &str = "/equipe/circulacao/pedidos-de-devolucao";

/// How many recalls a page of the list has.
const PER_PAGE: usize = 50;

/// The address of the recall of `hold`.
pub(crate) fn address(hold: HoldId) -> String {
    format!("{PATH}/{}", hold.0)
}

/// The routes of the two pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(list)).route(
        "/equipe/circulacao/pedidos-de-devolucao/{hold}",
        get(show).post(change),
    )
}

fn allowed(session: &ActiveSession) -> bool {
    crate::waiting_holds::sees_waiting_holds(session)
        && session.identity.can(Permission::ManageRecalls)
}

/// Whether the operator asks for loans to be returned sooner: the module is on, and the
/// account has the permission with that of the holds (item 24).
pub(crate) fn recalls(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.has_recalls() && state.loans.is_some() && allowed(session)
}

/// The session and the desk, or the answer to give.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn LoanDesk>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(loans) = state.loans.clone().filter(|_| state.modules.has_recalls()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !allowed(&session) {
        return Err(Box::new(crate::refusal::lacking(&session, allowed)));
    }
    Ok((session, loans))
}

/// What the address of the list asks for.
#[derive(Default, Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    pagina: String,
}

fn list_address(page: usize) -> String {
    format!("{PATH}?pagina={page}")
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn list_row(t: &I18n, recall: OpenRecall, now: &Zoned) -> OpenRecallRow {
    let due = due_text(t, &recall.due);
    OpenRecallRow {
        url: address(recall.hold),
        title: recall.title,
        barcode: recall.barcode,
        due: if recall.due < *now {
            t.get_with("loan-due-late", "date", &due)
        } else {
            due
        },
        before: due_text(t, &recall.before),
        asked_on: shown(t, recall.asked_at.date()),
    }
}

/// `GET /equipe/circulacao/pedidos-de-devolucao`: the open recalls, by due date (item 22).
///
/// Koha: `recalls/recalls_queue.pl`, `recalls/recalls_overdue.pl`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Response {
    let (_, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(open)) = tokio::task::spawn_blocking(move || loans.open_recalls()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let total = open.len();
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = params.pagina.trim().parse().unwrap_or(1).max(1);
    if page > pages {
        return Redirect::to(&list_address(pages)).into_response();
    }
    let t = &state.inner.i18n;
    let now = now(&state);
    let first = (page - 1) * PER_PAGE;
    let rows: Vec<OpenRecallRow> = open
        .into_iter()
        .skip(first)
        .take(PER_PAGE)
        .map(|recall| list_row(t, recall, &now))
        .collect();
    render(&StaffRecalls {
        t,
        total: t.get_numbers("recalls-total", &[("count", number(total))]),
        range: (pages > 1).then(|| {
            t.get_numbers(
                "recalls-range",
                &[
                    ("first", number(first + 1)),
                    ("last", number(first + rows.len())),
                    ("total", number(total)),
                ],
            )
        }),
        rows,
        previous_url: (page > 1).then(|| list_address(page - 1)),
        next_url: (page < pages).then(|| list_address(page + 1)),
    })
}

/// `GET /equipe/circulacao/pedidos-de-devolucao/{hold}` (items 19 and 20).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let hold = HoldId(hold);
    let notices = match after_post::take(&state, &headers, &session, &address(hold)) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    };
    page(&state, &session, hold, (StatusCode::OK, notices)).await
}

/// The page of `hold`, under what was just said.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    hold: HoldId,
    (status, mut notices): (StatusCode, Vec<Notice>),
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = now(state);
    let read = tokio::task::spawn_blocking(move || loans.recall_of(hold, &at)).await;
    let t = &state.inner.i18n;
    let (title, instance, view) = match read {
        Ok(Ok(Some(RecallOfHold::Open(open)))) => {
            let view = RecallView::Open {
                barcode: open.barcode,
                due: due_text(t, &open.due),
                before: (open.before != open.due).then(|| due_text(t, &open.before)),
                asked_on: shown(t, open.asked_at.date()),
            };
            (open.title, Some(open.instance), view)
        }
        Ok(Ok(Some(RecallOfHold::Possible(may)))) => {
            let view = RecallView::Possible {
                barcode: may.barcode,
                due: due_text(t, &may.due),
                sooner: may.sooner.as_ref().map(|due| due_text(t, due)),
                passes: (may.passes > 0)
                    .then(|| t.get_numbers("recall-passes", &[("count", number(may.passes))])),
                loan: may.loan.0,
                due_shown: may.due.to_string(),
            };
            (may.title, Some(may.instance), view)
        }
        Ok(Ok(Some(RecallOfHold::Refused {
            title,
            instance,
            refusal,
        }))) => {
            // What was just said already explains it.
            if notices.is_empty() {
                notices = crate::loan_refusals::explained(
                    state,
                    session,
                    &elzevir_app::recalls::RecallRefused::from(refusal).into(),
                )
                .await;
            }
            (title, Some(instance), RecallView::Nothing)
        }
        Ok(Ok(None)) => {
            if notices.is_empty() {
                notices = vec![refused(t.get("recall-error-not-in-queue"))];
            }
            (t.get("recall-title"), None, RecallView::Nothing)
        }
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut response = render(&StaffRecall {
        t,
        csrf: &session.csrf,
        address: address(hold),
        title,
        queue_url: instance.map(|instance| crate::hold_queue::url(instance.0)),
        list_url: PATH,
        notices,
        view,
    });
    *response.status_mut() = status;
    response
}

/// The posted form.
#[derive(Deserialize)]
pub(crate) struct Fields {
    csrf: String,
    /// `pedir` or `retirar`.
    op: String,
    /// The loan and its due date on the page, for `pedir`.
    #[serde(default)]
    emprestimo: String,
    #[serde(default)]
    prazo: String,
}

/// `POST /equipe/circulacao/pedidos-de-devolucao/{hold}`.
///
/// Koha: `Koha::Recalls::add_recall` and `Koha::Recall::set_cancelled`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let hold = HoldId(hold);
    let (command, said) = match fields.op.as_str() {
        "pedir" => {
            let (Ok(loan), Ok(due)) = (fields.emprestimo.parse(), fields.prazo.parse::<Zoned>())
            else {
                return (StatusCode::BAD_REQUEST, "bad loan").into_response();
            };
            let asked = AskRecall {
                hold,
                loan: LoanId(loan),
                due,
                at: now(&state),
                patron: None,
            };
            (RecallCommand::Ask(asked), "recall-asked")
        }
        "retirar" => (RecallCommand::Withdraw(hold), "recall-withdrawn"),
        _ => return (StatusCode::BAD_REQUEST, "unknown act").into_response(),
    };
    let actor = session.identity.id;
    let command = CirculationCommand::Recall(command);
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let answer = match done {
        Ok(Ok(output)) => {
            let said = match output {
                CirculationOutput::Recalled(done) if done.told => "recall-asked-told",
                _ => said,
            };
            let address = address(hold);
            let notices = Kept::Notices(vec![ok(t.get(said))]);
            let to = (address.as_str(), address.as_str());
            match after_post::see_other(&state, (&headers, &session), to, notices) {
                Ok(response) => return response,
                Err(_) => (StatusCode::OK, vec![ok(t.get(said))]),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::loan_refusals::explained(&state, &session, &refusal).await,
        ),
        Ok(Err(CirculationDeskError::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            vec![refused(t.get("circulation-busy"))],
        ),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    page(&state, &session, hold, answer).await
}
