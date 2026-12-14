// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal form of a subscription (docs/specs/serials/renewal-and-expiry.md,
//! item 16).

use std::collections::BTreeMap;

use askama::Template;

use crate::{ContentChoice, I18n};

/// The purchase suggestion's fields, when renewals add one (item 10).
#[derive(Debug, Clone)]
pub struct RenewSuggestionFields {
    /// The branches, the one chosen selected.
    pub branches: Vec<ContentChoice>,
    /// The note for the librarian who manages the request, as typed.
    pub note: String,
}

/// The renewal form (item 16).
#[derive(Template)]
#[template(path = "staff_subscription_renew.html")]
pub struct StaffSubscriptionRenew<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The heading, naming the title.
    pub heading: String,
    /// The subscription page's address, for "Back" and "Cancel".
    pub back: String,
    /// Where the form posts.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// The current start, length and end date, in words.
    pub current: String,
    /// Refusals that belong to no field.
    pub refused: Vec<String>,
    /// Refusals by field name.
    pub errors: BTreeMap<&'static str, String>,
    /// The new start date, as typed.
    pub start: String,
    /// The length, as typed.
    pub length: String,
    /// What the length counts, the one chosen selected.
    pub length_units: Vec<ContentChoice>,
    /// The end date as typed, when the frequency is irregular and so asks for it.
    pub end: Option<String>,
    /// The end date the renewal will give, in words, for a regular frequency.
    pub new_end: Option<String>,
    /// The suggestion's fields, when renewals add one.
    pub suggestion: Option<RenewSuggestionFields>,
}
