// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff profiles and patron categories a kind of library may create
//! (docs/specs/operations/library-profiles.md, items 22 to 28).

use askama::Template;

use crate::I18n;

/// A staff profile or a patron category the page offers to create.
#[derive(Debug, Clone)]
pub struct StarterRow {
    /// The name the form sends back.
    pub key: String,
    /// Its id in the page.
    pub id: String,
    /// Its name, which the new record gets.
    pub name: String,
    /// Whom it is for, or what the category says.
    pub about: String,
    /// The permissions a staff profile brings.
    pub brings: Vec<String>,
    /// The ones among them to give knowingly.
    pub risk: Option<String>,
    /// Whether the library already has one with the name.
    pub there: bool,
    /// Whether the box is marked.
    pub marked: bool,
    /// The permission the person lacks to create it.
    pub lacks: Option<String>,
}

/// Rows under one heading.
#[derive(Debug, Clone)]
pub struct StarterGroup {
    /// The heading.
    pub heading: String,
    /// The rows.
    pub rows: Vec<StarterRow>,
}

/// `GET /equipe/admin/perfil-da-biblioteca/cadastros`.
#[derive(Template)]
#[template(path = "staff_library_people.html")]
pub struct LibraryPeoplePage<'a> {
    /// The interface language.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The stable key of the kind of library.
    pub profile: &'static str,
    /// Its name.
    pub name: String,
    /// The other kinds, by key and name.
    pub others: Vec<(&'static str, String)>,
    /// What it offers.
    pub groups: Vec<StarterGroup>,
    /// Whether the person opens the page of the library's profile.
    pub policy: bool,
    /// Whether the person opens the staff profiles.
    pub staff: bool,
    /// Whether the person opens the patron categories.
    pub patrons: bool,
    /// What was just done.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}
