// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/vendas`: selling at the desk, each sale, and the articles the library
//! keeps for it (docs/specs/circulation/sales.md).
//!
//! Koha: `pos/pay.pl`, `pos/register.pl` and `admin/debit_types.pl`.

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::patron_payment_methods::PaymentMethod;
use elzevir_app::sales::{ArticleId, SaleId, SalesDesk, SalesError};
use elzevir_app::staff::Permission;

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::current_session;

mod articles;
mod made;
mod sell;
mod words;

pub(crate) use words::logged;

/// The page that sells; the sales are under it.
pub(crate) const PATH: &str = "/equipe/circulacao/vendas";
/// The articles the library keeps.
pub(crate) const ARTICLES: &str = "/equipe/admin/artigos";

/// What a History is of.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Logged {
    /// An article.
    Article(ArticleId),
    /// A sale.
    Sale(SaleId),
}

/// The addresses of the sales.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(sell::show).post(sell::act))
        .route("/equipe/circulacao/vendas/lista", get(made::list))
        .route(
            "/equipe/circulacao/vendas/{sale}",
            get(made::show).post(made::give_back),
        )
        .route(
            "/equipe/circulacao/vendas/{sale}/historico",
            get(made::history),
        )
        .route(ARTICLES, get(articles::list))
        .route(
            "/equipe/admin/artigos/novo",
            get(articles::new).post(articles::add),
        )
        .route(
            "/equipe/admin/artigos/{article}",
            get(articles::show).post(articles::change),
        )
        .route(
            "/equipe/admin/artigos/{article}/historico",
            get(articles::history),
        )
}

/// Whether the operator sells (item 5).
pub(crate) fn sells(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.sales().is_some() && session.identity.can(Permission::CashSessions)
}

/// Whether the operator keeps the articles (item 4).
pub(crate) fn keeps(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.sales().is_some() && session.identity.can(Permission::SaleArticles)
}

/// The session and the port, for who has `permission`; else the answer to who has not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    permission: Permission,
) -> Result<(ActiveSession, Arc<dyn SalesDesk>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.sales().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(permission) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(&[permission])))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Arc<dyn SalesDesk>,
    what: impl FnOnce(&dyn SalesDesk) -> Result<T, SalesError> + Send + 'static,
) -> Result<T, SalesError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(SalesError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &SalesError, permission: Permission) -> Response {
    match error {
        SalesError::Denied => crate::refusal::lacks(&[permission]),
        SalesError::Refused(_) | SalesError::Busy | SalesError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The payment methods to choose from, with `chosen` chosen.
async fn methods(
    state: &AppState,
    chosen: Option<i64>,
) -> Result<Vec<(i64, String, bool)>, Response> {
    let Some(loans) = state.loans.clone() else {
        return Ok(Vec::new());
    };
    let read = tokio::task::spawn_blocking(move || loans.payment_methods()).await;
    let Ok(Ok(read)) = read else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let shown = |method: PaymentMethod| {
        let id = method.id.0;
        (id, method.name, chosen == Some(id))
    };
    Ok(read.into_iter().map(shown).collect())
}

/// The registers of `branch`, with the one a form came with chosen again.
async fn registers(
    state: &AppState,
    session: &ActiveSession,
    (branch, chosen): (Option<i64>, Option<i64>),
) -> elzevir_web_templates::CashChoice {
    let mut choice = crate::cash::choice(state, session, branch).await;
    if choice.registers.iter().any(|one| Some(one.id) == chosen) {
        choice.unchosen = false;
        for one in &mut choice.registers {
            one.selected = Some(one.id) == chosen;
        }
    }
    choice
}
