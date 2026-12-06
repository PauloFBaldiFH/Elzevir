// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the library's appearance (docs/specs/interface/appearance.md,
//! item 6).

use askama::Template;

use crate::{ContentChoice, I18n};

/// `GET /equipe/admin/aparencia`: the name, the accent and the logo.
#[derive(Template)]
#[template(path = "staff_appearance.html")]
pub struct StaffAppearance<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The name as typed or stored.
    pub name: String,
    /// The accents, with the chosen one selected; the value is the accent's name.
    pub accents: Vec<ContentChoice>,
    /// The chosen accent's name, for the preview.
    pub accent: String,
    /// The current logo's address, if any.
    pub logo: Option<String>,
    /// The version the form edits.
    pub row_version: i64,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}
