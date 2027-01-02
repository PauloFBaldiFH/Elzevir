// SPDX-License-Identifier: GPL-3.0-or-later
//! The forms that discount a charge and give back what was paid of it
//! (docs/specs/circulation/account.md, items 45 to 49).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{
    AccountLine, AccountLineId, LineKind, ReduceCharge, ReduceRefusal, SendId,
};
use elzevir_app::cash::CashRegisterId;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_payment_methods::PaymentMethodId;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError};
use elzevir_app::staff::Permission;
use elzevir_domain::account::{DebitType, Reduction, RefundTo};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    CashChoice, I18n, Notice, PatronSection, ReductionTyped, StaffChargeReduction,
};
use serde::Deserialize;

use crate::circulation::{
    Opened, Outcome, desk_at, desks, money, now, ok, open, refused, unavailable,
};
use crate::patron_account::{account_rows, circulate, typed_amount};
use crate::patrons::{failed, full_name};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Which of the two forms.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Discount,
    Refund,
}

impl Asked {
    const fn permission(self) -> Permission {
        match self {
            Self::Discount => Permission::Discount,
            Self::Refund => Permission::Refund,
        }
    }

    /// The most the form may take of `line`; zero when it takes nothing (items 45 to 48).
    fn most(self, line: &AccountLine) -> Money {
        match (self, line.kind) {
            (_, LineKind::Credit(_) | LineKind::Debit(DebitType::Payout | DebitType::Void)) => {
                Money(0)
            }
            (Self::Discount, _) => line.discountable,
            (Self::Refund, _) => line.refundable,
        }
    }
}

/// The desks, for who operates the desk and may do what is asked.
fn reducing(state: &AppState, headers: &HeaderMap, asked: Asked) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    let needed = asked.permission();
    if opened.0.identity.can(needed) {
        Ok(opened)
    } else {
        Err(Box::new(crate::refusal::lacks(&[needed])))
    }
}

/// `GET /equipe/leitores/{id}/conta/{line}/desconto`.
pub(crate) async fn discount_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(charge): Path<(i64, i64)>,
) -> Response {
    form(&state, &headers, charge, Asked::Discount).await
}

/// `GET /equipe/leitores/{id}/conta/{line}/reembolso`.
pub(crate) async fn refund_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(charge): Path<(i64, i64)>,
) -> Response {
    form(&state, &headers, charge, Asked::Refund).await
}

async fn form(
    state: &AppState,
    headers: &HeaderMap,
    (patron, line): (i64, i64),
    asked: Asked,
) -> Response {
    match reducing(state, headers, asked) {
        Ok((session, patrons, loans)) => {
            page(
                state,
                &session,
                (patrons, loans),
                (PatronId(patron), AccountLineId(line), asked),
                None,
            )
            .await
        }
        Err(response) => *response,
    }
}

/// What a refused form had: why, what was typed, and its branch.
type Refused = (Vec<Notice>, ReductionTyped, BranchId);

/// The form about one charge; its opening is logged as one of the record is.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    (patrons, loans): (Arc<dyn PatronDesk>, Arc<dyn LoanDesk>),
    (patron, line, asked): (PatronId, AccountLineId, Asked),
    refused: Option<Refused>,
) -> Response {
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let Some(stored) = patrons.patron(patron)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(patron))?;
        let account = loans.account(patron).map_err(unavailable)?;
        let methods = if asked == Asked::Refund {
            loans.payment_methods().map_err(unavailable)?
        } else {
            Vec::new()
        };
        let charge = account.into_iter().find(|found| found.id == line);
        Ok::<_, PatronDeskError>(charge.map(|charge| (stored, charge, methods)))
    })
    .await;
    let (stored, charge, methods) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let at = desk_at(state, session, refused.as_ref().map(|(_, _, desk)| *desk)).await;
    let desks = match desks(state, at.or(Some(stored.fields.branch))).await {
        Ok(desks) => desks,
        Err(response) => return response,
    };
    let desk = desks.iter().find(|desk| desk.selected).map(|desk| desk.id);
    let cash = if asked == Asked::Refund {
        crate::cash::choice(state, session, desk).await
    } else {
        CashChoice::default()
    };
    let Ok(send) = crate::security::random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let most = asked.most(&charge);
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let warns = refused.is_some();
    let (notices, typed) = match refused {
        Some((notices, typed, _)) => (notices, typed),
        // A refund starts with the whole of what may be given back.
        None => (
            Vec::new(),
            ReductionTyped {
                amount: if asked == Asked::Refund {
                    money(t, most)
                } else {
                    String::new()
                },
                ..ReductionTyped::default()
            },
        ),
    };
    let mut response = render(&StaffChargeReduction {
        t,
        csrf: &session.csrf,
        send,
        id: patron.0,
        line: line.0,
        name: full_name(&stored.fields.surname, stored.fields.called()),
        refund: asked == Asked::Refund,
        charge: account_rows(t, std::slice::from_ref(&charge)),
        most: (most.0 > 0).then(|| money(t, most)),
        notices,
        desks,
        typed,
        payment_methods: methods
            .into_iter()
            .map(|one| (one.id.0, one.name))
            .collect(),
        cash,
        warns,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// The fields of the form.
#[derive(Deserialize)]
pub(crate) struct ReductionForm {
    csrf: String,
    send: String,
    desk: i64,
    #[serde(default)]
    amount: String,
    #[serde(default)]
    reason: String,
    /// Where a refund goes: `patron` or `credit`; a discount has none.
    #[serde(default)]
    to: String,
    /// The method the money is handed back in; empty when it is not stated.
    #[serde(default)]
    method: String,
    /// The cash register it comes out of; empty when none was chosen.
    #[serde(default)]
    register: String,
}

/// The number of a choice; `None` for the option that says nothing was chosen.
fn chosen(text: &str) -> Result<Option<i64>, std::num::ParseIntError> {
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some)
    }
}

