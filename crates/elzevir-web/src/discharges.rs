// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/{id}/quitacao`: the statements that a patron owes nothing
//! (docs/specs/circulation/discharge.md, items 1 to 11).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::discharges::{Discharge, DischargeCommand, DischargeReader, IssueDischarge};
use elzevir_app::loans::{LoanDesk, PatronLoan};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDesk};
use elzevir_app::printing::DischargePaper;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use elzevir_domain::discharge::{
    DischargeFacts, DischargeKind, DischargeObstacle, discharge_obstacles,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{DischargeRow, I18n, Notice, StaffDischarges, StoppedBy};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{due_text, money, now, ok, refusal_notices, refused, unavailable};
use crate::patrons::{failed, full_name, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The routes of the statements.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route(
            "/equipe/leitores/{id}/quitacao",
            get(discharges).post(issue),
        )
        .route(
            "/equipe/leitores/{id}/quitacao/{discharge}/declaracao",
            get(print),
        )
}

/// Whether the operator issues statements, at the desk (item 10).
pub(crate) fn issues_discharges(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::circulates(state, session)
        && state.loan_words.discharges.is_some()
        && session.identity.can(Permission::IssueDischarges)
}

/// Whether the record leads to the page: the library issues statements, and so does the
/// operator (item 11).
pub(crate) fn offered(state: &AppState, session: &ActiveSession, chosen: bool) -> bool {
    chosen && issues_discharges(state, session)
}

/// What the page works with.
struct Desk {
    session: ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    loans: Arc<dyn LoanDesk>,
    discharges: Arc<dyn DischargeReader>,
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Desk, Box<Response>> {
    let (session, patrons, loans) = crate::circulation::open(state, headers)?;
    if !session.identity.can(Permission::IssueDischarges) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::IssueDischarges,
        ])));
    }
    let Some(discharges) = state.loan_words.discharges.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Desk {
        session,
        patrons,
        loans,
        discharges,
    })
}

fn address(patron: PatronId) -> String {
    format!("{}/quitacao", after_post::record_page(patron))
}

/// `GET /equipe/leitores/{id}/quitacao`.
async fn discharges(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let patron = PatronId(id);
    let notices = match after_post::take(&state, &headers, &desk.session, &address(patron)) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    };
    page(&state, desk, patron, notices).await
}

/// What the page says about the patron.
struct Read {
    patron: Patron,
    issued: Vec<Discharge>,
    loans: Vec<PatronLoan>,
    owed: Money,
    warned: Warned,
}

/// What the staff are told before issuing, and stops nothing (item 5).
struct Warned {
    credit: Money,
    guarantees_owe: Money,
    holds: usize,
    restrictions: usize,
}

fn read(
    desk: &Desk,
    patron: PatronId,
    today: jiff::civil::Date,
) -> Result<Option<Read>, elzevir_app::patrons::PatronDeskError> {
    let Some(stored) = desk.patrons.patron(patron)? else {
        return Ok(None);
    };
    // The opening is logged before the data leaves the server.
    desk.patrons
        .apply(desk.session.identity.id, PatronCommand::View(patron))?;
    let account = desk.loans.account(patron).map_err(unavailable)?;
    let credit = account
        .iter()
        .map(|line| line.outstanding.0.min(0))
        .fold(0_i64, i64::saturating_add);
    let warned = Warned {
        credit: Money(credit.saturating_neg()),
        guarantees_owe: desk
            .discharges
            .guarantees_owe(patron)
            .map_err(unavailable)?,
        holds: desk.loans.holds(patron).map_err(unavailable)?.len(),
        restrictions: desk
            .loans
            .restrictions(patron, today)
            .map_err(unavailable)?
            .len(),
    };
    Ok(Some(Read {
        patron: stored,
        issued: desk.discharges.discharges(patron).map_err(unavailable)?,
        loans: desk.loans.loans(patron).map_err(unavailable)?,
        owed: desk.loans.owed(patron).map_err(unavailable)?,
        warned,
    }))
}

