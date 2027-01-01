// SPDX-License-Identifier: GPL-3.0-or-later
//! The accounts of the other systems of the institution, under Administration
//! (docs/specs/operations/staff-api.md).

use askama::Template;

use crate::{BranchBox, DeskOption, I18n, Notice};

/// An account in the list.
pub struct SystemAccountRow {
    /// Its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// What it is for.
    pub purpose: String,
    /// The profile it follows.
    pub profile: String,
    /// Whether it may call, in words.
    pub standing: String,
    /// Its keys, in words.
    pub keys: String,
    /// Whether it calls nothing now, or a key is about to end.
    pub warned: bool,
    /// When a key of it was last used, in words.
    pub last_used: String,
}

/// The accounts of other systems.
#[derive(Template)]
#[template(path = "staff_system_accounts.html")]
pub struct SystemAccountsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done.
    pub notice: Option<Notice>,
    /// How many there are.
    pub total: String,
    /// The page of a new one.
    pub new: String,
    /// Where the other systems call.
    pub address: SystemAddress,
    /// The accounts.
    pub rows: Vec<SystemAccountRow>,
}

/// Where the other systems call.
pub struct SystemAddress {
    /// The address, when the library declared where its server is reached.
    pub address: Option<String>,
    /// Whether what is sent there can be read on the way.
    pub in_the_open: bool,
}

/// What is written about an account, as typed.
pub struct SystemAccountForm {
    /// Its name, only for a new one.
    pub name: String,
    /// What it is for.
    pub purpose: String,
    /// Who answers for it.
    pub responsible: String,
    /// Where it may call from.
    pub networks: String,
    /// The version it was made over.
    pub row_version: i64,
    /// The field a refusal is about.
    pub refused: Option<&'static str>,
}

impl SystemAccountForm {
    /// Whether the last save was refused because of `field`.
    #[must_use]
    pub fn wrong(&self, field: &str) -> bool {
        self.refused == Some(field)
    }
}

/// Where the permissions of an account hold.
pub struct SystemReach {
    /// `everywhere`, `only`, or nothing while nobody chose.
    pub chosen: &'static str,
    /// The branches.
    pub branches: Vec<BranchBox>,
}

/// A new account of another system.
#[derive(Template)]
#[template(path = "staff_system_account_new.html")]
pub struct NewSystemAccountPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The list.
    pub list: &'static str,
    /// This page.
    pub url: String,
    /// Why it was not created.
    pub refused: Option<String>,
    /// The fields as typed.
    pub form: SystemAccountForm,
    /// The profiles.
    pub profiles: Vec<DeskOption>,
    /// Where its permissions hold.
    pub reach: SystemReach,
}

/// A key of an account.
pub struct SystemKeyRow {
    /// What the other system names itself with.
    pub identifier: String,
    /// When it was made, when it ends and when it was last used, in words.
    pub dates: String,
    /// The warning that it ends soon.
    pub warning: Option<String>,
}

/// A key just made.
pub struct SystemKeyMade {
    /// What the other system names itself with.
    pub identifier: String,
    /// The secret, shown once.
    pub secret: String,
}

/// How long a new key lasts.
pub struct KeyLifeOption {
    /// What the form sends.
    pub value: &'static str,
    /// In words.
    pub name: String,
    /// Whether it is the one offered.
    pub selected: bool,
}

/// A call on the page of its account.
pub struct SystemCallRow {
    /// When.
    pub at: String,
    /// The method and the address, as the contract writes them.
    pub operation: String,
    /// The answer, in words.
    pub answer: String,
    /// Whether it was a refusal.
    pub refused: bool,
    /// From which address.
    pub origin: String,
    /// With which key.
    pub key: String,
    /// How long it took.
    pub took: String,
}

/// The last calls of an account.
pub struct SystemCallsView {
    /// How many there are.
    pub total: String,
    /// Whether only the refused ones are shown.
    pub only_refused: bool,
    /// Where all are.
    pub all: String,
    /// Where only the refused ones are.
    pub refused: String,
    /// The calls of this page.
    pub rows: Vec<SystemCallRow>,
    /// The page of newer ones.
    pub previous: Option<String>,
    /// The page of older ones.
    pub next: Option<String>,
}

/// The page of an account.
#[derive(Template)]
#[template(path = "staff_system_account.html")]
pub struct SystemAccountPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The list.
    pub list: &'static str,
    /// This page.
    pub url: String,
    /// Its History.
    pub history: String,
    /// Its name.
    pub name: String,
    /// Whether it may call.
    pub active: bool,
    /// What was just done, or why it was refused.
    pub notice: Option<Notice>,
    /// The key just made.
    pub made: Option<SystemKeyMade>,
    /// The keys in force.
    pub keys: Vec<SystemKeyRow>,
    /// Whether one more may be made.
    pub another_key: bool,
    /// How long a new one lasts.
    pub lives: Vec<KeyLifeOption>,
    /// Where it calls.
    pub address: SystemAddress,
    /// What it may do there now.
    pub allowed: Vec<String>,
    /// The profiles.
    pub profiles: Vec<DeskOption>,
    /// Where its permissions hold.
    pub reach: SystemReach,
    /// What is written about it.
    pub form: SystemAccountForm,
    /// The last calls.
    pub calls: SystemCallsView,
}
