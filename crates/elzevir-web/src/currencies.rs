// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the library's currencies (docs/specs/acquisitions/budgets.md, items 1
//! to 6).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::currencies::{
    Currencies, CurrenciesError, CurrencyChangeRefusal, CurrencyCommand, CurrencyOutput,
};
use elzevir_app::staff::Permission;
use elzevir_data::currency::iso_currencies;
use elzevir_domain::acquisitions::currency::{
    Currency, CurrencyCode, CurrencyRefusal, CurrencyState, ExchangeRate,
};
use elzevir_web_templates::{
    CurrencyChoice, CurrencyForm, CurrencyRow, I18n, Notice, StaffCurrencies,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The signed-in operator with the currencies permission and the store, or the answer
/// that ends the request (item 6).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Currencies>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(currencies) = state.currencies.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Currencies) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Currencies])));
    }
    Ok((session, currencies))
}

/// Whether the operator may keep the currencies, for the drawer.
pub(crate) fn keeps_currencies(state: &AppState, session: &ActiveSession) -> bool {
    state.currencies.is_some() && session.identity.can(Permission::Currencies)
}

/// The form's fields as posted, also used to fill the form again after a refusal.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct CurrencyFields {
    csrf: String,
    #[serde(default)]
    editing: Option<String>,
    #[serde(default)]
    code: String,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    place: Option<String>,
    #[serde(default)]
    space: Option<String>,
    #[serde(default)]
    rate: String,
    #[serde(default)]
    state: String,
}

impl CurrencyFields {
    /// The fields of a stored currency, for its edit form.
    fn of(t: &I18n, currency: &Currency) -> Self {
        Self {
            csrf: String::new(),
            editing: Some(currency.code.to_string()),
            code: currency.code.to_string(),
            symbol: currency.symbol.clone(),
            place: Some(
                if currency.symbol_first {
                    "before"
                } else {
                    "after"
                }
                .to_owned(),
            ),
            space: currency.symbol_space.then(|| "1".to_owned()),
            rate: if currency.state == CurrencyState::Active {
                String::new()
            } else {
                shown_rate(t, currency.rate)
            },
            state: currency.state.as_str().to_owned(),
        }
    }

    /// The command the form asks for, or the refusal of a field; `None` for a form no page
    /// sends.
    fn command(&self) -> Option<Result<CurrencyCommand, CurrencyRefusal>> {
        let state = CurrencyState::from_name(&self.state)?;
        let symbol_first = match self.place.as_deref() {
            None | Some("before") => true,
            Some("after") => false,
            Some(_) => return None,
        };
        if self
            .editing
            .as_deref()
            .is_some_and(|editing| editing != self.code)
        {
            return None;
        }
        let currency = (|| {
            let code = CurrencyCode::parse(&self.code)?;
            // The active currency's rate is 1 whatever is typed (item 3).
            let rate = if state == CurrencyState::Active && self.rate.trim().is_empty() {
                ExchangeRate::ONE
            } else {
                ExchangeRate::parse(&self.rate)?
            };
            Ok(Currency {
                code,
                symbol: self.symbol.clone(),
                symbol_first,
                symbol_space: self.space.is_some(),
                rate,
                state,
            })
        })();
        Some(currency.map(|currency| {
            if self.editing.is_some() {
                CurrencyCommand::Edit(currency)
            } else {
                CurrencyCommand::Add(currency)
            }
        }))
    }
}

/// The Fluent key of a refusal.
const fn refusal_key(refusal: &CurrencyChangeRefusal) -> &'static str {
    match refusal {
        CurrencyChangeRefusal::Invalid(CurrencyRefusal::UnknownCode { .. }) => {
            "currencies-error-code"
        }
        CurrencyChangeRefusal::Invalid(CurrencyRefusal::BadRate) => "currencies-error-rate",
        CurrencyChangeRefusal::Invalid(CurrencyRefusal::RateOutOfRange) => {
            "currencies-error-rate-range"
        }
        CurrencyChangeRefusal::Invalid(CurrencyRefusal::SymbolLength { .. }) => {
            "currencies-error-symbol"
        }
        CurrencyChangeRefusal::Taken(_) => "currencies-error-taken",
        CurrencyChangeRefusal::Unknown(_) => "currencies-error-unknown",
        CurrencyChangeRefusal::NoActive => "currencies-error-no-active",
        CurrencyChangeRefusal::ActiveDeleted => "currencies-error-active-deleted",
        CurrencyChangeRefusal::InUse(_) => "currencies-error-in-use",
    }
}

