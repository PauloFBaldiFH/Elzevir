// SPDX-License-Identifier: GPL-3.0-or-later
//! The forms that post a manual charge or a manual credit on a patron's account
//! (docs/specs/circulation/account.md, items 38 to 42).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{ManualEntry, RequestCharge, SendId};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::interlibrary::requests::RequestId;
use elzevir_app::loans::LoanDesk;
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::staff::Permission;
use elzevir_domain::account::ManualKind;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{EntryAbout, EntryTyped, Notice, PatronSection, StaffManualEntry};
use serde::Deserialize;

use crate::circulation::{Opened, Outcome, desk_at, desks, money, now, ok, open, refused};
use crate::interlibrary::charge_about;
use crate::patron_account::{circulate, typed_amount};
use crate::patrons::{failed, full_name};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The desks, for who operates the desk and posts manual charges and credits.
fn charging(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if opened.0.identity.can(Permission::ManualCharges) {
        Ok(opened)
    } else {
        Err(Box::new(crate::refusal::lacks(&[
            Permission::ManualCharges,
        ])))
    }
}

/// The request to another library a charge is about
/// (docs/specs/circulation/interlibrary-loan.md, item 81).
#[derive(Deserialize)]
pub(crate) struct About {
    pedido: Option<i64>,
}

/// `GET /equipe/leitores/{id}/conta/debito`.
pub(crate) async fn charge_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(about): Query<About>,
) -> Response {
    form(&state, &headers, (id, ManualKind::Charge), about.pedido).await
}

/// `GET /equipe/leitores/{id}/conta/credito`.
pub(crate) async fn credit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    form(&state, &headers, (id, ManualKind::Credit), None).await
}

async fn form(
    state: &AppState,
    headers: &HeaderMap,
    (id, kind): (i64, ManualKind),
    request: Option<i64>,
) -> Response {
    match charging(state, headers) {
        Ok((session, patrons, _)) => {
            let (about, typed) = match request {
                None => (None, EntryTyped::default()),
                Some(request) => match charge_about(state, &session, PatronId(id), request).await {
                    Some((about, typed)) => (Some(about), typed),
                    None => return StatusCode::NOT_FOUND.into_response(),
                },
            };
            page(
                state,
                &session,
                patrons,
                (PatronId(id), kind, about),
                (Vec::new(), typed, None),
            )
            .await
        }
        Err(response) => *response,
    }
}

