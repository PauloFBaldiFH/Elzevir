// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a visitor's own searches (docs/specs/opac/own-searches.md).

use askama::Template;

use crate::I18n;

/// Where a search on the page of results is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchKeeping {
    /// The browser keeps it in the tab (item 2).
    InTheTab,
    /// The browser sends it to the account of the patron who asked for it, with the token of
    /// their session (item 10).
    OnTheAccount(String),
}

impl SearchKeeping {
    /// The token the browser sends the search to the account with.
    pub(crate) fn token(&self) -> Option<&str> {
        match self {
            Self::InTheTab => None,
            Self::OnTheAccount(token) => Some(token),
        }
    }
}

/// `GET /my-searches` (items 5 and 12): for a visitor the same page for everybody, which the
/// browser fills; for a patron, with the choice of keeping them and those kept.
#[derive(Template)]
#[template(path = "opac_own_searches.html")]
pub struct OpacOwnSearches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What a signed-in patron sees besides; `None` for a visitor.
    pub account: Option<OnAccount>,
}

impl OpacOwnSearches<'_> {
    /// Whether the account of the signed-in patron keeps their searches.
    fn account_keeps(&self) -> bool {
        self.account
            .as_ref()
            .is_some_and(|account| account.kept.is_some())
    }
}

/// The searches of a patron's account.
pub struct OnAccount {
    /// Token of the forms.
    pub csrf: String,
    /// Those kept, the latest first; `None` for a patron who did not ask for it.
    pub kept: Option<Vec<AccountSearch>>,
    /// Whether the library still offers the list, so that new ones may be kept.
    pub offered: bool,
    /// How long they stay and how many.
    pub how_long: String,
    /// What the last form did, as a text's key.
    pub done: Option<&'static str>,
}

/// A search kept on the account.
pub struct AccountSearch {
    /// Its address.
    pub address: String,
    /// The search in words.
    pub said: String,
    /// How many records it found, as a sentence.
    pub found: String,
}
