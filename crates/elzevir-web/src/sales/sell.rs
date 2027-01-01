// SPDX-License-Identifier: GPL-3.0-or-later
//! Selling (docs/specs/circulation/sales.md, items 5 to 12).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::cash::CashRegisterId;
use elzevir_app::patron_payment_methods::PaymentMethodId;
use elzevir_app::sales::{
    Article, ArticleId, SaleId, SaleItem, SalesCommand, SalesDesk, SalesError, SalesOutput,
    SalesRefusal, Sell,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, Notice, SaleSum, SellPage, SellRow};
use serde::Deserialize;

use super::words::said;
use super::{PATH, failed, keeps, made, methods, opened, registers, with};
use crate::AppState;
use crate::active_branch::within_reach;
use crate::cash::{answered, at_branch, counted, go, notice};
use crate::circulation::{money, now, ok, refused};
use crate::patron_account::typed_amount;
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::CashSessions;

/// What the address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    /// The branch, or empty for the active one.
    biblioteca: String,
}

/// An article as the form sends it back.
#[derive(Debug, Default)]
struct TypedItem {
    article: i64,
    shown: i64,
    price: String,
    quantity: String,
}

/// What a person sent.
#[derive(Debug, Default)]
struct Typed {
    csrf: String,
    send: String,
    branch: i64,
    items: Vec<TypedItem>,
    method: Option<i64>,
    register: Option<i64>,
    card: String,
    handed: String,
    /// Only work the sum out.
    sums: bool,
}

/// An optional number of the form: empty is none, and what is no number is no form of ours.
fn chosen(value: &str) -> Result<Option<i64>, std::num::ParseIntError> {
    if value.is_empty() {
        Ok(None)
    } else {
        value.parse().map(Some)
    }
}

impl Typed {
    /// The form, whose fields of each article follow its number; `None` when it is none of
    /// this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "send" => typed.send = value,
                "biblioteca" => typed.branch = value.parse().ok()?,
                "artigo" => typed.items.push(TypedItem {
                    article: value.parse().ok()?,
                    ..TypedItem::default()
                }),
                "visto" => typed.items.last_mut()?.shown = value.parse().ok()?,
                "preco" => typed.items.last_mut()?.price = value,
                "quantos" => typed.items.last_mut()?.quantity = value,
                "metodo" => typed.method = chosen(&value).ok()?,
                "caixa" => typed.register = chosen(&value).ok()?,
                "cartao" => typed.card = value.trim().to_owned(),
                "entregue" => typed.handed = value,
                "acao" => match value.as_str() {
                    "vender" => {}
                    "somar" => typed.sums = true,
                    _ => return None,
                },
                _ => return None,
            }
        }
        Some(typed)
    }

    /// What is sold: the articles with a quantity.
    fn sold(&self) -> Result<Vec<SaleItem>, Wrong> {
        let mut sold = Vec::new();
        for item in &self.items {
            let quantity = match item.quantity.trim() {
                "" => 0,
                typed => typed
                    .parse()
                    .map_err(|_| Wrong::Refused(SalesRefusal::Quantity))?,
            };
            if quantity == 0 {
                continue;
            }
            sold.push(SaleItem {
                article: ArticleId(item.article),
                quantity,
                // An empty price is one not said.
                unit: if item.price.trim().is_empty() {
                    Money(0)
                } else {
                    typed_amount(&item.price).ok_or(Wrong::Amount)?
                },
                shown: Money(item.shown),
            });
        }
        Ok(sold)
    }

    fn handed(&self) -> Result<Option<Money>, Wrong> {
        if self.handed.trim().is_empty() {
            return Ok(None);
        }
        typed_amount(&self.handed).map(Some).ok_or(Wrong::Amount)
    }
}

/// Why the form sells nothing.
enum Wrong {
    /// It is no form of the page.
    Form,
    /// An amount is not one.
    Amount,
    /// No patron has the card.
    Card,
    /// The sale is not one.
    Refused(SalesRefusal),
    /// The accounts could not be read.
    Unavailable,
}

