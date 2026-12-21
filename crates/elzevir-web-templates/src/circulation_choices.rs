// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the institution's policy choices
//! (docs/specs/operations/policy-choices.md, items 17 to 21).

use askama::Template;

use crate::I18n;

/// `GET /equipe/admin/escolhas`: each choice of the registry, by group, with its value in
/// force, where that value comes from, what changing it would touch, and its last change.
#[derive(Template)]
#[template(path = "staff_circulation_choices.html")]
pub struct StaffCirculationChoices<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The version of the row the forms edit.
    pub row_version: i64,
    /// The groups, in registry order.
    pub groups: Vec<ChoiceGroupShown>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One group of choices on the page.
pub struct ChoiceGroupShown {
    /// The group's name.
    pub name: String,
    /// Its choices, in registry order.
    pub choices: Vec<ChoiceShown>,
}

/// One choice on the page.
pub struct ChoiceShown {
    /// The stable key the forms send.
    pub key: &'static str,
    /// An id for the page's anchors, the key with dots as dashes.
    pub anchor: String,
    /// The question the choice answers.
    pub question: String,
    /// Whether the value in force is yes.
    pub yes: bool,
    /// The value in force and where it comes from, as read.
    pub source: String,
    /// The Koha preferences it comes from.
    pub origin: String,
    /// Where it decides and when a saved value takes effect.
    pub applies: String,
    /// What saving the other value would touch now, when the choice previews.
    pub preview: Option<String>,
    /// Whether the library saved a value, which "Use the default" empties.
    pub saved: bool,
    /// The last change, as read.
    pub last: Option<String>,
    /// The form that undoes the last change: its action and value.
    pub undo: Option<(&'static str, &'static str)>,
}
