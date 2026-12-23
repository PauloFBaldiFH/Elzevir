// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the default values of a new record
//! (docs/specs/catalog/record-creation.md, item 45).

use askama::Template;

use crate::I18n;

/// One field a set fills.
pub struct DefaultsLine {
    /// The field, by its name in the form.
    pub label: String,
    /// Its value, in words.
    pub value: String,
}

/// The set of one content type.
pub struct DefaultsSet {
    /// The content type's code.
    pub content: String,
    /// Its name.
    pub name: String,
    /// The version shown, for the removal.
    pub row_version: i64,
    /// What it fills in the Work and in the Instance.
    pub parts: Vec<DefaultsPart>,
}

/// What a set fills in one block.
pub struct DefaultsPart {
    /// Message key of the block's name.
    pub heading_key: &'static str,
    /// The fields.
    pub lines: Vec<DefaultsLine>,
}

/// `GET /equipe/admin/valores-padrao`.
#[derive(Template)]
#[template(path = "staff_record_defaults.html")]
pub struct RecordDefaultsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The sets, by content type.
    pub sets: Vec<DefaultsSet>,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

impl RecordDefaultsPage<'_> {
    /// The removal's name for a screen reader, which says of which content type.
    fn remove_label(&self, set: &DefaultsSet) -> String {
        self.t.get_with("defaults-remove-of", "content", &set.name)
    }
}
