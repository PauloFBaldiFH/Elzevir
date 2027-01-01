// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/artigos`: what the library sells
//! (docs/specs/circulation/sales.md, items 2 to 4).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::sales::{
    Article, ArticleChange, ArticleDetails, ArticleId, SalesCommand, SalesDesk, SalesError,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_web_templates::{ArticlePage, ArticleRow, ArticlesPage, BarBranch, I18n, Notice};

use super::words::{price, said};
use super::{ARTICLES, Logged, failed, opened, with};
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{money, ok, refused};
use crate::patron_account::typed_amount;
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: Permission = Permission::SaleArticles;

fn address(article: ArticleId) -> String {
    format!("{ARTICLES}/{}", article.0)
}

/// `GET /equipe/admin/artigos`.
pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let articles = match with(&port, |port| port.articles()).await {
        Ok(articles) => articles,
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    render(&ArticlesPage {
        t,
        notice: notice(&state, &headers, &session, ARTICLES),
        total: counted(t, "articles-count", articles.len()),
        rows: articles.iter().map(|one| row(t, one)).collect(),
    })
}

fn row(t: &I18n, article: &Article) -> ArticleRow {
    ArticleRow {
        href: address(article.id),
        name: article.details.name.clone(),
        price: price(t, article.details.price),
        branches: if article.branch_names.is_empty() {
            t.get("articles-everywhere")
        } else {
            article.branch_names.join(", ")
        },
        archived: article.archived,
    }
}

/// What a person sent.
#[derive(Debug, Default)]
struct Typed {
    csrf: String,
    row_version: i64,
    name: String,
    price: String,
    branches: Vec<BranchId>,
    /// `salvar`, `arquivar` or `restaurar`.
    act: String,
}

impl Typed {
    /// The form; `None` when it is none of this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "versao" => typed.row_version = value.parse().ok()?,
                "nome" => typed.name = value,
                "preco" => typed.price = value,
                "unidade" => typed.branches.push(BranchId(value.parse().ok()?)),
                "acao" => typed.act = value,
                _ => return None,
            }
        }
        Some(typed)
    }

    /// What is said of the article; `None` when the price is not an amount. An empty price is
    /// asked at each sale.
    fn details(&self) -> Option<ArticleDetails> {
        Some(ArticleDetails {
            name: self.name.clone(),
            price: if self.price.trim().is_empty() {
                Money(0)
            } else {
                typed_amount(&self.price)?
            },
            branches: self.branches.clone(),
        })
    }
}

/// The form over `kept`, or to add one, with what was typed and refused.
async fn form(
    state: &AppState,
    session: &ActiveSession,
    kept: Option<&Article>,
    (notice, typed): (Option<Notice>, Option<Typed>),
) -> Response {
    let t = &state.inner.i18n;
    let warns = typed.is_some();
    let (name, price, chosen) = match (typed, kept) {
        (Some(typed), _) => (typed.name, typed.price, typed.branches),
        (None, Some(kept)) => (
            kept.details.name.clone(),
            if kept.details.price.0 == 0 {
                String::new()
            } else {
                money(t, kept.details.price)
            },
            kept.details.branches.clone(),
        ),
        (None, None) => (String::new(), String::new(), Vec::new()),
    };
    let names = crate::active_branch::institution_branches(state).await;
    let mut branches: Vec<BarBranch> = (names.into_iter())
        .map(|(id, name)| BarBranch {
            id,
            name,
            selected: chosen.contains(&BranchId(id)),
        })
        .collect();
    branches.sort_by(|one, other| elzevir_domain::names::compare(&one.name, &other.name));
    let page = ArticlePage {
        t,
        csrf: &session.csrf,
        heading: kept.map_or_else(|| t.get("articles-new"), |kept| kept.details.name.clone()),
        action: kept.map_or_else(|| format!("{ARTICLES}/novo"), |kept| address(kept.id)),
        row_version: kept.map(|kept| kept.row_version),
        notice,
        name,
        price,
        branches,
        archived: kept.is_some_and(|kept| kept.archived),
        warns,
    };
    answered(&page, warns)
}

/// `GET /equipe/admin/artigos/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers, NEEDED) {
        Ok((session, _)) => form(&state, &session, None, (None, None)).await,
        Err(response) => *response,
    }
}

/// The article `number`.
async fn found(port: &Arc<dyn SalesDesk>, number: i64) -> Result<Article, Response> {
    let all = with(port, |port| port.articles()).await;
    let all = all.map_err(|error| failed(&error, NEEDED))?;
    (all.into_iter().find(|one| one.id.0 == number))
        .ok_or_else(|| StatusCode::NOT_FOUND.into_response())
}

/// `GET /equipe/admin/artigos/{article}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match found(&port, number).await {
        Ok(article) => {
            let said = notice(&state, &headers, &session, &address(article.id));
            form(&state, &session, Some(&article), (said, None)).await
        }
        Err(response) => response,
    }
}

/// Does what the form asks over `kept`, or adds an article.
async fn save(
    (state, headers): (&AppState, &HeaderMap),
    (session, port): (&ActiveSession, &Arc<dyn SalesDesk>),
    kept: Option<&Article>,
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let details = || {
        typed
            .details()
            .ok_or_else(|| refused(t.get("cash-refused-amount")))
    };
    let command = match (kept, typed.act.as_str()) {
        (None, "salvar") => details().map(SalesCommand::AddArticle),
        (Some(kept), act) => {
            let change = match act {
                "salvar" => details().map(ArticleChange::Details),
                "arquivar" => Ok(ArticleChange::Archived(true)),
                "restaurar" => Ok(ArticleChange::Archived(false)),
                _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
            };
            change.map(|change| SalesCommand::ChangeArticle {
                article: kept.id,
                row_version: typed.row_version,
                change,
            })
        }
        (None, _) => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let notice = match command {
        Err(notice) => notice,
        Ok(command) => {
            let actor = session.identity.id;
            match with(port, move |port| port.change_sales(actor, command)).await {
                Ok(_) => {
                    return go(
                        state,
                        (headers, session),
                        ARTICLES,
                        ok(t.get("articles-saved")),
                    );
                }
                Err(SalesError::Refused(refusal)) => said(t, &refusal, &[]),
                Err(error) => return failed(&error, NEEDED),
            }
        }
    };
    // A button alone has nothing typed to give back.
    let typed = (typed.act == "salvar").then_some(typed);
    let refused_alone = typed.is_none();
    let mut response = form(state, session, kept, (Some(notice), typed)).await;
    if refused_alone && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `POST /equipe/admin/artigos/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    save((&state, &headers), (&session, &port), None, typed).await
}

/// `POST /equipe/admin/artigos/{article}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match found(&port, number).await {
        Ok(article) => save((&state, &headers), (&session, &port), Some(&article), typed).await,
        Err(response) => response,
    }
}

/// `GET /equipe/admin/artigos/{article}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (_, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match found(&port, number).await {
        Ok(article) => {
            let of = Logged::Article(article.id);
            crate::entity_trail::of_sales(&state, &headers, of, &query).await
        }
        Err(response) => response,
    }
}
