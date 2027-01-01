// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/caixa`: the cash registers of a branch, the day at each one, and the
//! count (docs/specs/circulation/cash-register.md, items 31 to 42).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::cash::{CashDesk, CashError, CashRegister, CashRegisterId, CashSession};
use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BarBranch, CashChoice, CashOption, CashPage, CashRow, I18n, Notice};
use serde::Deserialize;

use crate::active_branch::branches;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod before;
mod ended;
mod keep;
mod register;
mod use_of;
mod words;

pub(crate) use before::Logged;
pub(crate) use ended::table as ended_table;
pub(crate) use words::{logged, needs_register};

/// The registers of a branch; the others are under it.
pub(crate) const PATH: &str = "/equipe/circulacao/caixa";
/// Staff sessions whose last register is remembered.
const REMEMBERED: usize = 512;

/// The register a staff session last chose at a branch.
#[derive(Debug, Clone)]
struct LastUsed {
    session: String,
    branch: BranchId,
    register: CashRegisterId,
}

/// The cash registers of this server.
#[derive(Clone)]
pub(crate) struct Drawers {
    port: Arc<dyn CashDesk>,
    /// Kept in memory only: after a restart the default of the branch is offered again.
    last: Arc<Mutex<VecDeque<LastUsed>>>,
}

impl Drawers {
    pub(crate) fn new(port: Arc<dyn CashDesk>) -> Self {
        Self {
            port,
            last: Arc::default(),
        }
    }

    /// Remembers that `session` used `register` (item 35).
    fn used(&self, session: &ActiveSession, branch: BranchId, register: CashRegisterId) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.retain(|one| one.branch != branch || one.session != session.csrf);
        last.push_back(LastUsed {
            session: session.csrf.clone(),
            branch,
            register,
        });
        if last.len() > REMEMBERED {
            last.pop_front();
        }
    }

    fn last_used(&self, session: &ActiveSession, branch: BranchId) -> Option<CashRegisterId> {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let of_session = |one: &&LastUsed| one.branch == branch && one.session == session.csrf;
        last.iter().find(of_session).map(|one| one.register)
    }
}

/// The addresses of the cash registers.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(list))
        .route(
            "/equipe/circulacao/caixa/{register}",
            get(register::show).post(register::act),
        )
        .route(
            "/equipe/circulacao/caixa/sessoes/{session}",
            get(use_of::show).post(use_of::act),
        )
        .route(
            "/equipe/circulacao/caixa/sessoes/{session}/resumo",
            get(use_of::summary),
        )
        .route(
            "/equipe/circulacao/caixa/sessoes/{session}/historico",
            get(before::of_session),
        )
        .route(
            "/equipe/circulacao/caixa/{register}/usos",
            get(before::list),
        )
        .route(
            "/equipe/circulacao/caixa/{register}/historico",
            get(before::of_register),
        )
        .route("/equipe/admin/caixas", get(keep::list).post(keep::change))
}

/// Whether the operator uses the registers (item 32).
pub(crate) fn operates(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.cash().is_some() && session.identity.can(Permission::CashSessions)
}

/// Whether the operator keeps the list of them (item 37).
pub(crate) fn keeps(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.cash().is_some() && session.identity.can(Permission::CashRegisters)
}

