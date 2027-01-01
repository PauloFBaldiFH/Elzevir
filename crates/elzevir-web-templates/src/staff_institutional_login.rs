// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's sign-in, under Administration
//! (docs/specs/operations/institutional-login.md).

use askama::Template;

use crate::I18n;

/// A provider in the list.
pub struct ProviderRow {
    /// Its page.
    pub url: String,
    /// Its name.
    pub name: String,
    /// The issuer's address.
    pub issuer: String,
    /// Where it stands, in words.
    pub standing: String,
    /// Whether something is still missing.
    pub incomplete: bool,
}

/// The providers the library registered.
#[derive(Template)]
#[template(path = "staff_sign_in_providers.html")]
pub struct ProvidersPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What was just done, and whether it is a refusal.
    pub notice: Option<(String, bool)>,
    /// How many there are.
    pub total: String,
    /// Whether there are as many as there may be.
    pub full: bool,
    /// The providers.
    pub rows: Vec<ProviderRow>,
}

/// The fields of a provider.
pub struct ProviderForm {
    /// Where it is sent.
    pub action: String,
    /// The version the fields are over; `None` for a new provider.
    pub row_version: Option<i64>,
    /// The name on the button.
    pub name: String,
    /// The issuer's address.
    pub issuer: String,
    /// The client identifier.
    pub client_id: String,
    /// The domains of the institution.
    pub domains: String,
    /// Whether it may be on the library's own network.
    pub own_network: bool,
    /// Whether the domains are of use for this address.
    pub of_domains: bool,
    /// Whether the secret is kept, in words; `None` for a new provider.
    pub secret: Option<String>,
    /// The field a refusal is about.
    pub refused: Option<&'static str>,
}

impl ProviderForm {
    /// Whether the last save was refused because of `field`.
    #[must_use]
    pub fn wrong(&self, field: &str) -> bool {
        self.refused == Some(field)
    }

    /// Whether the last save was refused because of one field, which then has the focus.
    #[must_use]
    pub fn names_a_field(&self) -> bool {
        self.refused.is_some_and(|field| !field.is_empty())
    }
}

/// How a test ended.
pub struct ProviderTested {
    /// Whether nobody was proved.
    pub failed: bool,
    /// How it ended, and what to do.
    pub text: String,
    /// What came, each with its name.
    pub lines: Vec<(String, String)>,
}

/// The page of a provider.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one shows its own message of the page"
)]
#[derive(Template)]
#[template(path = "staff_sign_in_provider.html")]
pub struct ProviderPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The heading.
    pub heading: String,
    /// The list.
    pub list: &'static str,
    /// Its History, when it is registered.
    pub history: Option<String>,
    /// Where it stands, when it is registered.
    pub standing: Option<String>,
    /// Why the last save was refused.
    pub refused: Option<String>,
    /// Whether it was just saved.
    pub saved: bool,
    /// How the test ended.
    pub tested: Option<ProviderTested>,
    /// The fields.
    pub form: ProviderForm,
    /// Whether the form holds what was not saved.
    pub unsaved: bool,
    /// The address to register at the provider.
    pub return_address: Option<String>,
    /// Whether that address is missing from the configuration of the server.
    pub no_address: bool,
    /// Where the test begins, when it can.
    pub test: Option<String>,
    /// Whether this computer cannot check a certificate.
    pub no_flow: bool,
    /// Where the removal is sent, when it is registered.
    pub remove: Option<String>,
}