/// A sample amount written as the currency writes it.
fn sample(t: &I18n, currency: &Currency) -> String {
    let amount = t.get("currencies-sample-amount");
    let space = if currency.symbol_space { " " } else { "" };
    if currency.symbol_first {
        format!("{}{space}{amount}", currency.symbol)
    } else {
        format!("{amount}{space}{}", currency.symbol)
    }
}

/// The rate as the page language writes numbers.
pub(crate) fn shown_rate(t: &I18n, rate: ExchangeRate) -> String {
    let shown = rate.to_string();
    if t.get("currencies-sample-amount").contains(',') {
        shown.replace('.', ",")
    } else {
        shown
    }
}

fn rows(t: &I18n, currencies: &[Currency]) -> Vec<CurrencyRow> {
    currencies
        .iter()
        .map(|currency| CurrencyRow {
            code: currency.code.to_string(),
            name: currency.code.name().to_owned(),
            sample: sample(t, currency),
            rate: shown_rate(t, currency.rate),
            state: currency.state.as_str(),
            state_label: t.get(&format!("currencies-state-{}", currency.state.as_str())),
        })
        .collect()
}

fn form(t: &I18n, currencies: &[Currency], fields: &CurrencyFields) -> CurrencyForm {
    let first = currencies.is_empty();
    let chosen_state = CurrencyState::from_name(&fields.state).unwrap_or(if first {
        CurrencyState::Active
    } else {
        CurrencyState::Offered
    });
    CurrencyForm {
        editing: fields.editing.clone(),
        codes: iso_currencies()
            .iter()
            .filter(|iso| !currencies.iter().any(|kept| kept.code.as_str() == iso.code))
            .map(|iso| CurrencyChoice {
                value: iso.code.to_owned(),
                label: format!("{} – {}", iso.code, iso.name),
                selected: iso.code == fields.code,
            })
            .collect(),
        symbol: fields.symbol.clone(),
        symbol_first: fields.place.as_deref() != Some("after"),
        symbol_space: fields.space.is_some(),
        rate: fields.rate.clone(),
        states: CurrencyState::ALL
            .into_iter()
            .map(|state| CurrencyChoice {
                value: state.as_str().to_owned(),
                label: t.get(&format!("currencies-state-{}", state.as_str())),
                selected: state == chosen_state,
            })
            .collect(),
    }
}

/// The page, with the notices of the last change and the form's fields.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    currencies: Arc<dyn Currencies>,
    notices: Vec<Notice>,
    fields: Option<CurrencyFields>,
    editing: Option<String>,
) -> Response {
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || currencies.currencies()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let fields = fields
        .or_else(|| {
            let editing = editing?;
            stored
                .iter()
                .find(|currency| currency.code.as_str() == editing)
                .map(|currency| CurrencyFields::of(t, currency))
        })
        .unwrap_or_default();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffCurrencies {
        t,
        csrf: &session.csrf,
        notices,
        rows: rows(t, &stored),
        form: form(t, &stored, &fields),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the page: the currency whose form opens.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    editar: Option<String>,
}

/// `GET /equipe/aquisicao/moedas`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, currencies)) => {
            page(
                &state,
                &session,
                currencies,
                Vec::new(),
                None,
                params.editar,
            )
            .await
        }
        Err(response) => *response,
    }
}