/// The session and the registers, for who has `permission`; else the answer to who has not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    permission: Permission,
) -> Result<(ActiveSession, Drawers), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(drawers) = state.modules.cash().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(permission) {
        Ok((session, drawers))
    } else {
        Err(Box::new(crate::refusal::lacks(&[permission])))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    drawers: &Drawers,
    what: impl FnOnce(&dyn CashDesk) -> Result<T, CashError> + Send + 'static,
) -> Result<T, CashError> {
    let port = Arc::clone(&drawers.port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(CashError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &CashError, permission: Permission) -> Response {
    match error {
        CashError::Denied => crate::refusal::lacks(&[permission]),
        CashError::Refused(_) | CashError::Busy | CashError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The register `id`, of any branch.
async fn found(drawers: &Drawers, id: CashRegisterId) -> Result<Option<CashRegister>, CashError> {
    let all = with(drawers, |port| port.registers(None)).await?;
    Ok(all.into_iter().find(|each| each.id == id))
}

/// The registers in use of the branch `desk`, to choose where the money goes; none while the
/// module is off (item 35).
pub(crate) async fn choice(
    state: &AppState,
    session: &ActiveSession,
    desk: Option<i64>,
) -> CashChoice {
    let (Some(drawers), Some(desk)) = (state.modules.cash(), desk.map(BranchId)) else {
        return CashChoice::default();
    };
    // A failure offers none: money in cash is then refused with the reason, never lost.
    let read = with(drawers, move |port| port.registers(Some(desk))).await;
    let mut registers = read.unwrap_or_default();
    registers.retain(|register| !register.archived);
    let last = drawers.last_used(session, desk);
    let is_last = |one: &&CashRegister| Some(one.id) == last;
    let first = registers
        .iter()
        .find(is_last)
        .or_else(|| registers.iter().find(|one| one.is_default))
        .or_else(|| registers.first().filter(|_| registers.len() == 1))
        .map(|one| one.id);
    let t = &state.inner.i18n;
    CashChoice {
        unchosen: first.is_none(),
        registers: registers
            .into_iter()
            .map(|one| CashOption {
                id: one.id.0,
                name: t.get_with(
                    if one.open.is_some() {
                        "cash-pay-open"
                    } else {
                        "cash-pay-shut"
                    },
                    "name",
                    &one.details.name,
                ),
                selected: Some(one.id) == first,
            })
            .collect(),
    }
}

/// Remembers the register chosen for a payment, a void, or a refund.
pub(crate) fn chosen(
    state: &AppState,
    session: &ActiveSession,
    (desk, register): (BranchId, Option<CashRegisterId>),
) {
    if let (Some(drawers), Some(register)) = (state.modules.cash(), register) {
        drawers.used(session, desk, register);
    }
}

/// The notice of an account line refused for the lack of an open session; `None` for any
/// other refusal.
pub(crate) fn no_session(t: &I18n, refusal: &CirculationRefusal) -> Option<Notice> {
    use elzevir_app::accounts::{PayRefusal, ReduceRefusal, VoidRefusal};
    let (CirculationRefusal::Pay(PayRefusal::NoSession(refusal))
    | CirculationRefusal::Void(VoidRefusal::NoSession(refusal))
    | CirculationRefusal::Reduce(ReduceRefusal::NoSession(refusal))) = refusal
    else {
        return None;
    };
    Some(needs_register(t, *refusal))
}

/// The counts at `branch` that wait for the reason of a difference, for the hub.
pub(crate) async fn opening_count(state: &AppState, branch: Option<BranchId>) -> Option<u64> {
    let read = with(state.modules.cash()?, move |port| port.registers(branch));
    let waiting: usize = read.await.ok()?.iter().map(|one| one.waiting.len()).sum();
    u64::try_from(waiting).ok()
}

/// What the address of a list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Asked {
    /// The branch, or empty for the active one.
    biblioteca: String,
}

/// The branches where the account works, with the one asked for selected, and that one; the
/// active branch, or the first, when none is asked for.
pub(crate) async fn at_branch(
    state: &AppState,
    session: &ActiveSession,
    (asked, permission): (Option<BranchId>, Permission),
) -> Result<(Vec<BarBranch>, Option<BranchId>), Response> {
    if let Some(asked) = asked {
        crate::active_branch::within_reach(state, session, asked, permission).await?;
    }
    let mut within = branches(state, session).await;
    let at = asked
        .filter(|asked| within.iter().any(|one| one.id == asked.0))
        .or_else(|| {
            let active = within.iter().find(|one| one.selected);
            active.or(within.first()).map(|one| BranchId(one.id))
        });
    for one in &mut within {
        one.selected = Some(BranchId(one.id)) == at;
    }
    Ok((within, at))
}

/// What the last operation left for `page`.
pub(crate) fn notice(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match crate::after_post::take(state, headers, session, page) {
        Some(crate::after_post::Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Leaves `said` for the page at `address` and goes there.
pub(crate) fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Notice,
) -> Response {
    let kept = crate::after_post::Kept::Notices(vec![said]);
    let page = address.split_once('?').map_or(address, |(page, _)| page);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    crate::after_post::see_other(state, (headers, session), (page, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

/// A page rendered, with the status of a refusal when its form came back.
pub(crate) fn answered(page: &impl askama::Template, warns: bool) -> Response {
    let mut response = render(page);
    if warns && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// A moment as the store keeps it, in the words of the page.
pub(crate) fn stored_moment(t: &I18n, stored: &str) -> String {
    elzevir_domain::moment::stored(stored).map_or_else(
        |_| stored.to_owned(),
        |at| crate::patrons::moment_text(t, at.datetime()),
    )
}

pub(crate) fn counted(t: &I18n, key: &str, count: usize) -> String {
    t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))])
}

/// `GET /equipe/circulacao/caixa`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, Permission::CashSessions) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let asked = asked.biblioteca.trim().parse().ok().map(BranchId);
    let at = at_branch(&state, &session, (asked, Permission::CashSessions));
    let (within, at) = match at.await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let read = with(&drawers, move |port| {
        let mut registers = match at {
            Some(at) => port.registers(Some(at))?,
            None => Vec::new(),
        };
        registers.retain(|one| !one.archived || !one.waiting.is_empty());
        registers
            .into_iter()
            .map(|one| {
                let open = one.open.map(|open| port.session(open)).transpose()?;
                Ok((one, open.flatten()))
            })
            .collect::<Result<Vec<_>, CashError>>()
    });
    let registers = match read.await {
        Ok(registers) => registers,
        Err(error) => return failed(&error, Permission::CashSessions),
    };
    let t = &state.inner.i18n;
    render(&CashPage {
        t,
        notice: notice(&state, &headers, &session, PATH),
        branches: within,
        total: counted(t, "cash-total", registers.len()),
        rows: registers
            .iter()
            .map(|(register, open)| row(t, register, open.as_ref()))
            .collect(),
        keeps: keeps(&state, &session),
    })
}

fn row(t: &I18n, register: &CashRegister, open: Option<&CashSession>) -> CashRow {
    CashRow {
        href: register::address(register.id),
        name: register.details.name.clone(),
        description: register.details.description.clone(),
        is_default: register.is_default,
        state: match open {
            Some(session) => t.get_texts(
                "cash-state-open",
                &[
                    ("when", &stored_moment(t, &session.opened.at)),
                    ("who", &words::who(t, &session.opened)),
                ],
            ),
            None => t.get("cash-state-shut"),
        },
        waiting: register.waiting.first().map(|first| {
            (
                counted(t, "cash-state-waiting", register.waiting.len()),
                use_of::address(*first),
            )
        }),
    }
}
