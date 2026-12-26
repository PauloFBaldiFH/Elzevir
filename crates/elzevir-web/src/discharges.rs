// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/{id}/quitacao`: the statements that a patron owes nothing
//! (docs/specs/circulation/discharge.md, items 1 to 21a). The list of the requests is in
//! `discharge_requests`, and what the patron does in `opac_discharges`.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::discharges::{
    AskDischarge, DeclineDischarge, Discharge, DischargeCommand, DischargeId, DischargeRefusal,
    DischargeRequest, Discharges, IssueDischarge, Recorded, ReverseDischarge,
};
use elzevir_app::loans::{LoanDesk, PatronLoan};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDesk};
use elzevir_app::printing::DischargePaper;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::discharge::{
    DischargeFacts, DischargeKind, DischargeObstacle, discharge_obstacles,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    DischargeRequested, DischargeRow, DischargeWork, I18n, Notice, StaffDischarges, StoppedBy,
};
use jiff::Zoned;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{due_text, money, now, ok, refusal_notices, refused, unavailable};
use crate::patrons::{failed, full_name, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The routes of the statements.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .merge(crate::discharge_class::routes())
        .route(
            "/equipe/leitores/{id}/quitacao",
            get(discharges).post(issue),
        )
        .route(
            crate::discharge_requests::PATH,
            get(crate::discharge_requests::list),
        )
        .route("/equipe/leitores/{id}/quitacao/encerramento", post(close))
        .route(
            "/equipe/leitores/{id}/quitacao/{discharge}/estorno",
            post(reverse),
        )
        .route("/equipe/leitores/{id}/quitacao/pedido", post(ask))
        .route(
            "/equipe/leitores/{id}/quitacao/{discharge}/recusa",
            post(decline),
        )
        .route(
            "/equipe/leitores/{id}/quitacao/{discharge}/declaracao",
            get(print),
        )
}

/// Whether the operator opens the page: at the desk, where a request is recorded (item 21).
/// Issuing and reversing ask for their own permissions (items 10 and 17).
pub(crate) fn works_with_discharges(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::circulates(state, session) && state.loan_words.discharges.is_some()
}

/// Whether the record leads to the page: the library issues statements, and the operator is
/// at the desk (item 11).
pub(crate) fn offered(state: &AppState, session: &ActiveSession, chosen: bool) -> bool {
    chosen && works_with_discharges(state, session)
}

/// What the page works with.
struct Desk {
    session: ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    loans: Arc<dyn LoanDesk>,
    discharges: Arc<dyn Discharges>,
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Desk, Box<Response>> {
    let (session, patrons, loans) = crate::circulation::open(state, headers)?;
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
    page(
        &state,
        desk,
        patron,
        Said {
            notices,
            reversing: None,
        },
    )
    .await
}

/// What the page says besides the statements: the outcome of a change, and the reason typed
/// in a reversal that was refused.
#[derive(Default)]
struct Said {
    notices: Vec<Notice>,
    reversing: Option<(i64, String)>,
}

/// What the page says about the patron.
struct Read {
    patron: Patron,
    issued: Vec<Discharge>,
    waiting: Option<DischargeRequest>,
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
        holds: desk.loans.holds(patron, today).map_err(unavailable)?.len(),
        restrictions: desk
            .loans
            .restrictions(patron, today)
            .map_err(unavailable)?
            .len(),
    };
    Ok(Some(Read {
        patron: stored,
        issued: desk.discharges.discharges(patron).map_err(unavailable)?,
        waiting: desk
            .discharges
            .requests(patron)
            .map_err(unavailable)?
            .waiting,
        loans: desk.loans.loans(patron, None, today).map_err(unavailable)?,
        owed: desk.loans.owed(patron).map_err(unavailable)?,
        warned,
    }))
}

