// SPDX-License-Identifier: GPL-3.0-or-later
//! The form where a staff account chooses the columns and the order of one list
//! (docs/specs/interface/account-preferences.md, items 16 to 24).

use askama::Template;

use crate::I18n;

/// The form, above the list's table.
#[derive(Template)]
#[template(path = "list_choices.html")]
pub struct ListChoices<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token.
    pub csrf: &'a str,
    /// Where the form is sent.
    pub action: &'static str,
    /// The list's address, without its parameters.
    pub list: &'a str,
    /// The address to come back to.
    pub back: &'a str,
    /// How many columns are left out.
    pub hidden: u64,
    /// The columns that may be left out.
    pub columns: Vec<ListColumn>,
    /// The order the list shows, and whether it is the one the account keeps; `None` on a
    /// list without orders, or whose address names none.
    pub order: Option<(&'a str, bool)>,
    /// The order the account keeps when the list shows another.
    pub order_elsewhere: Option<&'a str>,
}

/// One column that may be left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListColumn {
    /// The key of its name.
    pub key: String,
    /// Its name.
    pub name: String,
    /// Its place in the table, from 1.
    pub place: usize,
    /// Whether the account sees it.
    pub shown: bool,
}
