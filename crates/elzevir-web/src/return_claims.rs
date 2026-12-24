// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/{id}/alegacoes`: what a patron says they already returned
//! (docs/specs/circulation/return-claims.md, items 22 to 26).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::item_status::{ItemStatusDesk, StatusKind, StatusName};
use elzevir_app::loans::{LoanDesk, LoanId};
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::return_claims::{
    ClaimChoices, ClaimDone, ClaimSettlement, ClaimableLoan, ClaimedBook, MakeClaim, ReturnClaim,
    ReturnClaimCommand, ReturnClaimId, ReturnClaimReader, SettleClaim,
};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::return_claim::{ClaimCharge, ClaimOutcome};
use elzevir_web_templates::{
    ClaimActions, ClaimTyped, ClaimableRow, I18n, LoanLine, Notice, PatronClaims, ReturnClaimRow,
    StaffReturnClaims, url_encode,
};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{
    due_text, found_notices, money, now, ok, refusal_notices, refused, unavailable,
};
use crate::item_status::label;
use crate::patrons::{failed, full_name, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The routes of the claims.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/equipe/leitores/{id}/alegacoes", get(claims).post(make))
        .route("/equipe/leitores/{id}/alegacoes/{claim}", post(settle))
        .route(
            crate::claims_to_look_for::PATH,
            get(crate::claims_to_look_for::list),
        )
}

/// Whether the operator reads and settles claims: at the desk, with the reads connected.
pub(crate) fn hears_claims(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::circulates(state, session)
        && state.loan_words.claims.is_some()
        && state.item_statuses.is_some()
}

/// What the page works with.
struct Desk {
    session: ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    loans: Arc<dyn LoanDesk>,
    claims: Arc<dyn ReturnClaimReader>,
    statuses: Arc<dyn ItemStatusDesk>,
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Desk, Box<Response>> {
    let (session, patrons, loans) = crate::circulation::open(state, headers)?;
    let (Some(claims), Some(statuses)) =
        (state.loan_words.claims.clone(), state.item_statuses.clone())
    else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Desk {
        session,
        patrons,
        loans,
        claims,
        statuses,
    })
}

fn address(patron: PatronId) -> String {
    format!("{}/alegacoes", after_post::record_page(patron))
}

/// What the page says besides the claims: what was just done, and what was typed in a form
/// that was refused.
#[derive(Default)]
struct Said {
    notices: Vec<Notice>,
    typed: ClaimTyped,
}

/// Which loan the operator came from.
#[derive(Deserialize)]
struct Params {
    /// The loan's Item, chosen in the form.
    #[serde(default)]
    exemplar: String,
}

/// `GET /equipe/leitores/{id}/alegacoes?exemplar=`.
async fn claims(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<Params>,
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
    let said = Said {
        notices,
        typed: ClaimTyped {
            item: params.exemplar.trim().parse().ok(),
            ..ClaimTyped::default()
        },
    };
    page(&state, desk, patron, said).await
}

