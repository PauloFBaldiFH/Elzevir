// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/caixas`: the registers the library keeps
//! (docs/specs/circulation/cash-register.md, items 1 to 5 and 37).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::cash::{
    CashCommand, CashError, CashRegister, CashRegisterId, RegisterChange, RegisterDetails,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_web_templates::{CashKeptRow, CashRegistersPage, I18n, Notice};
use serde::Deserialize;

use super::words::said;
use super::{
    Asked, Drawers, answered, at_branch, before, counted, failed, go, notice, opened, operates,
    with,
};
use crate::AppState;
use crate::circulation::{money, ok, refused};
use crate::patron_account::typed_amount;
use crate::security::tokens_match;
use crate::session::ActiveSession;

const PATH: &str = "/equipe/admin/caixas";
const NEEDED: Permission = Permission::CashRegisters;

fn address(branch: BranchId) -> String {
    format!("{PATH}?biblioteca={}", branch.0)
}

/// `GET /equipe/admin/caixas`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let asked = asked.biblioteca.trim().parse().ok().map(BranchId);
    let notice = notice(&state, &headers, &session, PATH);
    page(&state, &session, &drawers, asked, (notice, None)).await
}

/// The name, the description and the change typed in a form.
type Words = (String, String, String);

/// What was typed and not saved, with the register it was typed over; none for a new one.
struct Kept {
    over: Option<CashRegisterId>,
    words: Words,
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    drawers: &Drawers,
    asked: Option<BranchId>,
    (notice, typed): (Option<Notice>, Option<Kept>),
) -> Response {
    let (within, at) = match at_branch(state, session, (asked, NEEDED)).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let read = match at {
        Some(at) => with(drawers, move |port| port.registers(Some(at))).await,
        None => Ok(Vec::new()),
    };
    let registers = match read {
        Ok(registers) => registers,
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    let uses = operates(state, session);
    let refusal = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut rows: Vec<CashKeptRow> = (registers.into_iter())
        .map(|one| row(t, one, uses))
        .collect();
    let mut new = None;
    if let Some(Kept { over, words }) = typed {
        match over {
            None => new = Some(words),
            Some(over) => {
                if let Some(row) = rows.iter_mut().find(|row| row.id == over.0) {
                    row.typed = Some(words);
                }
            }
        }
    }
    let page = CashRegistersPage {
        t,
        csrf: &session.csrf,
        notice,
        branches: within,
        branch: at.map_or(0, |at| at.0),
        total: counted(t, "cash-total", rows.len()),
        rows,
        warns: new.is_some(),
        typed: new.unwrap_or_default(),
    };
    answered(&page, refusal)
}

fn row(t: &I18n, register: CashRegister, uses: bool) -> CashKeptRow {
    CashKeptRow {
        uses: uses.then(|| before::address(register.id)),
        id: register.id.0,
        row_version: register.row_version,
        name: register.details.name,
        description: register.details.description,
        float: money(t, register.details.float),
        is_default: register.is_default,
        archived: register.archived,
        typed: None,
    }
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    biblioteca: i64,
    /// `incluir`, `salvar`, `padrao`, `comum`, `arquivar` or `restaurar`.
    acao: String,
    #[serde(default)]
    caixa: Option<i64>,
    #[serde(default)]
    versao: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    descricao: String,
    #[serde(default)]
    troco: String,
}

/// Why the form gives no command.
enum Wrong {
    /// It is no form of the page.
    Form,
    /// The change is not an amount.
    Amount,
}

impl Typed {
    fn details(&self) -> Result<RegisterDetails, Wrong> {
        Ok(RegisterDetails {
            name: self.nome.clone(),
            description: self.descricao.clone(),
            // An empty change is none.
            float: if self.troco.trim().is_empty() {
                Money(0)
            } else {
                typed_amount(&self.troco).ok_or(Wrong::Amount)?
            },
        })
    }

    fn command(&self) -> Result<CashCommand, Wrong> {
        let desk = BranchId(self.biblioteca);
        let change = match self.acao.as_str() {
            "incluir" => {
                return Ok(CashCommand::AddRegister {
                    desk,
                    register: self.details()?,
                });
            }
            "salvar" => RegisterChange::Details(self.details()?),
            "padrao" => RegisterChange::Default(true),
            "comum" => RegisterChange::Default(false),
            "arquivar" => RegisterChange::Archived(true),
            "restaurar" => RegisterChange::Archived(false),
            _ => return Err(Wrong::Form),
        };
        Ok(CashCommand::ChangeRegister {
            desk,
            register: CashRegisterId(self.caixa.ok_or(Wrong::Form)?),
            row_version: self.versao,
            change,
        })
    }

    /// What the form goes back with; a button alone has nothing typed.
    fn kept(self) -> Option<Kept> {
        let over = match self.acao.as_str() {
            "incluir" => None,
            "salvar" => Some(CashRegisterId(self.caixa?)),
            _ => return None,
        };
        Some(Kept {
            over,
            words: (self.nome, self.descricao, self.troco),
        })
    }
}

/// `POST /equipe/admin/caixas`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let branch = BranchId(typed.biblioteca);
    let within = crate::active_branch::within_reach(&state, &session, branch, NEEDED);
    if let Err(refusal) = within.await {
        return refusal;
    }
    let t = &state.inner.i18n;
    let notice = match typed.command() {
        Err(Wrong::Form) => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
        Err(Wrong::Amount) => refused(t.get("cash-refused-amount")),
        Ok(command) => {
            let actor = session.identity.id;
            match with(&drawers, move |port| port.change_cash(actor, command)).await {
                Ok(_) => {
                    let said = ok(t.get("cash-registers-saved"));
                    return go(&state, (&headers, &session), &address(branch), said);
                }
                Err(CashError::Refused(refusal)) => said(t, &refusal),
                Err(error) => return failed(&error, NEEDED),
            }
        }
    };
    page(
        &state,
        &session,
        &drawers,
        Some(branch),
        (Some(notice), typed.kept()),
    )
    .await
}
