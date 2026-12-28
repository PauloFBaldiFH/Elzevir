// SPDX-License-Identifier: GPL-3.0-or-later
//! The systems of the partner libraries, and the page that asks by them
//! (docs/specs/circulation/interlibrary-loan.md, section 15).

use askama::Template;

use crate::{I18n, Notice};

/// A partner library the page asks by its own system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllSystem {
    /// Which one.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether its box is ticked.
    pub ticked: bool,
}

/// The page that asks partner libraries by their own systems.
#[derive(Template)]
#[template(path = "staff_ill_system.html")]
pub struct IllSystemPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The page of the request.
    pub back: String,
    /// What became of the ones asked, or why none was.
    pub notices: Vec<Notice>,
    /// The title asked for.
    pub title: String,
    /// Its number and kind.
    pub about: String,
    /// The version read.
    pub row_version: i64,
    /// What goes, a line for each thing.
    pub goes: Vec<String>,
    /// The partners that can be asked.
    pub partners: Vec<IllSystem>,
    /// Those that cannot, each with why.
    pub left_out: Vec<String>,
    /// The note to them.
    pub note: String,
    /// The most characters it takes.
    pub most_note: usize,
    /// Whether the form holds what was typed and not sent.
    pub warns: bool,
}

/// The page of the system of a partner library.
#[derive(Template)]
#[template(path = "staff_partner_system.html")]
pub struct PartnerSystemPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The page of the partner.
    pub back: String,
    /// What the last operation did.
    pub notice: Option<Notice>,
    /// The name of the partner.
    pub name: String,
    /// The version read.
    pub row_version: i64,
    /// What the form holds.
    pub typed: PartnerSystemTyped,
    /// The lists a symbol may be from.
    pub lists: Vec<&'static str>,
    /// Whether the library has said what the system is.
    pub is_there: bool,
    /// Where its system answers to us, to be given to the partner.
    pub answers_at: String,
    /// What is known of the code: kept, or to be typed.
    pub code: String,
    /// Whether the code must be typed.
    pub needs_code: bool,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// What the form of a partner's system holds. The code is never in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartnerSystemTyped {
    /// The address.
    pub address: String,
    /// The list our symbol is from.
    pub our_list: String,
    /// Our symbol.
    pub ours: String,
    /// The list its symbol is from.
    pub their_list: String,
    /// Its symbol.
    pub theirs: String,
    /// The account.
    pub account: String,
    /// Whether it is on the library's own network.
    pub own_network: bool,
}