/// `POST /equipe/leitores/{id}/conta/{line}/desconto`.
pub(crate) async fn discount(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(charge): Path<(i64, i64)>,
    Form(form): Form<ReductionForm>,
) -> Response {
    post(&state, &headers, (charge, Asked::Discount), form).await
}

/// `POST /equipe/leitores/{id}/conta/{line}/reembolso`.
pub(crate) async fn refund(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(charge): Path<(i64, i64)>,
    Form(form): Form<ReductionForm>,
) -> Response {
    post(&state, &headers, (charge, Asked::Refund), form).await
}

/// Posts the reduction and shows the Account section of the record, or the form again with
/// what was typed.
async fn post(
    state: &AppState,
    headers: &HeaderMap,
    ((patron, line), asked): ((i64, i64), Asked),
    form: ReductionForm,
) -> Response {
    let (session, patrons, loans) = match reducing(state, headers, asked) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let reduction = match (asked, form.to.as_str()) {
        (Asked::Discount, "") => Reduction::Discount,
        (Asked::Refund, "patron") => Reduction::Refund(RefundTo::Patron),
        (Asked::Refund, "credit") => Reduction::Refund(RefundTo::Credit),
        _ => return (StatusCode::BAD_REQUEST, "unknown destination").into_response(),
    };
    let Some(send) = SendId::parse(&form.send) else {
        return (StatusCode::BAD_REQUEST, "unknown form").into_response();
    };
    let desk = BranchId(form.desk);
    if let Err(refusal) =
        crate::active_branch::within_reach(state, &session, desk, asked.permission()).await
    {
        return refusal;
    }
    let (patron, line) = (PatronId(patron), AccountLineId(line));
    let (Ok(method), Ok(register)) = (chosen(&form.method), chosen(&form.register)) else {
        return (StatusCode::BAD_REQUEST, "unknown choice").into_response();
    };
    // Only what is handed to the patron leaves the drawer.
    let register = register
        .filter(|_| reduction == Reduction::Refund(RefundTo::Patron))
        .map(CashRegisterId);
    let typed = ReductionTyped {
        method,
        amount: form.amount,
        reason: form.reason,
        credit: reduction == Reduction::Refund(RefundTo::Credit),
    };
    let done = match typed_amount(&typed.amount) {
        None => Err(vec![refused(state.inner.i18n.get("account-error-amount"))]),
        Some(amount) => {
            let request = ReduceCharge {
                patron,
                line,
                reduction,
                amount,
                reason: typed.reason.clone(),
                desk,
                at: now(state),
                send,
                register,
                method: method
                    .filter(|_| reduction == Reduction::Refund(RefundTo::Patron))
                    .map(PaymentMethodId),
            };
            match reduced(state, &session, &loans, request).await {
                Ok(done) => done,
                Err(response) => return response,
            }
        }
    };
    let desks = (patrons, loans);
    match done {
        Ok(outcome) => {
            Box::pin(crate::circulation::page(
                state, &session, headers, desks, patron, outcome,
            ))
            .await
        }
        Err(notices) => {
            let refused = Some((notices, typed, desk));
            page(state, &session, desks, (patron, line, asked), refused).await
        }
    }
}

/// Sends the request to the writer: what the record says of it, or the notices of a refusal,
/// or the answer of a failure.
async fn reduced(
    state: &AppState,
    session: &ActiveSession,
    loans: &Arc<dyn LoanDesk>,
    request: ReduceCharge,
) -> Result<Result<Outcome, Vec<Notice>>, Response> {
    let t = &state.inner.i18n;
    let (reduction, amount) = (request.reduction, request.amount);
    // Even when refused, so the form comes back with the register that was chosen.
    crate::cash::chosen(state, session, (request.desk, request.register));
    let mut outcome = Outcome::of(PatronSection::Account, Some(request.desk));
    let command = CirculationCommand::ReduceCharge(request);
    match circulate(loans, session.identity.id, command, t).await? {
        Ok(CirculationOutput::Reduced(reduced)) => {
            let key = match reduction {
                Reduction::Discount => "account-discounted",
                Reduction::Refund(RefundTo::Patron) => "account-refund-handed",
                Reduction::Refund(RefundTo::Credit) => "account-refund-credited",
            };
            outcome.notices.push(ok(t.get_texts(
                key,
                &[
                    ("amount", &money(t, amount)),
                    ("owed", &money(t, reduced.owed)),
                ],
            )));
            outcome.receipt = Some(reduced.credit.0);
            let renewed =
                crate::patron_loans::paid_renewals(state, session, reduced.renewals).await;
            outcome.notices.extend(renewed);
        }
        Ok(_) => {}
        // The form had been posted before: the account says so, beside what it made.
        Err(not_done) if not_done.recorded.is_some() => {
            outcome.notices = not_done.notices;
            outcome.receipt = not_done.recorded.map(|credit| credit.0);
        }
        Err(not_done) => return Ok(Err(not_done.notices)),
    }
    Ok(Ok(outcome))
}

/// The notice of a refusal that says how much there is to discount or to give back.
pub(crate) fn most_notice(t: &I18n, refusal: &CirculationRefusal) -> Option<Notice> {
    let CirculationRefusal::Reduce(refusal) = refusal else {
        return None;
    };
    let (ReduceRefusal::MoreThanOwed { most } | ReduceRefusal::MoreThanGiven { most }) = refusal
    else {
        return None;
    };
    Some(refused(t.get_with(
        refusal.message_key(),
        "most",
        &money(t, *most),
    )))
}
