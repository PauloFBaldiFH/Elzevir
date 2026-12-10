// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking to change their details on the OPAC, and the staff list of those
//! requests (docs/specs/opac/patron-account.md, items 48 to 51).

use askama::Template;

use crate::{I18n, Notice};

/// One field of the OPAC form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailInput {
    /// Its name in the form.
    pub name: &'static str,
    /// Fluent key of its label.
    pub label: &'static str,
    /// The `type` of the input.
    pub kind: &'static str,
    /// The `autocomplete` hint.
    pub autocomplete: &'static str,
    /// Most characters typed.
    pub max: usize,
    /// What it shows.
    pub value: String,
    /// Whether it may not be emptied.
    pub required: bool,
}

/// `GET` and `POST /conta/dados`: the patron's details and what they asked to change.
#[derive(Template)]
#[template(path = "opac_details.html")]
pub struct OpacDetails<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The fields, as on the record or as typed.
    pub inputs: Vec<DetailInput>,
    /// The request that waits: each field's label key and the text asked, empty to clear.
    pub waiting: Vec<(&'static str, String)>,
    /// What the last form did, or why it was refused.
    pub notice: Option<Notice>,
}

/// A request in the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailRequestView {
    /// The patron.
    pub id: i64,
    /// Their name.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// The day they asked, as shown.
    pub asked: String,
    /// Each field's label key, its text on the record and the text asked.
    pub lines: Vec<(&'static str, String, String)>,
}

/// `GET /equipe/leitores/alteracoes`: the requests that wait, oldest first.
#[derive(Template)]
#[template(path = "staff_detail_requests.html")]
pub struct StaffDetailRequests<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The requests.
    pub requests: Vec<DetailRequestView>,
    /// What the last answer did.
    pub notices: Vec<Notice>,
}
