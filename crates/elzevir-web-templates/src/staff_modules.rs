// SPDX-License-Identifier: GPL-3.0-or-later
//! The modules the library switches on and off, under Administration
//! (docs/specs/operations/modules.md, items 21 to 26).

use askama::Template;

use crate::I18n;

/// What switching a module would change, and the button that does it.
pub struct ModuleSwitchForm {
    /// The heading.
    pub heading: String,
    /// What leaves or comes back, a sentence each.
    pub lines: Vec<String>,
    /// Whether the button switches it on.
    pub on: bool,
    /// The version read; 0 while the library never chose.
    pub row_version: i64,
    /// The page where what stops it is settled, with the words of the link.
    pub way: Option<(&'static str, String)>,
    /// The button.
    pub button: String,
}

/// A module of the list.
pub struct ModuleView {
    /// Its stable key.
    pub key: &'static str,
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Whether it is on.
    pub on: bool,
    /// Whether the library ever switched it.
    pub chosen: bool,
    /// The preview, when it was asked for.
    pub form: Option<ModuleSwitchForm>,
}

/// `GET /equipe/admin/modulos`.
#[derive(Template)]
#[template(path = "staff_modules.html")]
pub struct ModulesPage<'a> {
    /// The interface language.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// Every module.
    pub modules: Vec<ModuleView>,
    /// What the last change did.
    pub notice: Option<String>,
    /// Why the change was refused.
    pub refused: Option<String>,
}