/// The form about `patron`, whose opening is logged as one of the record is.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    (patron, kind, about): (PatronId, ManualKind, Option<EntryAbout>),
    (notices, typed, desk): (Vec<Notice>, EntryTyped, Option<BranchId>),
) -> Response {
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let Some(stored) = patrons.patron(patron)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(patron))?;
        Ok(Some(stored))
    })
    .await;
    let stored = match read {
        Ok(Ok(Some(stored))) => stored,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let at = desk_at(state, session, desk).await;
    let desks = match desks(state, at.or(Some(stored.fields.branch))).await {
        Ok(desks) => desks,
        Err(response) => return response,
    };
    let Ok(send) = crate::security::random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let refusal = !notices.is_empty();
    let mut response = render(&StaffManualEntry {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        send,
        id: patron.0,
        name: full_name(&stored.fields.surname, stored.fields.called()),
        credit: kind == ManualKind::Credit,
        about,
        notices,
        desks,
        typed,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The fields of the form.
#[derive(Deserialize)]
pub(crate) struct EntryForm {
    csrf: String,
    send: String,
    desk: i64,
    #[serde(default)]
    amount: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    barcode: String,
    /// The request to another library it is about.
    #[serde(default)]
    pedido: Option<i64>,
}

/// `POST /equipe/leitores/{id}/conta/debito`.
///
/// Koha: `members/maninvoice.pl`
pub(crate) async fn charge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<EntryForm>,
) -> Response {
    post(&state, &headers, (PatronId(id), ManualKind::Charge), form).await
}

/// `POST /equipe/leitores/{id}/conta/credito`.
///
/// Koha: `members/mancredit.pl`
pub(crate) async fn credit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<EntryForm>,
) -> Response {
    post(&state, &headers, (PatronId(id), ManualKind::Credit), form).await
}

/// Posts the entry and shows the Account section of the record, or the form again with
/// what was typed.
async fn post(
    state: &AppState,
    headers: &HeaderMap,
    (patron, kind): (PatronId, ManualKind),
    form: EntryForm,
) -> Response {
    let (session, patrons, loans) = match charging(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(send) = SendId::parse(&form.send) else {
        return (StatusCode::BAD_REQUEST, "unknown form").into_response();
    };
    let desk = BranchId(form.desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(state, &session, desk, Permission::ManualCharges).await
    {
        return refusal;
    }
    let typed = EntryTyped {
        amount: form.amount,
        reason: form.reason,
        barcode: form.barcode,
    };
    let done = match typed_amount(&typed.amount) {
        None => Err(vec![refused(state.inner.i18n.get("account-error-amount"))]),
        Some(amount) => {
            let entry = ManualEntry {
                patron,
                kind,
                amount,
                reason: typed.reason.clone(),
                barcode: (!typed.barcode.trim().is_empty()).then(|| typed.barcode.clone()),
                desk,
                at: now(state),
                send,
            };
            let request = form.pedido.filter(|_| kind == ManualKind::Charge);
            match posted(state, &session, &loans, (entry, request.map(RequestId))).await {
                Ok(done) => done,
                Err(response) => return response,
            }
        }
    };
    match done {
        Ok(outcome) => {
            Box::pin(crate::circulation::page(
                state,
                &session,
                headers,
                (patrons, loans),
                patron,
                outcome,
            ))
            .await
        }
        Err(notices) => {
            // One that is not theirs is left out: the charge goes without it.
            let about = match form.pedido {
                Some(request) => charge_about(state, &session, patron, request).await,
                None => None,
            };
            page(
                state,
                &session,
                patrons,
                (patron, kind, about.map(|(about, _)| about)),
                (notices, typed, Some(desk)),
            )
            .await
        }
    }
}

/// Sends the entry to the writer: what the record says of it, or the notices of a refusal,
/// or the answer of a failure.
async fn posted(
    state: &AppState,
    session: &ActiveSession,
    loans: &Arc<dyn LoanDesk>,
    (entry, request): (ManualEntry, Option<RequestId>),
) -> Result<Result<Outcome, Vec<Notice>>, Response> {
    let t = &state.inner.i18n;
    let (kind, amount) = (entry.kind, entry.amount);
    let mut outcome = Outcome::of(PatronSection::Account, Some(entry.desk));
    let command = match request {
        Some(_) => CirculationCommand::ChargeRequest(RequestCharge { entry, request }),
        None => CirculationCommand::PostManual(entry),
    };
    match circulate(loans, session.identity.id, command, t).await? {
        Ok(CirculationOutput::ManualPosted(posted)) => {
            let key = match kind {
                ManualKind::Charge => "account-manual-charged",
                ManualKind::Credit => "account-manual-credited",
            };
            outcome.notices.push(ok(t.get_texts(
                key,
                &[
                    ("amount", &money(t, amount)),
                    ("owed", &money(t, posted.owed)),
                ],
            )));
            if let Some(credits) = posted.credits {
                outcome.notices.push(ok(t.get_with(
                    "credits-paid-by-themselves",
                    "amount",
                    &money(t, credits.used),
                )));
                let renewed =
                    crate::patron_loans::paid_renewals(state, session, credits.renewals).await;
                outcome.notices.extend(renewed);
            }
            if kind == ManualKind::Credit {
                outcome.receipt = Some(posted.line.0);
            }
        }
        Ok(_) => {}
        // The form had posted its entry before: the account says so, beside that entry.
        Err(not_done) if not_done.recorded.is_some() => outcome.notices = not_done.notices,
        Err(not_done) => return Ok(Err(not_done.notices)),
    }
    Ok(Ok(outcome))
}
