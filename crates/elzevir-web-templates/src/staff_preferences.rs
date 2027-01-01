// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where a staff account chooses how it likes its interface
//! (docs/specs/interface/account-preferences.md).

use askama::Template;

use crate::{I18n, PinGroup};

/// `/equipe/preferencias`: the first screen, the lines of tables, the opening view,
/// the language and the sounds.
#[derive(Template)]
#[template(path = "staff_preferences.html")]
pub struct StaffPreferences<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token.
    pub csrf: &'a str,
    /// The revision the form is drawn from.
    pub revision: i64,
    /// What was just done.
    pub notice: Option<String>,
    /// Why the preferences were not saved.
    pub refused: Option<String>,
    /// Whether the account has its links to the institution's sign-in to look after
    /// (docs/specs/operations/institutional-login.md, item 17).
    pub own_sign_in: bool,
    /// Route and name of the stored first screen, when the account may not open it now.
    pub kept_first: Option<(String, String)>,
    /// The route of the first screen; empty for the home.
    pub first_screen: String,
    /// The screens this account may choose, by hub.
    pub groups: Vec<PinGroup>,
    /// The stored name of the space between lines; empty for the standard.
    pub density: &'static str,
    /// The stored name of the opening view; empty for each screen's own.
    pub opening_view: &'static str,
    /// Tag and own name of each language, and whether the account chose it.
    pub languages: Vec<(&'static str, &'static str, bool)>,
    /// The library's language, in itself.
    pub library_language: &'static str,
    /// The stored name of what the desk says by sound; empty for the library's choice.
    pub sound: &'static str,
    /// Number and name of each weekday, and whether the account starts its weeks on it.
    pub weekdays: Vec<(&'static str, String, bool)>,
    /// The day the library's weeks start on, by name.
    pub library_weekday: String,
    /// Whether the account sees in the catalog only the Items of its branch; `None` for the
    /// library's choice.
    pub own_items: Option<bool>,
    /// Whether the library's accounts start so.
    pub library_own_items: bool,
    /// Whether the library's accounts start with the sounds.
    pub library_sounds: bool,
}
