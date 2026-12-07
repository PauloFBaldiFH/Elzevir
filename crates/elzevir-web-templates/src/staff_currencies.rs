// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the library's currencies (docs/specs/acquisitions/budgets.md, items 1
//! to 6).

use askama::Template;

use crate::{I18n, Notice};

/// One currency in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyRow {
    /// The ISO 4217 code.
    pub code: String,
    /// The name in the ISO 4217 list.
    pub name: String,
    /// A sample amount written with the symbol, such as `R$ 10,00`.
    pub sample: String,
    /// The rate, as shown.
    pub rate: String,
    /// The state's stored name (`active`, `offered` or `archived`).
    pub state: &'static str,
    /// The state, as shown.
    pub state_label: String,
}

/// A choice of a select of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyChoice {
    /// The value sent.
    pub value: String,
    /// The label shown.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// The form that adds a currency or edits one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyForm {
    /// The code being edited; `None` when adding.
    pub editing: Option<String>,
    /// The ISO 4217 codes offered when adding: those not in use.
    pub codes: Vec<CurrencyChoice>,
    /// The symbol as typed.
    pub symbol: String,
    /// Whether the symbol comes first.
    pub symbol_first: bool,
    /// Whether a space separates the symbol.
    pub symbol_space: bool,
    /// The rate as typed.
    pub rate: String,
    /// The three states, one chosen.
    pub states: Vec<CurrencyChoice>,
}

/// The currencies page (item 6).
#[derive(Template)]
#[template(path = "staff_currencies.html")]
pub struct StaffCurrencies<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The currencies, the active one first.
    pub rows: Vec<CurrencyRow>,
    /// The add or edit form.
    pub form: CurrencyForm,
}