/// The page of `patron`, whose opening is logged as one of the record is.
async fn page(
    state: &AppState,
    desk: Desk,
    patron: PatronId,
    mut notices: Vec<Notice>,
) -> Response {
    let offered = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy.use_discharge().value,
        Err(status) => return status.into_response(),
    };
    let today = now(state).date();
    let csrf = desk.session.csrf.clone();
    let found = match tokio::task::spawn_blocking(move || read(&desk, patron, today)).await {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let refusal = notices.iter().any(|notice| notice.refused);
    if !offered && !refusal {
        notices.push(refused(t.get("discharges-not-offered")));
    }
    let stopped = discharge_obstacles(&DischargeFacts {
        loans: found.loans.len(),
        owed: found.owed,
    });
    let mut response = render(&StaffDischarges {
        t,
        csrf: &csrf,
        id: patron.0,
        name: full_name(&found.patron.fields.surname, found.patron.fields.called()),
        // After an issue, the focus goes to the paper.
        issued_now: notices.iter().any(|notice| !notice.refused),
        notices,
        offered,
        stopped: stopped
            .iter()
            .map(|obstacle| stopped_by(t, patron, *obstacle, &found))
            .collect(),
        warnings: warnings(t, &found.warned),
        issued: found.issued.iter().map(|issued| row(t, issued)).collect(),
        prints: state.printer.is_some(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// One thing that stops the statement, with where to solve it (item 1).
fn stopped_by(t: &I18n, patron: PatronId, obstacle: DischargeObstacle, found: &Read) -> StoppedBy {
    let record = after_post::record_page(patron);
    match obstacle {
        DischargeObstacle::Loans(count) => StoppedBy {
            text: t.get_numbers(
                "discharges-stopped-loans",
                &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
            ),
            details: found.loans.iter().map(|loan| loan_text(t, loan)).collect(),
            url: format!("{record}?secao=emprestimos"),
            link: t.get("discharges-see-loans"),
        },
        DischargeObstacle::Debt(owed) => StoppedBy {
            text: t.get_with("discharges-stopped-debt", "amount", &money(t, owed)),
            details: (found.warned.credit.0 > 0)
                .then(|| {
                    let credit = money(t, found.warned.credit);
                    t.get_with("discharges-credit-may-pay", "amount", &credit)
                })
                .into_iter()
                .collect(),
            url: format!("{record}?secao=conta"),
            link: t.get("discharges-see-account"),
        },
    }
}

fn loan_text(t: &I18n, loan: &PatronLoan) -> String {
    let due = t.get_with("loan-due-ok", "date", &due_text(t, &loan.due));
    [loan.title.as_str(), loan.barcode.as_str(), due.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn warnings(t: &I18n, warned: &Warned) -> Vec<String> {
    let counted = |key: &str, count: usize| {
        (count > 0)
            .then(|| t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))]))
    };
    let amount = |key: &str, amount: Money| {
        (amount.0 > 0).then(|| t.get_with(key, "amount", &money(t, amount)))
    };
    [
        amount("discharges-warn-credit", warned.credit),
        amount("discharges-warn-guarantees", warned.guarantees_owe),
        counted("discharges-warn-holds", warned.holds),
        counted("discharges-warn-restrictions", warned.restrictions),
    ]
    .into_iter()
    .flatten()
    .collect()
}

const fn kind_key(kind: DischargeKind) -> &'static str {
    match kind {
        DischargeKind::OnDate => "discharges-kind-on-date",
        DischargeKind::Closing => "discharges-kind-closing",
    }
}

fn row(t: &I18n, issued: &Discharge) -> DischargeRow {
    let day = shown(t, issued.issued.date());
    let place = [issued.branch.as_deref(), issued.by.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    DischargeRow {
        id: issued.id.0,
        kind: t.get(kind_key(issued.kind)),
        issued: t.get_with("discharges-issued-on", "date", &day),
        place,
        code: issued.code.as_ref().map_or_else(
            || t.get("discharges-no-code"),
            |code| t.get_with("discharges-code", "code", &code.to_string()),
        ),
    }
}

/// The form that issues.
#[derive(Deserialize)]
struct IssueForm {
    csrf: String,
}

/// `POST /equipe/leitores/{id}/quitacao`: issues a statement "on the date" (item 7).
///
/// Koha: `members/discharge.pl`
async fn issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<IssueForm>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !tokens_match(&desk.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(branch) = crate::active_branch::active(&state, &desk.session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let patron = PatronId(id);
    let command = CirculationCommand::Discharge(DischargeCommand::IssueOnDate(IssueDischarge {
        patron,
        desk: branch,
        at: now(&state),
    }));
    let (writer, actor) = (Arc::clone(&desk.loans), desk.session.identity.id);
    let sent = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match sent {
        Ok(Ok(_)) => {
            let done = Kept::Notices(vec![ok(t.get("discharges-issued"))]);
            let page = address(patron);
            let to = (page.as_str(), page.as_str());
            match after_post::see_other(&state, (&headers, &desk.session), to, done) {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => notices,
                Err(_) => Vec::new(),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(&state, desk, patron, notices).await
}

/// The statement as printed, in the interface's language (item 9).
fn paper(t: &I18n, patron: &Patron, issued: &Discharge) -> DischargePaper {
    let name = match patron.fields.called() {
        Some(first) => format!("{first} {}", patron.fields.surname),
        None => patron.fields.surname.clone(),
    };
    let day = shown(t, issued.issued.date());
    let says = match issued.kind {
        DischargeKind::OnDate => "discharge-paper-on-date",
        DischargeKind::Closing => "discharge-paper-closing",
    };
    DischargePaper {
        title: t.get("discharge-paper-title"),
        branch: issued.branch.clone(),
        lines: vec![
            t.get_texts(says, &[("name", &name), ("date", &day)]),
            t.get_with("discharge-paper-issued", "date", &day),
        ],
        id_number: patron
            .fields
            .cpf
            .as_ref()
            .map(|cpf| t.get_with("discharge-paper-id-number", "number", &cpf.masked())),
        code: issued
            .code
            .as_ref()
            .map(|code| t.get_with("discharges-code", "code", &code.to_string())),
        patron: name,
        day,
        kind: issued.kind.as_str().to_owned(),
    }
}

/// `GET /equipe/leitores/{id}/quitacao/{discharge}/declaracao`: the statement as a PDF,
/// logged as an opening of the record.
///
/// Koha: `Koha::Patron::Discharge::generate_as_pdf`
async fn print(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, discharge)): Path<(i64, i64)>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let Some(printer) = state.printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = PatronId(id);
    let words = state.clone();
    let typeset = tokio::task::spawn_blocking(move || {
        let issued = desk.discharges.discharges(id).map_err(unavailable)?;
        let Some(issued) = issued.iter().find(|issued| issued.id.0 == discharge) else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        desk.patrons
            .apply(desk.session.identity.id, PatronCommand::View(id))?;
        let Some(patron) = desk.patrons.patron(id)? else {
            return Ok(None);
        };
        Ok(Some(printer.discharge(&paper(
            &words.inner.i18n,
            &patron,
            issued,
        ))))
    })
    .await;
    match typeset {
        Ok(Ok(Some(Ok(pdf)))) => (
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (
                    header::CONTENT_DISPOSITION,
                    "inline; filename=\"nada-consta.pdf\"",
                ),
            ],
            pdf,
        )
            .into_response(),
        Ok(Ok(Some(Err(error)))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
