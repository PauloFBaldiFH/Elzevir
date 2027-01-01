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
    /// Its label.
    pub label: String,
    /// The library's help under it.
    pub help: Option<String>,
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
    /// The request that waits: each field's label and the text asked, empty to clear.
    pub waiting: Vec<(String, String)>,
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

/// A registration made on the OPAC, in the staff list (item 40a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationView {
    /// The patron.
    pub id: i64,
    /// Where the operator opens the patron.
    pub url: String,
    /// Their name.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// The branch they chose.
    pub branch: String,
    /// The day they registered, as shown.
    pub enrolled: String,
}

/// The registrations that wait, one page of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationsView {
    /// How many there are, in words.
    pub summary: String,
    /// The page shown, from 1.
    pub page: usize,
    /// The page's registrations.
    pub rows: Vec<RegistrationView>,
    /// The categories the staff may choose, without the one new patrons wait in.
    pub categories: Vec<(i64, String)>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
}

/// A request to erase the patron's data in the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErasureRequestView {
    /// The patron.
    pub id: i64,
    /// Their name.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// The day they asked, as shown.
    pub asked: String,
    /// Open loans; none may be left.
    pub loans: u64,
    /// Active holds; none may be left.
    pub holds: u64,
    /// The balance that stays on the account, when they owe.
    pub owed: Option<String>,
    /// Whom the patron answers for, which anonymizing undoes.
    pub guarantees: Option<String>,
}

/// `GET /equipe/leitores/alteracoes`: what patrons sent and that waits for the staff.
#[derive(Template)]
#[template(path = "staff_detail_requests.html")]
pub struct StaffDetailRequests<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The registrations made on the OPAC; `None` while the library does not take them.
    pub registrations: Option<RegistrationsView>,
    /// The requests to erase data, oldest first; `None` for who does not answer them.
    pub erasures: Option<Vec<ErasureRequestView>>,
    /// The requests to change details; `None` for who does not answer them.
    pub requests: Option<Vec<DetailRequestView>>,
    /// What the last answer did.
    pub notices: Vec<Notice>,
}