/// Sends `command` to the writer and turns the answer into notices; `None` when storage
/// failed.
async fn submit(
    state: &AppState,
    session: &ActiveSession,
    currencies: &Arc<dyn Currencies>,
    command: CurrencyCommand,
) -> Option<Result<Notice, Notice>> {
    let actor = session.identity.id;
    let writer = Arc::clone(currencies);
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let t = &state.inner.i18n;
    match done {
        Ok(Ok(CurrencyOutput::Saved {
            code,
            former_active: Some(former),
        })) => Some(Ok(ok(t.get_texts(
            "currencies-took-active",
            &[("code", code.as_str()), ("former", former.as_str())],
        )))),
        Ok(Ok(CurrencyOutput::Saved { .. })) => Some(Ok(ok(t.get("currencies-saved")))),
        Ok(Ok(CurrencyOutput::Deleted(code))) => Some(Ok(ok(t.get_with(
            "currencies-deleted",
            "code",
            code.as_str(),
        )))),
        Ok(Err(CurrenciesError::Refused(refusal))) => {
            Some(Err(refused(t.get(refusal_key(&refusal)))))
        }
        // The page never sends the switch's command, so its answer means a mix-up.
        Ok(Ok(CurrencyOutput::KohaMigrated(_)) | Err(_)) | Err(_) => None,
    }
}

/// `POST /equipe/aquisicao/moedas`: adds or edits a currency.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<CurrencyFields>,
) -> Response {
    let (session, currencies) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let command = match fields.command() {
        None => return StatusCode::BAD_REQUEST.into_response(),
        Some(Err(refusal)) => {
            let notice = refused(t.get(refusal_key(&CurrencyChangeRefusal::Invalid(refusal))));
            return page(
                &state,
                &session,
                currencies,
                vec![notice],
                Some(fields),
                None,
            )
            .await;
        }
        Some(Ok(command)) => command,
    };
    match submit(&state, &session, &currencies, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice)) => page(&state, &session, currencies, vec![notice], None, None).await,
        Some(Err(notice)) => {
            page(
                &state,
                &session,
                currencies,
                vec![notice],
                Some(fields),
                None,
            )
            .await
        }
    }
}

/// The delete button's form.
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
    code: String,
}

/// `POST /equipe/aquisicao/moedas/apagar`.
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> Response {
    let (session, currencies) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(code) = CurrencyCode::parse(&form.code) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match submit(&state, &session, &currencies, CurrencyCommand::Delete(code)).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice) | Err(notice)) => {
            page(&state, &session, currencies, vec![notice], None, None).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(code: &str, rate: &str, state: &str) -> CurrencyFields {
        CurrencyFields {
            code: code.to_owned(),
            symbol: "US$".to_owned(),
            rate: rate.to_owned(),
            state: state.to_owned(),
            ..CurrencyFields::default()
        }
    }

    #[test]
    fn the_form_becomes_a_command_or_a_field_refusal() {
        let Some(Ok(CurrencyCommand::Add(added))) = fields("USD", "5,43", "offered").command()
        else {
            panic!("expected an add")
        };
        assert_eq!(added.rate.scaled(), 543_000);
        assert!(added.symbol_first && !added.symbol_space);
        let Some(Ok(CurrencyCommand::Add(active))) = fields("BRL", "", "active").command() else {
            panic!("expected an add")
        };
        assert_eq!(active.rate, ExchangeRate::ONE);
        assert_eq!(
            fields("USD", "", "offered").command(),
            Some(Err(CurrencyRefusal::BadRate))
        );
        assert!(matches!(
            fields("REAL", "1", "offered").command(),
            Some(Err(CurrencyRefusal::UnknownCode { .. }))
        ));
        assert_eq!(fields("USD", "1", "paused").command(), None);
        let edit = CurrencyFields {
            editing: Some("USD".to_owned()),
            place: Some("after".to_owned()),
            space: Some("1".to_owned()),
            ..fields("USD", "5", "archived")
        };
        let Some(Ok(CurrencyCommand::Edit(edited))) = edit.command() else {
            panic!("expected an edit")
        };
        assert!(!edited.symbol_first && edited.symbol_space);
        let renamed = CurrencyFields {
            editing: Some("EUR".to_owned()),
            ..fields("USD", "5", "offered")
        };
        assert_eq!(renamed.command(), None, "an edit never changes the code");
    }
}
