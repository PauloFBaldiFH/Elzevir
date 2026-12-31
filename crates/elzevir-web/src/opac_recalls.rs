// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron asks, on the OPAC, for the book of their own hold to be returned sooner, and
//! withdraws the request (docs/specs/circulation/recall.md, items 32 to 35).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::recalls::{
    AskRecall, LoanId, RecallCommand, RecallOfHold, RecallRefused, RowRecall,
};
use elzevir_domain::hold::HoldId;
use elzevir_domain::recall::RecallRefusal;
use elzevir_web_templates::{I18n, OpacHoldRow, OpacRecall, OpacRecallLink, OpacRecallView};
use jiff::Zoned;
use serde::Deserialize;

use crate::circulation::{due_text, now};
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// The route of the request.
pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/conta/reservas/{hold}/devolucao",
        axum::routing::get(form).post(act),
    )
}

/// Says on each row whether its book was asked back, or may be. The row of a request for any
/// edition speaks for the first of its editions that has something to say.
pub(crate) fn mark(t: &I18n, rows: &mut [OpacHoldRow], recalls: &BTreeMap<HoldId, RowRecall>) {
    for row in rows {
        let holds = std::iter::once(row.id).chain(row.editions.iter().map(|one| one.hold));
        row.recall = holds
            .filter_map(|hold| Some((hold, recalls.get(&HoldId(hold))?)))
            .map(|(hold, recall)| OpacRecallLink {
                hold,
                asked: match recall {
                    RowRecall::Asked(due) => {
                        Some(t.get_with("opac-recall-asked", "date", &due_text(t, due)))
                    }
                    RowRecall::Offered => None,
                },
            })
            .next();
    }
}

/// The account's notice code for a request that is not made now.
const fn refusal_code(refusal: &RecallRefused) -> &'static str {
    match refusal {
        RecallRefused::Changed => "devolucao_mudou",
        RecallRefused::NoRecall => "devolucao_sem_pedido",
        RecallRefused::Rules(RecallRefusal::OnShelf { .. }) => "devolucao_na_estante",
        RecallRefused::Rules(
            RecallRefusal::TooMany { .. } | RecallRefusal::TooManyOnRecord { .. },
        ) => "devolucao_limite",
        RecallRefused::Rules(_) => "devolucao_nao",
    }
}

fn to_account(code: &str) -> Response {
    Redirect::to(&format!("/conta?aviso={code}#holds-title")).into_response()
}

/// The desk, and the patron signed in.
type Opened = (Arc<dyn LoanDesk>, Live<PatronIdentity>);

/// The desk and the patron signed in, while the module is on; otherwise the answer.
fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(desk) = state.loans.clone().filter(|_| state.modules.has_recalls()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    current_patron(state, headers)
        .map(|session| (desk, session))
        .ok_or_else(|| Box::new(Redirect::to("/conta/entrar").into_response()))
}

/// `GET /conta/reservas/{hold}/devolucao`.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
) -> Response {
    let (desk, session) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (patron, at) = (session.identity.id, now(&state));
    let read = tokio::task::spawn_blocking(move || desk.patron_recall(patron, HoldId(hold), &at));
    let recall = match read.await {
        Ok(Ok(Some(recall))) => recall,
        // Someone else's hold, or one already gone: nothing to tell.
        Ok(Ok(None)) => return Redirect::to("/conta").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let (title, view) = match recall {
        RecallOfHold::Open(open) => {
            let due = due_text(t, &open.due);
            (open.title, OpacRecallView::Open { due })
        }
        RecallOfHold::Possible(may) => {
            let view = OpacRecallView::Possible {
                due: due_text(t, &may.due),
                sooner: may.sooner.as_ref().map(|due| due_text(t, due)),
                loan: may.loan.0,
                due_shown: may.due.to_string(),
            };
            (may.title, view)
        }
        RecallOfHold::Refused { refusal, .. } => {
            return to_account(refusal_code(&RecallRefused::Rules(refusal)));
        }
    };
    no_store(render(&OpacRecall {
        t,
        csrf: &session.csrf,
        action: format!("/conta/reservas/{hold}/devolucao"),
        title,
        view,
    }))
}

/// Fields of the page.
#[derive(Deserialize)]
struct RecallFields {
    csrf: String,
    op: String,
    /// The loan shown, when it asks.
    #[serde(default)]
    emprestimo: String,
    /// Its due date, when it asks.
    #[serde(default)]
    prazo: String,
}

/// `POST /conta/reservas/{hold}/devolucao`.
///
/// Koha: `opac/opac-recall.pl`, `cud-request` and `cud-cancel`
async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(fields): Form<RecallFields>,
) -> Response {
    let (desk, session) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let (hold, patron) = (HoldId(hold), Some(session.identity.id));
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
                patron,
            };
            (RecallCommand::Ask(asked), "devolucao_pedida")
        }
        "retirar" => (
            RecallCommand::OwnWithdraw { hold, patron },
            "devolucao_retirada",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown act").into_response(),
    };
    let command = CirculationCommand::Recall(command);
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => to_account(said),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Recall(refusal)))) => {
            to_account(refusal_code(&refusal))
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
