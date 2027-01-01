// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal of the enrolment by the patron: the rule of a category and the patron's own
//! page (docs/specs/circulation/self-renewal.md).

use askama::Template;

use crate::I18n;

/// The rule of a category, as typed or as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfRenewalForm {
    /// Whether its patrons may renew.
    pub offered: bool,
    /// From how many days before the last day.
    pub before: String,
    /// Until how many days after it.
    pub after: String,
    /// The debt below which it goes all the same (`12,50`).
    pub debt: String,
    /// The questions, one to a line.
    pub questions: String,
    /// What to say to who answers no.
    pub refusal: String,
}

/// `/equipe/leitores/categorias/{id}/renovacao` (items 1 to 3).
#[derive(Template)]
#[template(path = "staff_self_renewal.html")]
pub struct StaffSelfRenewal<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// The category.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// The mark of the rule as read, which the form sends back.
    pub read: String,
    /// The fields.
    pub form: SelfRenewalForm,
    /// Most days a field takes.
    pub max_days: u32,
    /// What an empty number of days before stands for.
    pub before_hint: Option<String>,
    /// Whether it was just saved.
    pub saved: bool,
    /// Fluent key of the refusal.
    pub refused: Option<&'static str>,
}

/// What the patron's page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnRenewalStep {
    /// The dates, the details and the questions (item 7).
    Form {
        /// The last day now, and the one once renewed.
        dates: String,
        /// What the renewal adds to the account (docs/specs/circulation/enrolment-fee.md,
        /// item 12).
        fee: Option<String>,
        /// The details the library has, by name.
        details: Vec<(String, String)>,
        /// Where the patron asks to change them.
        change: Option<&'static str>,
        /// The questions.
        questions: Vec<String>,
        /// Whether a question was left without an answer.
        unanswered: bool,
    },
    /// Nothing was renewed, and why.
    Stopped(String),
}

/// `/conta/inscricao` (items 7 to 9).
#[derive(Template)]
#[template(path = "opac_self_renewal.html")]
pub struct OpacSelfRenewal<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// What the page shows.
    pub step: OwnRenewalStep,
}

/// What the account says of the renewal (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnRenewalOffer {
    /// The patron may renew, on this page.
    Open(&'static str),
    /// What stops it.
    Stopped(String),
}
