// SPDX-License-Identifier: GPL-3.0-or-later
//! What a checkout would give, before it happens and without writing any of it: for a patron
//! category on the rules page, and for one patron from their record
//! (docs/specs/circulation/loan-simulator.md).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::circulation_rules::{CirculationRefusal, RuleBook, RuleKind};
use elzevir_app::loan_simulator::{
    Answer, Borrower, Lent, NothingToSimulate, Simulated, SimulatedLoan,
};
use elzevir_app::loans::CheckoutRefusal;
use elzevir_app::patrons::{PatronCommand, PatronDeskError};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_web_templates::{Choice, I18n, SimulatorAnswer, StaffLoanSimulator};
use jiff::Zoned;
use serde::Deserialize;

use crate::circulation::{due_text, now};
use crate::circulation_rules::{Names, choices, chosen, names, open_for, row};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render, staff_bar};

/// The simulator of the rules.
const PATH: &str = "/equipe/admin/regras/simular";

/// The rules told with the answer, in this order (item 7).
const TOLD: [&str; 13] = [
    "issuelength",
    "lengthunit",
    "hardduedate",
    "maxissueqty",
    "patron_maxissueqty",
    "renewalsallowed",
    "renewalperiod",
    "fine",
    "chargeperiod",
    "finedays",
    "reservesallowed",
    "holds_per_record",
    "onshelfholds",
];

/// Both pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/regras/simular", get(of_the_rules))
        .route("/equipe/leitores/{id}/simular", get(of_a_patron))
}

/// What the form asks.
#[derive(Default, Deserialize)]
struct Asked {
    category: Option<i64>,
    policy: Option<i64>,
    branch: Option<i64>,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    data: String,
}

/// `GET /equipe/admin/regras/simular`: for any patron of a category (items 1 and 2).
///
/// Koha has none: `smart-rules.pl` shows the rules, and whoever reads them works out which
/// one applies.
async fn of_the_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, book) = match open_for(&state, &headers, &staff_bar::POLICIES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let borrower = chosen(asked.category).map(|id| Borrower::Category(PatronCategoryId(id)));
    let t = &state.inner.i18n;
    let back = ("/equipe/admin/regras".to_owned(), t.get("tool-rules"));
    let who = Who {
        borrower,
        patron: None,
        action: PATH.to_owned(),
        back,
    };
    page(&state, &session, book, who, &asked).await
}

/// `GET /equipe/leitores/{id}/simular`: for one patron, with their loans, debts and
/// restrictions (item 3). The gate of the patron's record stands in front of the address.
async fn of_a_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let (Some(book), Some(desk)) = (state.rules.clone(), state.patrons.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !staff_bar::circulates(&state, &session) {
        return crate::refusal::lacks(&[Permission::OperateDesk]);
    }
    let id = PatronId(id);
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let patron = desk.patron(id)?;
        if patron.is_some() {
            // What a person may borrow is of their record, so this is an opening of it.
            desk.apply(actor, PatronCommand::View(id))?;
        }
        Ok::<_, PatronDeskError>(patron)
    });
    let patron = match read.await {
        Ok(Ok(Some(patron))) => patron,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return crate::patrons::failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let who = Who {
        borrower: Some(Borrower::Patron(id)),
        patron: Some(crate::patrons::full_name(
            &patron.fields.surname,
            patron.fields.called(),
        )),
        action: format!("/equipe/leitores/{}/simular", id.0),
        back: (
            format!("/equipe/leitores/{}", id.0),
            t.get("simulator-back-to-patron"),
        ),
    };
    page(&state, &session, book, who, &asked).await
}

/// Of whom the page is.
struct Who {
    borrower: Option<Borrower>,
    /// The patron's name, when it is one patron.
    patron: Option<String>,
    action: String,
    back: (String, String),
}

