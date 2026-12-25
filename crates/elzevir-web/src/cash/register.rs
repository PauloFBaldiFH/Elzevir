// SPDX-License-Identifier: GPL-3.0-or-later
//! The day at one register: open it, put money in or take it out, and count it
//! (docs/specs/circulation/cash-register.md, item 36).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::cash::{
    CashCommand, CashError, CashOutput, CashRegister, CashRegisterId, CashSessionId, MovementWay,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{CashRegisterPage, CashTyped, Notice};
use serde::Deserialize;

use super::words::{by_at, fact, movement, said};
use super::{Drawers, answered, failed, found, go, notice, opened, use_of, with};
use crate::AppState;
use crate::active_branch::within_reach;
use crate::circulation::{money, ok, refused};
use crate::patron_account::typed_amount;
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::CashSessions;

/// The page of `register`.
pub(super) fn address(register: CashRegisterId) -> String {
    format!("{}/{}", super::PATH, register.0)
}

/// The register `number`, for who works at its branch.
async fn of_reach(
    state: &AppState,
    session: &ActiveSession,
    drawers: &Drawers,
    number: i64,
) -> Result<CashRegister, Response> {
    let register = match found(drawers, CashRegisterId(number)).await {
        Ok(Some(register)) => register,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => return Err(failed(&error, NEEDED)),
    };
    within_reach(state, session, register.branch, NEEDED).await?;
    Ok(register)
}

/// `GET /equipe/circulacao/caixa/{register}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let register = match of_reach(&state, &session, &drawers, number).await {
        Ok(register) => register,
        Err(response) => return response,
    };
    let notice = notice(&state, &headers, &session, &address(register.id));
    page(&state, &session, &drawers, register, (notice, None)).await
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    drawers: &Drawers,
    register: CashRegister,
    (notice, typed): (Option<Notice>, Option<CashTyped>),
) -> Response {
    let open = match register.open {
        None => None,
        Some(open) => match with(drawers, move |port| port.session(open)).await {
            Ok(open) => open,
            Err(error) => return failed(&error, NEEDED),
        },
    };
    let Ok(send) = random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let warns = typed.is_some();
    let page = CashRegisterPage {
        t,
        csrf: &session.csrf,
        send,
        url: address(register.id),
        notice,
        waiting_url: register
            .waiting
            .first()
            .map(|first| use_of::address(*first)),
        opens: !register.archived,
        session: open.as_ref().map(|open| open.id.0),
        facts: open.as_ref().map_or_else(Vec::new, |open| {
            vec![
                fact(
                    t,
                    "cash-opened-by",
                    by_at(t, "cash-state-open", &open.opened),
                ),
                fact(t, "cash-started-with", money(t, open.float)),
            ]
        }),
        movements: open.map_or_else(Vec::new, |open| {
            open.movements.iter().map(|one| movement(t, one)).collect()
        }),
        typed: typed.unwrap_or_else(|| CashTyped {
            float: money(t, register.details.float),
            ..CashTyped::default()
        }),
        name: register.details.name,
        description: register.details.description,
        warns,
    };
    answered(&page, warns)
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    /// `abrir`, `mover` or `contar`.
    acao: String,
    #[serde(default)]
    sessao: Option<i64>,
    #[serde(default)]
    send: String,
    #[serde(default)]
    troco: String,
    #[serde(default)]
    sentido: String,
    #[serde(default)]
    valor: String,
    #[serde(default)]
    motivo: String,
    #[serde(default)]
    contado: String,
}

/// Why the form gives no command.
enum Wrong {
    /// It is no form of the page.
    Form,
    /// An amount is not one.
    Amount,
}

impl Typed {
    fn command(&self, register: &CashRegister) -> Result<CashCommand, Wrong> {
        let desk = register.branch;
        let amount = |text: &str| typed_amount(text).ok_or(Wrong::Amount);
        let session = || self.sessao.map(CashSessionId).ok_or(Wrong::Form);
        match self.acao.as_str() {
            "abrir" => Ok(CashCommand::Open {
                desk,
                register: register.id,
                float: amount(&self.troco)?,
            }),
            "mover" => Ok(CashCommand::Move {
                desk,
                session: session()?,
                way: match self.sentido.as_str() {
                    "entrada" => MovementWay::In,
                    "retirada" => MovementWay::Out,
                    _ => return Err(Wrong::Form),
                },
                amount: amount(&self.valor)?,
                reason: self.motivo.clone(),
                send: SendId::parse(&self.send).ok_or(Wrong::Form)?,
            }),
            // The register's page has the form only before the first count.
            "contar" => Ok(CashCommand::Count {
                desk,
                session: session()?,
                counted: amount(&self.contado)?,
                after: 0,
            }),
            _ => Err(Wrong::Form),
        }
    }

    fn kept(self) -> CashTyped {
        CashTyped {
            float: self.troco,
            amount: self.valor,
            out: self.sentido == "retirada",
            reason: self.motivo,
            counted: self.contado,
        }
    }
}

/// `POST /equipe/circulacao/caixa/{register}`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let register = match of_reach(&state, &session, &drawers, number).await {
        Ok(register) => register,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let command = match typed.command(&register) {
        Ok(command) => command,
        Err(Wrong::Form) => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
        Err(Wrong::Amount) => {
            let notice = Some(refused(t.get("cash-refused-amount")));
            return page(
                &state,
                &session,
                &drawers,
                register,
                (notice, Some(typed.kept())),
            )
            .await;
        }
    };
    let done = done(&command, |amount| money(t, amount));
    let actor = session.identity.id;
    let changed = with(&drawers, move |port| port.change_cash(actor, command)).await;
    let here = (&headers, &session);
    match changed {
        Ok(output) => {
            drawers.used(&session, register.branch, register.id);
            match output {
                CashOutput::Counted {
                    session: counted,
                    difference,
                } => use_of::after_count(&state, here, counted, difference),
                _ => {
                    let (key, amount) = done;
                    let said = ok(t.get_with(key, "amount", &amount));
                    go(&state, here, &address(register.id), said)
                }
            }
        }
        Err(CashError::Refused(refusal)) => {
            let notice = Some(said(t, &refusal));
            // Read again: somebody may have opened or counted it meanwhile.
            let register = match of_reach(&state, &session, &drawers, number).await {
                Ok(register) => register,
                Err(response) => return response,
            };
            page(
                &state,
                &session,
                &drawers,
                register,
                (notice, Some(typed.kept())),
            )
            .await
        }
        Err(error) => failed(&error, NEEDED),
    }
}

/// What to say once `command` is done: the message and its amount.
fn done(command: &CashCommand, money: impl Fn(Money) -> String) -> (&'static str, String) {
    match command {
        CashCommand::Move { way, amount, .. } => (
            match way {
                MovementWay::In => "cash-moved-in",
                MovementWay::Out => "cash-moved-out",
            },
            money(*amount),
        ),
        CashCommand::Open { float, .. } => ("cash-opened", money(*float)),
        _ => ("cash-opened", String::new()),
    }
}