/// The page of `patron`, whose opening is logged as one of the record is.
async fn page(state: &AppState, desk: Desk, patron: PatronId, said: Said) -> Response {
    let mut notices = said.notices;
    let offered = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy.use_discharge().value,
        Err(status) => return status.into_response(),
    };
    let today = now(state).date();
    let csrf = desk.session.csrf.clone();
    let [issues, reverses] = [Permission::IssueDischarges, Permission::ReverseDischarges]
        .map(|work| desk.session.identity.can(work));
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
        // After an issue, the focus goes to the paper; after a reversal there is none.
        issued_now: notices.iter().any(|notice| !notice.refused)
            && found
                .issued
                .first()
                .is_some_and(|newest| newest.reversed.is_none()),
        notices,
        closed: found
            .issued
            .iter()
            .find(|issued| issued.closes())
            .map(|issued| closed_text(t, issued.issued.date(), issued.by.as_deref())),
        work: match (offered, issues) {
            (false, _) => DischargeWork::NotOffered,
            (true, false) => DischargeWork::Records,
            (true, true) => DischargeWork::Issues,
        },
        requested: found
            .waiting
            .as_ref()
            .map(|waiting| requested(t, waiting, issues)),
        closing: closing_changes(t, &found, today),
        reversing: said.reversing,
        stopped: stopped
            .iter()
            .map(|obstacle| stopped_by(t, patron, *obstacle, &found))
            .collect(),
        warnings: warnings(t, &found.warned),
        issued: found
            .issued
            .iter()
            .map(|issued| row(t, issued, reverses))
            .collect(),
        prints: state.printer.is_some(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Who closed the record and when.
pub(crate) fn closed_text(t: &I18n, on: jiff::civil::Date, by: Option<&str>) -> String {
    let day = shown(t, on);
    match by {
        Some(login) => t.get_texts("discharges-closed-by", &[("login", login), ("date", &day)]),
        None => t.get_with("discharges-closed-on", "date", &day),
    }
}

/// Who reversed a statement and when.
fn reversed_text(t: &I18n, on: jiff::civil::Date, by: Option<&str>) -> String {
    let day = shown(t, on);
    match by {
        Some(login) => t.get_texts(
            "discharges-reversed-by",
            &[("login", login), ("date", &day)],
        ),
        None => t.get_with("discharges-reversed-on", "date", &day),
    }
}

/// The request that waits, answered on this page by whoever issues statements (item 21a).
fn requested(t: &I18n, waiting: &DischargeRequest, answers: bool) -> DischargeRequested {
    DischargeRequested {
        id: waiting.id.0,
        kind: t.get(kind_key(waiting.kind)),
        asked: asked_text(t, waiting),
        answers,
    }
}

/// Who asked and when.
pub(crate) fn asked_text(t: &I18n, waiting: &DischargeRequest) -> String {
    let day = shown(t, waiting.asked.date());
    match &waiting.recorded {
        Recorded::ByPatron => t.get_with("discharges-asked-by-patron", "date", &day),
        Recorded::AtDesk(Some(login)) => t.get_texts(
            "discharges-asked-at-desk-by",
            &[("login", login), ("date", &day)],
        ),
        Recorded::AtDesk(None) => t.get_with("discharges-asked-at-desk", "date", &day),
    }
}

/// What closing changes on this record, told before the button (items 13 to 15).
fn closing_changes(t: &I18n, found: &Read, today: jiff::civil::Date) -> Vec<String> {
    let holds = u64::try_from(found.warned.holds).unwrap_or(u64::MAX);
    let ends = found.patron.fields.expires.filter(|ends| *ends > today);
    [
        (holds > 0).then(|| t.get_numbers("discharges-closing-holds", &[("count", holds)])),
        Some(t.get("discharges-closing-restricts")),
        ends.map(|ends| t.get_with("discharges-closing-enrolment", "date", &shown(t, ends))),
    ]
    .into_iter()
    .flatten()
    .collect()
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

pub(crate) fn loan_text(t: &I18n, loan: &PatronLoan) -> String {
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

pub(crate) const fn kind_key(kind: DischargeKind) -> &'static str {
    match kind {
        DischargeKind::OnDate => "discharges-kind-on-date",
        DischargeKind::Closing => "discharges-kind-closing",
    }
}

fn row(t: &I18n, issued: &Discharge, reverses: bool) -> DischargeRow {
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
        reversed: issued.reversed.as_ref().map(|reversal| {
            if lifted_before(issued) {
                return t.get("discharges-lifted-before");
            }
            let who = reversed_text(t, reversal.at.date(), reversal.by.as_deref());
            match &reversal.reason {
                Some(reason) => {
                    let why = t.get_with("patron-restricted-reason", "reason", reason);
                    format!("{who} {why}")
                }
                None => who,
            }
        }),
        reversal: (reverses && issued.reversed.is_none()).then(|| {
            t.get(match issued.kind {
                DischargeKind::OnDate => "discharges-reversal-on-date",
                DischargeKind::Closing => "discharges-reversal-closing",
            })
        }),
    }
}

/// Whether the statement no longer held when it came from the previous system: here nobody
/// reversed it, and a reversal always has a reason (item 25a).
pub(crate) fn lifted_before(issued: &Discharge) -> bool {
    issued.code.is_none()
        && (issued.reversed.as_ref()).is_some_and(|reversal| reversal.reason.is_none())
}

/// The form that issues "on the date".
#[derive(Deserialize)]
struct IssueForm {
    csrf: String,
}

/// The form that closes the record.
#[derive(Deserialize)]
struct CloseForm {
    csrf: String,
    /// That the patron is leaving, checked before the button.
    #[serde(default)]
    leaving: Option<String>,
}

/// The form that reverses a statement or declines a request.
#[derive(Deserialize)]
struct ReverseForm {
    csrf: String,
    #[serde(default)]
    reason: String,
}

/// The desk of a form, for who holds `work`.
fn working(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    work: Permission,
) -> Result<Desk, Box<Response>> {
    let desk = open(state, headers)?;
    if !desk.session.identity.can(work) {
        return Err(Box::new(crate::refusal::lacks(&[work])));
    }
    if !tokens_match(&desk.session.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(desk)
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
    let desk = match working(&state, &headers, &form.csrf, Permission::IssueDischarges) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let patron = PatronId(id);
    let make = |desk, at| DischargeCommand::IssueOnDate(IssueDischarge { patron, desk, at });
    send(&state, &headers, desk, make, ("discharges-issued", None)).await
}

/// `POST /equipe/leitores/{id}/quitacao/encerramento`: closes the record with a statement
/// (item 12).
///
/// Koha: `members/discharge.pl`
async fn close(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<CloseForm>,
) -> Response {
    let desk = match working(&state, &headers, &form.csrf, Permission::IssueDischarges) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let patron = PatronId(id);
    if form.leaving.is_none() {
        let said = Said {
            notices: vec![refused(
                state.inner.i18n.get("discharges-closing-unconfirmed"),
            )],
            reversing: None,
        };
        return page(&state, desk, patron, said).await;
    }
    let make = |desk, at| DischargeCommand::Close(IssueDischarge { patron, desk, at });
    send(&state, &headers, desk, make, ("discharges-closed", None)).await
}

/// `POST /equipe/leitores/{id}/quitacao/{discharge}/estorno`: takes a statement back
/// (item 17).
async fn reverse(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, discharge)): Path<(i64, i64)>,
    Form(form): Form<ReverseForm>,
) -> Response {
    let desk = match working(&state, &headers, &form.csrf, Permission::ReverseDischarges) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let typed = form.reason.clone();
    let make = |desk, at| {
        DischargeCommand::Reverse(ReverseDischarge {
            patron: PatronId(id),
            discharge: DischargeId(discharge),
            reason: form.reason,
            desk,
            at,
        })
    };
    let done = ("discharges-reversed", Some((discharge, typed)));
    send(&state, &headers, desk, make, done).await
}

