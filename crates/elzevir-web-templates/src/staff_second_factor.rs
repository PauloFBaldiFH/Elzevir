// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the second factor of the staff
//! (docs/specs/operations/second-factor.md).

use askama::Template;

use crate::I18n;

/// A key, as the phone reads it and as a person types it.
pub struct KeyShown {
    /// Modules on each side of the square, with its border.
    pub side: u32,
    /// The dark modules, as the path of an SVG.
    pub path: String,
    /// The key in letters.
    pub letters: String,
}

/// The code asked between the first proof and the session.
#[derive(Template)]
#[template(path = "staff_code.html")]
pub struct CodeAtTheDoor<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of this step.
    pub csrf: &'a str,
    /// Where the code is sent.
    pub page: &'static str,
    /// Where the sign-in begins again.
    pub again: &'static str,
    /// The login that proved who it is.
    pub login: &'a str,
    /// The key to turn it on with, when it is required and there is none.
    pub key: Option<KeyShown>,
    /// Why the last code opened nothing.
    pub refused: Option<String>,
}

/// The recovery codes of who turned it on to enter.
#[derive(Template)]
#[template(path = "staff_code_made.html")]
pub struct CodesAtTheDoor<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The codes, told once.
    pub codes: Vec<String>,
    /// The first page of the session.
    pub next: &'a str,
}

/// The key that waits for its first code, under one's own sign-in.
#[derive(Template)]
#[template(path = "staff_new_key.html")]
pub struct NewKeyPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the code is sent.
    pub page: &'static str,
    /// The page of one's own sign-in.
    pub back: &'static str,
    /// The key.
    pub key: KeyShown,
    /// Why the last code turned nothing on.
    pub refused: Option<String>,
}

/// The part of the page of one's own sign-in about the second factor.
pub struct OwnCode {
    /// Where a change is sent.
    pub page: &'static str,
    /// Whether the account cannot be without it.
    pub required: bool,
    /// Since when it is on, in words; `None` while it is off.
    pub since: Option<String>,
    /// How many recovery codes are left, in words.
    pub left: Option<String>,
    /// Whether they are few.
    pub few: bool,
    /// Whether turning it on asks for the password.
    pub by_password: bool,
    /// The recovery codes just made, told once.
    pub codes: Vec<String>,
}

/// The part of the page of a staff account about its second factor.
pub struct AccountCode {
    /// Whether it is on, and since when, in words.
    pub now: String,
    /// How many recovery codes are left, in words; `None` while it is off.
    pub left: Option<String>,
    /// Whether the account is of who sees the page.
    pub own: bool,
}
