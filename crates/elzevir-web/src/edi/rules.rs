// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules for the MARC files of a connection
//! (docs/specs/acquisitions/order-files.md, items 7 to 9).
//!
//! Koha: `admin/marc_order_accounts.pl`.

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{
    EdiCommand, EdiConnection, EdiConnectionId, EdiError, EdiKind, EdiOutput, FindsBy, OrderRule,
    OrderRuleId, StoredRule,
};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_web_templates::{EdiChoice, EdiRuleRow, EdiRulesPage, I18n, Notice};
use serde::Deserialize;

use super::connections::{NEEDED, address, found};
use super::{Port, failed, opened, with, words};
use crate::AppState;
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// What the address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    regra: Option<i64>,
}

/// What a person sent.
#[derive(Debug, Default)]
struct Typed {
    csrf: String,
    row_version: i64,
    id: Option<OrderRuleId>,
    rule: OrderRule,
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
                "regra" => typed.id = Some(OrderRuleId(value.parse().ok()?)),
                "descricao" => typed.rule.description = value,
                "campo" => typed.rule.field = value,
                "valor" => typed.rule.value = value,
                "fundo" if value.is_empty() => typed.rule.fund = None,
                "fundo" => typed.rule.fund = Some(FundId(value.parse().ok()?)),
                "nome" => typed.rule.name_field = value,
                "acha" if value.is_empty() => typed.rule.finds = None,
                "acha" => typed.rule.finds = Some(FindsBy::of(&value)?),
                "acao" => typed.act = value,
                _ => return None,
            }
        }
        Some(typed)
    }

    /// The command it asks for, and what is said when it is done.
    fn command(&self, connection: EdiConnectionId) -> Option<(EdiCommand, &'static str)> {
        let row_version = self.row_version;
        match (self.act.as_str(), self.id) {
            ("salvar", rule) => Some((
                EdiCommand::SetRule {
                    connection,
                    row_version,
                    rule,
                    says: self.rule.clone(),
                },
                "edi-rule-saved",
            )),
            ("remover", Some(rule)) => Some((
                EdiCommand::RemoveRule {
                    connection,
                    row_version,
                    rule,
                },
                "edi-rule-removed",
            )),
            _ => None,
        }
    }
}

/// The page of the rules of a connection.
pub(super) fn page_of(connection: EdiConnectionId) -> String {
    format!("{}/regras", address(connection))
}

/// How titles are found, in words.
fn finds(t: &I18n, by: Option<FindsBy>) -> String {
    t.get(match by {
        None => "edi-rule-finds-never",
        Some(FindsBy::Isbn) => "edi-rule-finds-isbn",
        Some(FindsBy::Issn) => "edi-rule-finds-issn",
        Some(FindsBy::ControlNumber) => "edi-rule-finds-control",
    })
}

fn row(t: &I18n, (stored, here): (&StoredRule, bool), to: &str) -> EdiRuleRow {
    let rule = &stored.rule;
    let or = |text: &str, key: &str| {
        if text.is_empty() {
            t.get(key)
        } else {
            text.to_owned()
        }
    };
    EdiRuleRow {
        href: format!("{to}?regra={}", stored.id.0),
        here,
        description: rule.description.clone(),
        takes: if rule.field.is_empty() {
            t.get("edi-rule-takes-all")
        } else {
            t.get_texts(
                "edi-rule-takes-with",
                &[("field", &rule.field), ("value", &rule.value)],
            )
        },
        fund: or(&stored.fund_name, "edi-rule-fund-none"),
        name: or(&rule.name_field, "edi-rule-name-file"),
        finds: finds(t, rule.finds),
    }
}

/// The page, with what was said, over the rule that is there or what was typed.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    connection: &EdiConnection,
    (notice, at, typed): (Option<Notice>, Option<OrderRuleId>, Option<OrderRule>),
) -> Response {
    let id = connection.id;
    let rules = match with(port, move |port| port.order_rules(id)).await {
        Ok(rules) => rules,
        Err(error) => return failed(&error, NEEDED),
    };
    let kept = rules.iter().find(|rule| Some(rule.id) == at);
    if at.is_some() && kept.is_none() && typed.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let warns = typed.is_some();
    let rule = typed.unwrap_or_else(|| match kept {
        Some(kept) => kept.rule.clone(),
        None => OrderRule {
            finds: Some(FindsBy::Isbn),
            ..OrderRule::default()
        },
    });
    let funds = match super::apply::funds(state, session, rule.fund).await {
        Ok(funds) => funds,
        Err(response) => return *response,
    };
    let (t, to) = (&state.inner.i18n, page_of(id));
    let choices = (std::iter::once(None).chain(FindsBy::ALL.map(Some)))
        .map(|one| EdiChoice {
            value: one.map_or("", FindsBy::stored),
            name: finds(t, one),
            selected: one == rule.finds,
        })
        .collect();
    let page = EdiRulesPage {
        t,
        csrf: &session.csrf,
        connection: address(id),
        description: connection.details.description.clone(),
        notice,
        no_quotes: !connection.details.kinds.contains(&EdiKind::Quote),
        row_version: connection.row_version,
        total: counted(t, "edi-rule-count", rules.len()),
        rows: (rules.iter())
            .map(|one| row(t, (one, Some(one.id) == at), &to))
            .collect(),
        action: to,
        rule: kept.map(|kept| kept.id.0),
        name: rule.description,
        field: rule.field,
        value: rule.value,
        funds,
        name_field: rule.name_field,
        finds: choices,
        warns,
    };
    answered(&page, warns)
}

/// `GET /equipe/aquisicao/edi/conexoes/{connection}/regras`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let connection = match found(&port, number).await {
        Ok(connection) => connection,
        Err(response) => return response,
    };
    let said = notice(&state, &headers, &session, &page_of(connection.id));
    let at = asked.regra.map(OrderRuleId);
    page(&state, (&session, &port), &connection, (said, at, None)).await
}

/// `POST /equipe/aquisicao/edi/conexoes/{connection}/regras`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let connection = match found(&port, number).await {
        Ok(connection) => connection,
        Err(response) => return response,
    };
    let Some((command, said)) = typed.command(connection.id) else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let (t, actor) = (&state.inner.i18n, session.identity.id);
    match with(&port, move |port| port.change_edi(actor, command)).await {
        Ok(EdiOutput::Connection(id)) => {
            go(&state, (&headers, &session), &page_of(id), ok(t.get(said)))
        }
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => {
            let said = Some(refused(words::said(t, &refusal)));
            let back = (said, typed.id, Some(typed.rule));
            page(&state, (&session, &port), &connection, back).await
        }
        Err(error) => failed(&error, NEEDED),
    }
}