/// The form that records a request in the patron's name.
#[derive(Deserialize)]
struct AskForm {
    csrf: String,
    #[serde(default)]
    kind: String,
}

/// `POST /equipe/leitores/{id}/quitacao/pedido`: records a request in the patron's name
/// (item 21).
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AskForm>,
) -> Response {
    let desk = match working(&state, &headers, &form.csrf, Permission::OperateDesk) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let Some(kind) = DischargeKind::from_name(&form.kind) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let make = |desk, at| {
        DischargeCommand::Ask(AskDischarge {
            patron: PatronId(id),
            kind,
            desk: Some(desk),
            at,
        })
    };
    send(&state, &headers, desk, make, ("discharges-asked", None)).await
}

/// `POST /equipe/leitores/{id}/quitacao/{discharge}/recusa`: declines the request that waits
/// (item 21a).
async fn decline(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, request)): Path<(i64, i64)>,
    Form(form): Form<ReverseForm>,
) -> Response {
    let desk = match working(&state, &headers, &form.csrf, Permission::IssueDischarges) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let typed = form.reason.clone();
    let make = |desk, at| {
        DischargeCommand::Decline(DeclineDischarge {
            patron: PatronId(id),
            request: DischargeId(request),
            reason: form.reason,
            desk,
            at,
        })
    };
    let done = ("discharges-declined", Some((request, typed)));
    send(&state, &headers, desk, make, done).await
}

