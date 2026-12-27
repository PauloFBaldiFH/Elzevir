// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons ask of other libraries on the OPAC
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use askama::Template;

use crate::{I18n, IllChoice, IllTerms, IllTyped, Notice};

/// A request, as who asked sees it (item 53).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacIllRow {
    /// Its number.
    pub id: i64,
    /// The title asked for.
    pub title: String,
    /// The author.
    pub author: String,
    /// Loan or copy, and the day.
    pub about: String,
    /// What else there is to say, a line each.
    pub lines: Vec<String>,
    /// Where it is, in words.
    pub status: String,
    /// The class of the chip.
    pub status_class: &'static str,
    /// What they told the library.
    pub note: String,
    /// Whether they may change that.
    pub says: bool,
    /// Whether the form of the note is open, after it was refused.
    pub open: bool,
    /// Whether they may still give it up.
    pub gives_up: bool,
}

/// The requests of who is signed in.
#[derive(Template)]
#[template(path = "opac_ill_list.html")]
pub struct OpacIllList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub url: &'a str,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Why they do not ask on their own.
    pub bar: Option<String>,
    /// Whether they do.
    pub may_ask: bool,
    /// The requests.
    pub rows: Vec<OpacIllRow>,
}

/// Something that may make the request needless (item 50).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacIllFound {
    /// What it is.
    pub text: String,
    /// Its title.
    pub title: String,
    /// Where it is.
    pub url: String,
}

/// The form of a new request.
#[derive(Template)]
#[template(path = "opac_ill_form.html")]
pub struct OpacIllForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub url: &'a str,
    /// Why it was not sent.
    pub notice: Option<Notice>,
    /// Whether they do not ask on their own, so that there is no form.
    pub barred: bool,
    /// That one more is over a limit.
    pub over: Option<String>,
    /// What may make it needless; sending again confirms.
    pub found: Vec<OpacIllFound>,
    /// Whether they were already told of that, and send it all the same.
    pub confirmed: bool,
    /// The terms they accept.
    pub terms: Option<IllTerms>,
    /// The form.
    pub typed: IllTyped,
    /// Where it is picked up.
    pub branches: Vec<IllChoice>,
    /// Whether the form holds what was typed and not sent.
    pub warns: bool,
}