/// What to give back of the money handed (item 12).
fn change(t: &I18n, total: Money, handed: Option<Money>) -> Option<String> {
    let handed = handed?;
    let left = handed.0 - total.0;
    Some(if left < 0 {
        t.get_with("sales-handed-short", "amount", &money(t, Money(-left)))
    } else {
        t.get_with("sales-change", "amount", &money(t, Money(left)))
    })
}

/// `GET /equipe/circulacao/vendas`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let asked = asked.biblioteca.trim().parse().ok().map(BranchId);
    let said = notice(&state, &headers, &session, PATH);
    page(&state, &session, &port, asked, Shown::first(said)).await
}

/// What the page shows besides the articles.
#[derive(Default)]
struct Shown {
    notice: Option<Notice>,
    typed: Option<Typed>,
    sum: Option<SaleSum>,
}

impl Shown {
    fn first(notice: Option<Notice>) -> Self {
        Self {
            notice,
            ..Self::default()
        }
    }
}

/// An article of the page, holding what was typed of it while its price is the one shown.
fn row(t: &I18n, article: &Article, typed: Option<&Typed>) -> SellRow {
    let price = article.details.price;
    let typed =
        typed.and_then(|typed| (typed.items.iter()).find(|one| one.article == article.id.0));
    let price_now = || {
        if price.0 == 0 {
            String::new()
        } else {
            money(t, price)
        }
    };
    SellRow {
        id: article.id.0,
        name: article.details.name.clone(),
        shown: price.0,
        price: match typed {
            Some(typed) if typed.shown == price.0 => typed.price.clone(),
            _ => price_now(),
        },
        quantity: typed
            .map(|typed| typed.quantity.clone())
            .unwrap_or_default(),
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: &Arc<dyn SalesDesk>,
    asked: Option<BranchId>,
    shown: Shown,
) -> Response {
    let (branches, at) = match at_branch(state, session, (asked, NEEDED)).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let articles = match with(port, |port| port.articles()).await {
        Ok(articles) => articles,
        Err(error) => return failed(&error, NEEDED),
    };
    let Shown { notice, typed, sum } = shown;
    let method = typed.as_ref().and_then(|typed| typed.method);
    let methods = match methods(state, method).await {
        Ok(methods) => methods,
        Err(response) => return response,
    };
    let register = typed.as_ref().and_then(|typed| typed.register);
    let cash = registers(state, session, (at.map(|at| at.0), register)).await;
    let Ok(new) = random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows: Vec<_> = (articles.iter())
        .filter(|article| at.is_some_and(|at| article.sold_at(at)))
        .map(|article| row(t, article, typed.as_ref()))
        .collect();
    let refusal = notice.as_ref().is_some_and(|notice| notice.refused);
    let page = SellPage {
        t,
        csrf: &session.csrf,
        // A form that came back is the same form.
        send: (typed.as_ref().map(|typed| typed.send.clone()))
            .filter(|send| !send.is_empty())
            .unwrap_or(new),
        notice,
        branches,
        branch: at.map_or(0, |at| at.0),
        total: counted(t, "articles-count", rows.len()),
        rows,
        methods,
        cash,
        card: session.identity.can(Permission::OperateDesk).then(|| {
            typed
                .as_ref()
                .map(|typed| typed.card.clone())
                .unwrap_or_default()
        }),
        handed: (typed.as_ref().map(|typed| typed.handed.clone())).unwrap_or_default(),
        sum,
        warns: typed.is_some(),
        keeps: keeps(state, session),
    };
    answered(&page, refusal)
}

/// The patron of the card typed, by who works with patrons (item 9).
async fn buyer(
    state: &AppState,
    session: &ActiveSession,
    card: &str,
) -> Result<Option<PatronId>, Wrong> {
    if card.is_empty() {
        return Ok(None);
    }
    if !session.identity.can(Permission::OperateDesk) {
        return Err(Wrong::Form);
    }
    let accounts = state.accounts.clone().ok_or(Wrong::Unavailable)?;
    let card = card.to_owned();
    match tokio::task::spawn_blocking(move || accounts.credentials(&card)).await {
        Ok(Ok(Some(found))) => Ok(Some(found.id)),
        Ok(Ok(None)) => Err(Wrong::Card),
        _ => Err(Wrong::Unavailable),
    }
}

/// The sale the form asks for.
async fn sale(state: &AppState, session: &ActiveSession, typed: &Typed) -> Result<Sell, Wrong> {
    let sell = Sell {
        desk: BranchId(typed.branch),
        register: typed.register.map(CashRegisterId),
        method: typed.method.map(PaymentMethodId),
        patron: buyer(state, session, &typed.card).await?,
        items: typed.sold()?,
        at: now(state),
        send: SendId::parse(&typed.send).ok_or(Wrong::Form)?,
    };
    Ok(sell)
}

/// What came of a form.
enum Done {
    /// It was sold.
    Sold(SaleId, Option<String>),
    /// The sum only.
    Sum(SaleSum),
}

async fn done(
    state: &AppState,
    session: &ActiveSession,
    port: &Arc<dyn SalesDesk>,
    typed: &Typed,
) -> Result<Done, Result<Wrong, SalesError>> {
    let t = &state.inner.i18n;
    let sell = sale(state, session, typed).await.map_err(Ok)?;
    let total = sell
        .total()
        .map_err(|refusal| Ok(Wrong::Refused(refusal)))?;
    let handed = typed.handed().map_err(Ok)?;
    let change = change(t, total, handed);
    if typed.sums {
        return Ok(Done::Sum(SaleSum {
            total: money(t, total),
            change,
        }));
    }
    crate::cash::chosen(state, session, (sell.desk, sell.register));
    let actor = session.identity.id;
    match with(port, move |port| {
        port.change_sales(actor, SalesCommand::Sell(sell))
    })
    .await
    {
        Ok(SalesOutput::Sold { sale, .. }) => Ok(Done::Sold(sale, change)),
        Ok(_) => Err(Err(SalesError::Unavailable("another answer".to_owned()))),
        Err(SalesError::Refused(refusal)) => Err(Ok(Wrong::Refused(refusal))),
        Err(error) => Err(Err(error)),
    }
}

/// `POST /equipe/circulacao/vendas`.
pub(super) async fn act(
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
    let branch = BranchId(typed.branch);
    if let Err(refusal) = within_reach(&state, &session, branch, NEEDED).await {
        return refusal;
    }
    let t = &state.inner.i18n;
    let wrong = match done(&state, &session, &port, &typed).await {
        Ok(Done::Sold(sale, change)) => {
            let mut text = t.get("sales-sold");
            if let Some(change) = change {
                text.push(' ');
                text.push_str(&change);
            }
            return go(
                &state,
                (&headers, &session),
                &made::just_sold(sale),
                ok(text),
            );
        }
        Ok(Done::Sum(sum)) => {
            let shown = Shown {
                notice: None,
                typed: Some(typed),
                sum: Some(sum),
            };
            return page(&state, &session, &port, Some(branch), shown).await;
        }
        Err(Ok(wrong)) => wrong,
        Err(Err(error)) => return failed(&error, NEEDED),
    };
    let notice = match wrong {
        Wrong::Form => return (StatusCode::BAD_REQUEST, "unknown form").into_response(),
        Wrong::Unavailable => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Wrong::Amount => refused(t.get("cash-refused-amount")),
        Wrong::Card => refused(t.get("sales-refused-unknown-patron")),
        Wrong::Refused(refusal) => {
            // Only to name the article; without them its number is said.
            let articles = with(&port, |port| port.articles())
                .await
                .unwrap_or_default();
            said(t, &refusal, &articles)
        }
    };
    let shown = Shown {
        notice: Some(notice),
        typed: Some(typed),
        sum: None,
    };
    page(&state, &session, &port, Some(branch), shown).await
}