/// The paper, shown by the browser.
pub(crate) fn shown_paper(pdf: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (
                header::CONTENT_DISPOSITION,
                "inline; filename=\"nada-consta.pdf\"",
            ),
        ],
        pdf,
    )
        .into_response()
}

/// Why a command was refused, in words: what another desk did comes with its day and author
/// (item 19).
pub(crate) fn refusal_text(t: &I18n, refusal: &CirculationRefusal) -> Vec<Notice> {
    let CirculationRefusal::Discharge(refusal) = refusal else {
        return refusal_notices(t, refusal);
    };
    let fact = t.get(refusal.message_key());
    vec![refused(match refusal {
        DischargeRefusal::ClosedAlready { on, by } => {
            format!("{fact} {}", closed_text(t, *on, by.as_deref()))
        }
        DischargeRefusal::ReversedAlready { on, by } => {
            format!("{fact} {}", reversed_text(t, *on, by.as_deref()))
        }
        DischargeRefusal::AskedAlready { on } => {
            t.get_with(refusal.message_key(), "date", &shown(t, *on))
        }
        _ => fact,
    })]
}

/// Sends the command `make` gives for the active branch and the moment, and answers with
/// the page: `done` is its message, with the reason typed, kept on a refusal.
async fn send(
    state: &AppState,
    headers: &HeaderMap,
    desk: Desk,
    make: impl FnOnce(BranchId, Zoned) -> DischargeCommand,
    (done, reversing): (&str, Option<(i64, String)>),
) -> Response {
    let Some(branch) = crate::active_branch::active(state, &desk.session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let command = make(branch, now(state));
    let patron = command.patron();
    let (writer, actor) = (Arc::clone(&desk.loans), desk.session.identity.id);
    let sent = tokio::task::spawn_blocking(move || {
        writer.circulate(actor, CirculationCommand::Discharge(command))
    })
    .await;
    let t = &state.inner.i18n;
    let notices = match sent {
        Ok(Ok(_)) => {
            let done = Kept::Notices(vec![ok(t.get(done))]);
            let page = address(patron);
            let to = (page.as_str(), page.as_str());
            match after_post::see_other(state, (headers, &desk.session), to, done) {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => notices,
                Err(_) => Vec::new(),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_text(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(state, desk, patron, Said { notices, reversing }).await
}

/// The statement as printed, in the language of `t` (item 9).
pub(crate) fn paper(
    t: &I18n,
    site: Option<&str>,
    patron: &Patron,
    issued: &Discharge,
) -> DischargePaper {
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
        check: issued.code.as_ref().map(|_| match site {
            Some(site) => t.get_with(
                "discharge-paper-check",
                "address",
                &format!(
                    "{}{}",
                    site.trim_end_matches('/'),
                    crate::discharge_check::PATH
                ),
            ),
            None => t.get("discharge-paper-check-on-site"),
        }),
        patron: name,
        day,
        kind: issued.kind.as_str().to_owned(),
    }
}

/// `GET /equipe/leitores/{id}/quitacao/{discharge}/declaracao`: the statement as a PDF,
/// logged as an opening of the record. One reversed is no longer printed (item 17).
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
        let mut standing = issued.iter().filter(|issued| issued.reversed.is_none());
        let Some(issued) = standing.find(|issued| issued.id.0 == discharge) else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        desk.patrons
            .apply(desk.session.identity.id, PatronCommand::View(id))?;
        let Some(patron) = desk.patrons.patron(id)? else {
            return Ok(None);
        };
        Ok(Some(printer.discharge(&paper(
            words.library_texts(),
            words.inner.config.public_address.as_deref(),
            &patron,
            issued,
        ))))
    })
    .await;
    match typeset {
        Ok(Ok(Some(Ok(pdf)))) => shown_paper(pdf),
        Ok(Ok(Some(Err(error)))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