/// The moment of the checkout: the day typed at the time it is now, or now.
fn moment(typed: &str, now: Zoned) -> Option<Zoned> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(now);
    }
    let day: jiff::civil::Date = typed.parse().ok()?;
    day.to_datetime(now.time())
        .to_zoned(now.time_zone().clone())
        .ok()
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    book: Arc<dyn RuleBook>,
    who: Who,
    asked: &Asked,
) -> Response {
    let t = &state.inner.i18n;
    let Some(names) = names(state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let desk = match chosen(asked.branch) {
        Some(id) => Some(BranchId(id)),
        None => crate::active_branch::active(state, session).await,
    }
    .or_else(|| names.branches.first().map(|branch| branch.id));
    let policy = chosen(asked.policy).map(PolicyId);
    let barcode = asked.codigo.trim();
    let lent = if barcode.is_empty() {
        policy.map(Lent::Policy)
    } else {
        Some(Lent::Item(barcode.to_owned()))
    };
    let now = now(state);
    let at = moment(&asked.data, now.clone());
    let (mut refused, mut answer) = (None, None);
    let mut status = StatusCode::OK;
    if at.is_none() {
        refused = Some(t.get("simulator-bad-day"));
        status = StatusCode::UNPROCESSABLE_ENTITY;
    }
    if let (Some(borrower), Some(lent), Some(desk), Some(at)) = (who.borrower, lent, desk, &at) {
        let loan = SimulatedLoan {
            borrower,
            lent,
            desk,
            by: Some(session.identity.id),
            at: at.clone(),
        };
        let read = move || {
            Ok::<_, elzevir_app::circulation_rules::CirculationDeskError>((
                book.simulate(&loan)?,
                book.rules()?,
            ))
        };
        match tokio::task::spawn_blocking(read).await {
            Ok(Ok((Ok(found), rules))) => {
                answer = Some(told(state, session, &names, (&found, &rules, at.date())).await);
            }
            Ok(Ok((Err(nothing), _))) => {
                status = StatusCode::NOT_FOUND;
                refused = Some(t.get(match nothing {
                    NothingToSimulate::UnknownPatron => "simulator-unknown-patron",
                    NothingToSimulate::UnknownBarcode => "simulator-unknown-barcode",
                }));
            }
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
    let category = chosen(asked.category).map(PatronCategoryId);
    let body = render(&StaffLoanSimulator {
        t,
        action: who.action,
        back: who.back,
        categories: if who.patron.is_some() {
            Vec::new()
        } else {
            let rows = names
                .categories
                .iter()
                .map(|(id, name)| (*id, id.0, name.clone()));
            to_choose(t, choices(t, rows, category))
        },
        patron: who.patron,
        policies: to_choose(
            t,
            choices(
                t,
                names
                    .policies
                    .iter()
                    .map(|row| (row.id, row.id.0, row.name.clone())),
                policy,
            ),
        ),
        branches: names
            .branches
            .iter()
            .map(|row| Choice {
                id: row.id.0,
                name: row.name.clone(),
                chosen: desk == Some(row.id),
            })
            .collect(),
        barcode: barcode.to_owned(),
        day: at.unwrap_or(now).date().to_string(),
        refused,
        answer,
    });
    (status, body).into_response()
}

/// A list whose first line asks for a choice: a simulation is of one category and one policy,
/// never of any.
fn to_choose(t: &I18n, mut list: Vec<Choice>) -> Vec<Choice> {
    if let Some(first) = list.first_mut() {
        first.name = t.get("simulator-choose");
    }
    list
}

/// The answer in words (items 4 to 7).
async fn told(
    state: &AppState,
    session: &ActiveSession,
    names: &Names,
    (found, rules, on): (&Simulated, &[CirculationRule], jiff::civil::Date),
) -> SimulatorAnswer {
    let t = &state.inner.i18n;
    let [branch, category, policy] = names.scope(t, &found.scope);
    let (verdict, reasons) = match &found.answer {
        Answer::Lends => ("simulator-yes", Vec::new()),
        Answer::ByTheRules => ("simulator-by-the-rules", Vec::new()),
        Answer::NoLoans => ("simulator-no-loans", Vec::new()),
        Answer::Stops(refusal) => {
            let asks = matches!(
                refusal,
                CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(_))
            );
            let verdict = if asks {
                "simulator-asks"
            } else {
                "simulator-no"
            };
            let reasons = crate::loan_refusals::explained(state, session, refusal).await;
            (verdict, reasons)
        }
    };
    SimulatorAnswer {
        case: t.get_texts(
            "simulator-case",
            &[
                ("branch", &branch),
                ("category", &category),
                ("policy", &policy),
            ],
        ),
        verdict: t.get(verdict),
        reasons,
        due: found
            .due
            .as_ref()
            .map_or_else(|| t.get("simulator-no-due"), |due| due_text(t, due)),
        closed: found
            .without_closed_days
            .as_ref()
            .map(|open| t.get_with("simulator-closed-days", "date", &due_text(t, open))),
        rules: TOLD
            .iter()
            .filter_map(|name| RuleKind::from_koha_name(name))
            .map(|kind| row(t, names, rules, &found.scope, (None, on), kind))
            .collect(),
    }
}