/// The page of `patron`, whose opening is logged as one of the record is.
async fn page(state: &AppState, desk: Desk, patron: PatronId, said: Said) -> Response {
    let Desk {
        session,
        patrons,
        claims,
        statuses,
        ..
    } = desk;
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let Some(stored) = patrons.patron(patron)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(patron))?;
        let made = claims.return_claims(patron).map_err(unavailable)?;
        let loans = claims.claimable_loans(patron).map_err(unavailable)?;
        let choices = claims.claim_choices().map_err(unavailable)?;
        let names = statuses.status_names().map_err(unavailable)?;
        Ok(Some((stored, (made, loans), choices, names)))
    })
    .await;
    let (stored, (made, loans), choices, names) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let refusal = said.notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffReturnClaims {
        t,
        csrf: &session.csrf,
        id: patron.0,
        name: full_name(&stored.fields.surname, stored.fields.called()),
        notices: said.notices,
        total: total(t, &made),
        term: (choices.term_days > 0).then(|| {
            t.get_numbers(
                "return-claims-term",
                &[("days", u64::from(choices.term_days))],
            )
        }),
        claims: made.iter().map(|claim| row(t, claim)).collect(),
        statuses: lost_statuses(t, &names, choices),
        asks_charge: choices.charges_losses && choices.charge == ClaimCharge::Ask,
        charge_chosen: charge_chosen(t, choices),
        gives_back: loans.iter().any(|loan| loan.charged),
        loans: loans.iter().map(|loan| claimable(t, loan)).collect(),
        typed: said.typed,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What the library chose about charging, when the form does not ask (item 23).
fn charge_chosen(t: &I18n, choices: ClaimChoices) -> Option<String> {
    if !choices.charges_losses {
        return Some(t.get("return-claims-never-charges"));
    }
    (choices.charge == ClaimCharge::Charge).then(|| t.get("return-claims-always-charges"))
}

/// How many claims count (item 15): all but the withdrawn ones.
fn counted(claims: &[ReturnClaim]) -> u64 {
    let counted = claims.iter().filter(|claim| !is_withdrawn(claim)).count();
    u64::try_from(counted).unwrap_or(u64::MAX)
}

/// How many claims count, and how many are open.
fn total(t: &I18n, claims: &[ReturnClaim]) -> Option<String> {
    let counted = counted(claims);
    let open = claims
        .iter()
        .filter(|claim| claim.settled.is_none())
        .count();
    let open = u64::try_from(open).unwrap_or(u64::MAX);
    (counted > 0)
        .then(|| t.get_numbers("return-claims-total", &[("count", counted), ("open", open)]))
}

fn is_withdrawn(claim: &ReturnClaim) -> bool {
    matches!(claim.settled, Some((ClaimOutcome::Withdrawn, _)))
}

/// Title, call number and barcode, as one line.
fn book_text(book: &ClaimedBook) -> String {
    [
        Some(book.title.as_str()),
        book.call_number.as_deref(),
        book.barcode.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

fn claimable(t: &I18n, loan: &ClaimableLoan) -> ClaimableRow {
    let due = t.get_with("loan-due-ok", "date", &due_text(t, &loan.due));
    ClaimableRow {
        item: loan.item.0,
        text: format!("{} · {due}", book_text(&loan.book)),
    }
}

/// One claim, with what may still be done about it.
fn row(t: &I18n, claim: &ReturnClaim) -> ReturnClaimRow {
    let day = |moment: &jiff::Zoned| shown(t, moment.date());
    let mut lines = vec![t.get_with("return-claims-made", "date", &day(&claim.made))];
    if claim.charged {
        lines.push(t.get("return-claims-charged"));
    }
    match &claim.settled {
        Some((outcome, at)) => lines.push(t.get_with(outcome_key(*outcome), "date", &day(at))),
        None if !claim.on_loan => lines.push(t.get("return-claims-paid")),
        None => {}
    }
    if let (Some((ClaimOutcome::Lost, _)), Some(found)) = (&claim.settled, &claim.found) {
        lines.push(t.get_with("return-claims-found-later", "date", &day(found)));
    }
    let actions = match &claim.settled {
        None => ClaimActions::Open {
            withdraw: claim.on_loan,
        },
        Some((ClaimOutcome::FoundHere, _)) => ClaimActions::Found,
        Some(_) => ClaimActions::None,
    };
    let barcode = claim.book.as_ref().and_then(|book| book.barcode.as_deref());
    ReturnClaimRow {
        id: claim.id.0,
        item: claim.item.0,
        book: claim
            .book
            .as_ref()
            .map_or_else(|| t.get("return-claims-book-deleted"), book_text),
        catalog_url: barcode.map(|barcode| format!("/equipe/acervo?q={}", url_encode(barcode))),
        lines,
        note: claim.note.clone(),
        actions,
    }
}

const fn outcome_key(outcome: ClaimOutcome) -> &'static str {
    match outcome {
        ClaimOutcome::FoundHere => "return-claims-outcome-found",
        ClaimOutcome::BroughtByPatron => "return-claims-outcome-brought",
        ClaimOutcome::Lost => "return-claims-outcome-lost",
        ClaimOutcome::Withdrawn => "return-claims-outcome-withdrawn",
    }
}

/// The lost statuses an Item given up may get: the ones the library named, without the one
/// that means it is still being looked for, unless there is no other.
fn lost_statuses(t: &I18n, names: &[StatusName], choices: ClaimChoices) -> Vec<(i64, String)> {
    let mut numbers: Vec<i64> = names
        .iter()
        .filter(|name| name.kind == StatusKind::Lost && name.number != choices.status)
        .map(|name| name.number)
        .collect();
    if numbers.is_empty() {
        numbers.push(choices.status);
    }
    numbers
        .into_iter()
        .map(|number| (number, label(t, names, StatusKind::Lost, number)))
        .collect()
}

/// Sends `command` and says what it did; the notices of a refusal, or the answer of a
/// failure.
async fn send(
    state: &AppState,
    desk: &Desk,
    command: ReturnClaimCommand,
    done: &str,
) -> Result<Result<Vec<Notice>, Vec<Notice>>, Response> {
    let writer = Arc::clone(&desk.loans);
    let actor = desk.session.identity.id;
    let sent = tokio::task::spawn_blocking(move || {
        writer.circulate(actor, CirculationCommand::ReturnClaim(command))
    })
    .await;
    let t = &state.inner.i18n;
    match sent {
        Ok(Ok(CirculationOutput::ReturnClaim(told))) => Ok(Ok(done_notices(t, done, &told))),
        Ok(Ok(_)) => Ok(Ok(vec![ok(t.get(done))])),
        Ok(Err(CirculationDeskError::Refused(refusal))) => Ok(Err(refusal_notices(t, &refusal))),
        Ok(Err(CirculationDeskError::Busy)) => Ok(Err(vec![refused(t.get("circulation-busy"))])),
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            Err(StatusCode::SERVICE_UNAVAILABLE.into_response())
        }
    }
}

fn done_notices(t: &I18n, key: &str, done: &ClaimDone) -> Vec<Notice> {
    let mut notices = vec![ok(t.get(key))];
    notices.extend(
        done.charged
            .iter()
            .map(|(_, amount)| ok(t.get_with("item-status-charged", "amount", &money(t, *amount)))),
    );
    if let Some(amount) = done.forgiven {
        let forgiven = money(t, amount);
        notices.push(ok(t.get_with("item-status-forgiven", "amount", &forgiven)));
    }
    notices.extend(found_notices(t, &done.given_back));
    notices
}

/// The page again: at its address once the change is done, so a reload sends nothing, or
/// with the refusal.
async fn answer(
    state: &AppState,
    headers: &HeaderMap,
    desk: Desk,
    patron: PatronId,
    (sent, typed): (Result<Vec<Notice>, Vec<Notice>>, ClaimTyped),
) -> Response {
    let said = match sent {
        Err(notices) => Said { notices, typed },
        Ok(notices) => {
            let page = address(patron);
            let to = (page.as_str(), page.as_str());
            match after_post::see_other(state, (headers, &desk.session), to, Kept::Notices(notices))
            {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => Said {
                    notices,
                    ..Said::default()
                },
                Err(_) => Said::default(),
            }
        }
    };
    page(state, desk, patron, said).await
}

/// The branch the operator is at, or the answer when there is none.
async fn branch(state: &AppState, session: &ActiveSession) -> Result<BranchId, Response> {
    crate::active_branch::active(state, session)
        .await
        .ok_or_else(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
}

/// The form of a new claim.
#[derive(Deserialize)]
struct MakeForm {
    csrf: String,
    /// The Item of the loan.
    #[serde(default)]
    item: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    charge: Option<String>,
    #[serde(default)]
    give_back: Option<String>,
}

/// `POST /equipe/leitores/{id}/alegacoes` (item 23).
///
/// Koha: `Koha::REST::V1::ReturnClaims::claim_returned`
async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<MakeForm>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !tokens_match(&desk.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(item) = form.item.trim().parse().map(ItemId) else {
        return (StatusCode::BAD_REQUEST, "unknown loan").into_response();
    };
    let patron = PatronId(id);
    let at = match branch(&state, &desk.session).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let reader = Arc::clone(&desk.claims);
    let loans = tokio::task::spawn_blocking(move || reader.claimable_loans(patron)).await;
    let Ok(Ok(loans)) = loans else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    // A loan that ended or was claimed meanwhile is not in the list: the writer says which.
    let loan = match loans.iter().find(|loan| loan.item == item) {
        Some(loan) => loan.loan,
        None => claimed_loan(&desk, patron, item).await,
    };
    let command = ReturnClaimCommand::Make(MakeClaim {
        patron,
        loan,
        item,
        note: Some(form.note.clone()).filter(|note| !note.trim().is_empty()),
        charge: form.charge.is_some(),
        give_back: form.give_back.is_some(),
        desk: at,
        at: now(&state),
    });
    match send(&state, &desk, command, "return-claims-opened").await {
        Ok(sent) => {
            let typed = ClaimTyped {
                item: Some(item.0),
                note: form.note,
                charge: form.charge.is_some(),
                give_back: form.give_back.is_some(),
            };
            answer(&state, &headers, desk, patron, (sent, typed)).await
        }
        Err(response) => response,
    }
}

/// The loan of the newest claim on `item`, so that claiming it twice is refused as such; a
/// loan that does not exist without one.
async fn claimed_loan(desk: &Desk, patron: PatronId, item: ItemId) -> LoanId {
    let reader = Arc::clone(&desk.claims);
    let claims = tokio::task::spawn_blocking(move || reader.return_claims(patron)).await;
    claims
        .ok()
        .and_then(Result::ok)
        .and_then(|claims| claims.into_iter().find(|claim| claim.item == item))
        .map_or(LoanId(0), |claim| claim.loan)
}

/// The form that settles one claim.
#[derive(Deserialize)]
struct SettleForm {
    csrf: String,
    item: i64,
    how: String,
    #[serde(default)]
    status: Option<i64>,
}

impl SettleForm {
    /// How it is settled, and what the page says of it.
    fn chosen(&self) -> Option<(ClaimSettlement, &'static str)> {
        match (self.how.as_str(), self.status) {
            ("lost", Some(status)) => {
                Some((ClaimSettlement::Lost { status }, "return-claims-given-up"))
            }
            ("withdrawn", _) => Some((ClaimSettlement::Withdrawn, "return-claims-withdrawn")),
            ("brought", _) => Some((ClaimSettlement::BroughtByPatron, "return-claims-brought")),
            _ => None,
        }
    }
}

/// `POST /equipe/leitores/{id}/alegacoes/{claim}` (item 24).
///
/// Koha: `Koha::REST::V1::ReturnClaims::resolve_claim`
async fn settle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, claim)): Path<(i64, i64)>,
    Form(form): Form<SettleForm>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !tokens_match(&desk.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some((how, done)) = form.chosen() else {
        return (StatusCode::BAD_REQUEST, "unknown settlement").into_response();
    };
    let at = match branch(&state, &desk.session).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let patron = PatronId(id);
    let command = ReturnClaimCommand::Settle(SettleClaim {
        patron,
        claim: ReturnClaimId(claim),
        item: ItemId(form.item),
        how,
        desk: at,
        at: now(&state),
    });
    match send(&state, &desk, command, done).await {
        Ok(sent) => {
            answer(
                &state,
                &headers,
                desk,
                patron,
                (sent, ClaimTyped::default()),
            )
            .await
        }
        Err(response) => response,
    }
}

/// The loans of the record of `patron`, with the claimed ones marked, and what it says of the
/// claims; nothing when they cannot be read, because the record serves without them.
pub(crate) async fn on_record(
    state: &AppState,
    patron: PatronId,
    mut loans: Vec<LoanLine>,
) -> (Vec<LoanLine>, PatronClaims) {
    let Some(reader) = state.loan_words.claims.clone() else {
        return (loans, PatronClaims::default());
    };
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, CirculationDeskError>((reader.return_claims(patron)?, reader.claim_choices()?))
    })
    .await;
    let Ok(Ok((claims, choices))) = read else {
        return (loans, PatronClaims::default());
    };
    for loan in &mut loans {
        loan.claimed = claims
            .iter()
            .any(|claim| claim.on_loan && claim.settled.is_none() && claim.item.0 == loan.item);
    }
    let t = &state.inner.i18n;
    let counted = counted(&claims);
    let said = PatronClaims {
        warning: (counted > u64::from(choices.warning_threshold))
            .then(|| t.get_numbers("return-claims-warning", &[("count", counted)])),
        total: total(t, &claims),
    };
    (loans, said)
}
