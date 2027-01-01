// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's sign-in, under Administration
//! (docs/specs/operations/institutional-login.md).

use askama::Template;

use crate::{BarBranch, I18n, Notice};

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
    /// The offer to the staff, when it is registered.
    pub offer: Option<ProviderOffer>,
    /// Whether the offer was just changed.
    pub offered: bool,
    /// The offer to the patrons, when it is registered.
    pub patrons: Option<PatronOfferPart>,
    /// Whether that offer was just changed.
    pub offered_to_patrons: bool,
    /// How many accounts are linked there, in words; `None` when none is.
    pub linked: Option<String>,
}

/// Whether the staff enter by a provider.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing about the page"
)]
pub struct ProviderOffer {
    /// Where the change is sent.
    pub action: String,
    /// Whether the library offers it.
    pub offered: bool,
    /// Whether they enter by it now.
    pub in_force: bool,
    /// Whether what is written passed its test.
    pub tested: bool,
    /// Whether the password kept here no longer opens for who is linked.
    pub only: bool,
}

/// How the patrons enter by a provider.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing about the page"
)]
pub struct PatronOfferPart {
    /// Whether the password kept here no longer opens for who is linked.
    pub only: bool,
    /// Where the change is sent.
    pub action: String,
    /// Whether the library offers it.
    pub offered: bool,
    /// Whether they enter by it now.
    pub in_force: bool,
    /// Whether what is written passed its test.
    pub tested: bool,
    /// The address to register at the provider for them; `None` while the server does not
    /// know the address of the public site.
    pub return_address: Option<String>,
    /// What the first sign-in may find the record by.
    pub choices: Vec<FindByChoice>,
    /// The field of the provider with the number.
    pub field: String,
    /// Whether that field was refused.
    pub wrong_field: bool,
    /// Who has no record, and what each sign-in brings.
    pub newcomers: NewcomerPart,
    /// How many patrons are linked there, in words; `None` when none is.
    pub linked: Option<String>,
}

/// What a provider does with a person who has no record, and what it brings of who has one
/// (docs/specs/operations/institutional-login.md, section 7).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing about the page"
)]
pub struct NewcomerPart {
    /// `refuse`, `ask` or `register`.
    pub chosen: String,
    /// Where the new records are made.
    pub branches: Vec<PlaceChoice>,
    /// The category of those made at once.
    pub categories: Vec<PlaceChoice>,
    /// Whether the library has a category for new patrons to wait in.
    pub waiting: bool,
    /// Whether the place was refused.
    pub wrong: bool,
    /// Whether each sign-in brings the names.
    pub names: bool,
    /// Whether it brings the e-mail.
    pub email: bool,
}

/// A branch or a category to choose.
pub struct PlaceChoice {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// What the first sign-in of a patron may find the record by.
pub struct FindByChoice {
    /// Its value in the form.
    pub value: &'static str,
    /// What it is called.
    pub name: String,
    /// How many patrons have it, in words.
    pub found: String,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// A sign-in of the institution that a patron enters by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronWay {
    /// The number of the provider.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Since when, in words.
    pub since: String,
}

/// The end of a patron's session, which goes on to end the one of the provider.
#[derive(Template)]
#[template(path = "opac_leaving.html")]
pub struct OpacLeaving<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the provider ends its session.
    pub address: &'a str,
}

/// What became of authorizing a desk exception at the institution's sign-in.
#[derive(Template)]
#[template(path = "staff_exception_authorized.html")]
pub struct ExceptionAuthorized<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The login of who authorized it.
    pub login: Option<&'a str>,
    /// Why nobody did.
    pub refused: Option<String>,
    /// Where the provider ends the session of who was proved.
    pub leaves_at: Option<&'a str>,
}

/// The branch, asked of whoever the institution proved.
#[derive(Template)]
#[template(path = "staff_sign_in_branch.html")]
pub struct BranchAtSignIn<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of this step.
    pub csrf: &'a str,
    /// The name of the provider.
    pub provider: &'a str,
    /// Where it is sent.
    pub action: String,
    /// The branches; the chosen is marked.
    pub branches: &'a [BarBranch],
    /// The key of why the last choice did not serve.
    pub error: Option<&'static str>,
}

/// A provider as an account sees it.
pub struct LinkedRow {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether the staff enter by it now.
    pub offered: bool,
    /// Since when the account is linked there, in words.
    pub since: Option<String>,
}

/// One's own ways to enter by the institution's sign-in.
#[derive(Template)]
#[template(path = "staff_own_sign_in.html")]
pub struct OwnSignIn<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The login of the account.
    pub login: &'a str,
    /// The address of the page.
    pub page: &'static str,
    /// The providers.
    pub rows: Vec<LinkedRow>,
    /// The second factor; `None` when the library asks nobody for one.
    pub code: Option<crate::OwnCode>,
    /// What was just done.
    pub notice: Option<Notice>,
}

/// An invitation to link an account.
#[derive(Template)]
#[template(path = "staff_invitation.html")]
pub struct InvitationPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The login of the account; `None` when the invitation is not valid.
    pub login: Option<String>,
    /// The providers, each with where it begins.
    pub ways: Vec<(String, String)>,
    /// Why the last attempt linked nothing.
    pub refused: Option<String>,
}

/// Who came from the provider, before the account is linked to them.
#[derive(Template)]
#[template(path = "staff_link_confirmation.html")]
pub struct LinkConfirmation<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of this step.
    pub csrf: &'a str,
    /// Where it is sent.
    pub action: String,
    /// The login of the account.
    pub login: &'a str,
    /// The name of the provider.
    pub provider: &'a str,
    /// What the provider says of the person, each with its name.
    pub who: Vec<(String, String)>,
    /// Whether it asks for the password of here.
    pub asks_password: bool,
    /// Why the last confirmation linked nothing.
    pub refused: Option<&'a str>,
}

/// The part of an account's page about the institution's sign-in.
pub struct AccountSignIn {
    /// The providers.
    pub rows: Vec<LinkedRow>,
    /// Until when its invitation is valid, in words.
    pub invited: Option<String>,
    /// The address of an invitation just made, told once.
    pub made: Option<String>,
    /// Whether an invitation can be made: a provider is offered.
    pub can_invite: bool,
}
