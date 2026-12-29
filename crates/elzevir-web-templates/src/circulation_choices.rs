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
    /// The groups, in registry order.
    pub groups: Vec<ChoiceGroupShown>,
    /// Whether the account keeps the reasons for a desk exception, which the page links.
    pub reasons_link: bool,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One group of choices on the page.
pub struct ChoiceGroupShown {
    /// The group's name.
    pub name: String,
    /// What the server's file says for the group and the library has not saved.
    pub file: Option<FileValues>,
    /// Its choices, in registry order.
    pub choices: Vec<ChoiceShown>,
}

/// The button that brings what the server's file says for a group (item 30).
pub struct FileValues {
    /// The group's name in the registry, which the button posts.
    pub group: &'static str,
    /// The version of the row that keeps the group's choices.
    pub row_version: i64,
    /// What the button does, with the choices and the file's values.
    pub hint: String,
}

/// One choice on the page.
pub struct ChoiceShown {
    /// The stable key the forms send.
    pub key: &'static str,
    /// The version of the row that keeps the choice.
    pub row_version: i64,
    /// An id for the page's anchors, the key with dots as dashes.
    pub anchor: String,
    /// The question the choice answers.
    pub question: String,
    /// How the value is given: `yes_no`, `money` (an amount or no limit), `list` (one of
    /// the options), `number` (a whole number typed) or `set` (any of the options checked,
    /// none included).
    pub field: &'static str,
    /// For a text, the name of its field and what is typed in it.
    pub reads: Option<(String, String)>,
    /// The values of a list or set choice, by name with their label; empty for another
    /// type.
    pub options: Vec<(&'static str, String)>,
    /// The radio button checked: `yes`, `no`, `no_limit`, `limit` or a value's name.
    pub picked: &'static str,
    /// The values of a set choice checked.
    pub checked: Vec<&'static str>,
    /// The amount or number shown in the field, as typed or as in force.
    pub amount: String,
    /// The largest number the field takes.
    pub most: String,
    /// The reason typed, kept when the page comes back.
    pub reason: String,
    /// Whether a change needs a reason (a money or patron-block choice).
    pub needs_reason: bool,
    /// The value in force and where it comes from, as read.
    pub source: String,
    /// The file's value that the saved one hides, as read, when they differ.
    pub hidden: Option<String>,
    /// The Koha preferences it comes from.
    pub origin: String,
    /// Where it decides and when a saved value takes effect.
    pub applies: String,
    /// What saving the other value would touch now, when the choice previews.
    pub preview: Option<String>,
    /// Whether the library saved a value, which "Use the default" empties.
    pub saved: bool,
    /// Why this account cannot change it, as shown; `None` when it can.
    pub locked: Option<String>,
    /// What the server still needs for what is chosen to work, when something is missing.
    pub missing: Option<String>,
    /// The last change, as read.
    pub last: Option<String>,
    /// The value the undo button posts, `action:value`.
    pub undo: Option<String>,
    /// Its exceptions for branches and patron categories, when it may have them.
    pub exceptions: Option<ChoiceExceptionsShown>,
}

/// The exceptions of a choice and the form that saves one (policy-choices.md, item 109).
pub struct ChoiceExceptionsShown {
    /// Which of them wins, as read.
    pub hint: String,
    /// The exceptions saved.
    pub lines: Vec<ChoiceExceptionShown>,
    /// The branches one may be for; empty when the choice has none for branches.
    pub branches: Vec<ExceptionLevelShown>,
    /// The patron categories one may be for; empty when the choice has none for them.
    pub categories: Vec<ExceptionLevelShown>,
    /// The value checked, as [`ChoiceShown::picked`].
    pub picked: &'static str,
    /// The amount shown in the field.
    pub amount: String,
    /// The reason typed, kept when the page comes back.
    pub reason: String,
    /// Whether the form offers a preview.
    pub previews: bool,
    /// What saving the exception typed would touch.
    pub preview: Option<String>,
}

/// An exception saved.
pub struct ChoiceExceptionShown {
    /// The value its button to remove posts.
    pub code: String,
    /// Whom it is for, as read.
    pub level: String,
    /// Its value, as read.
    pub value: String,
}

/// A branch or a patron category the form offers.
pub struct ExceptionLevelShown {
    /// The value it posts.
    pub code: String,
    /// Its name.
    pub name: String,
    /// Whether it is the one chosen.
    pub picked: bool,
}

/// `GET /equipe/admin/escolhas/motivos`: the reasons the desk offers for an exception
/// (docs/specs/circulation/desk-exceptions.md, items 4 to 7).
#[derive(Template)]
#[template(path = "staff_exception_reasons.html")]
pub struct StaffExceptionReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did, or why it was refused.
    pub notices: Vec<crate::Notice>,
    /// Each reason the desk offers, by id and name.
    pub reasons: Vec<(i64, String)>,
    /// How many reasons, as the table's caption says it.
    pub total: String,
}

/// `GET /equipe/admin/escolhas/matriz`: the block matrix of the desk, one row per situation
/// (docs/specs/circulation/desk-exceptions.md, item 19).
#[derive(Template)]
#[template(path = "staff_block_matrix.html")]
pub struct StaffBlockMatrix<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The rows, in the matrix's order.
    pub rows: Vec<MatrixRowShown>,
    /// How many situations, as the table's caption says it.
    pub total: String,
    /// Whether the account may open the staff profiles, where the permission is given.
    pub profiles_link: bool,
    /// Whether the account keeps the reasons for a desk exception, which the page links.
    pub reasons_link: bool,
}

/// One row of the block matrix, as read.
pub struct MatrixRowShown {
    /// The situation.
    pub situation: String,
    /// The answer in force, with its reach for the overdue row.
    pub answer: String,
    /// The answers the library may choose, joined.
    pub offered: String,
    /// The value in force and where it comes from.
    pub source: String,
    /// The address of the choice that holds the answer, on the choices page.
    pub change: String,
}
