// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the library's profile (docs/specs/operations/library-profiles.md).

use askama::Template;

use crate::I18n;

/// A profile the page offers.
#[derive(Debug, Clone)]
pub struct ProfileOffer {
    /// Its stable key.
    pub key: &'static str,
    /// Its name.
    pub name: String,
    /// What kind of library it is for.
    pub about: String,
    /// Whether it is of a kind of library, which has staff profiles and categories too.
    pub kind: bool,
}

/// One answer of the profile beside what the library has.
#[derive(Debug, Clone)]
pub struct ProfileAnswerRow {
    /// The name the form sends back.
    pub key: String,
    /// The question.
    pub what: String,
    /// What answers now, with where it comes from.
    pub now: String,
    /// The answer of the profile.
    pub then: String,
    /// Whether the box is marked.
    pub marked: bool,
    /// The permission the person lacks to change it, instead of the box.
    pub lacks: Option<String>,
    /// What the person should know of it, such as that the library already decided it.
    pub note: Option<String>,
}

/// The answers of a profile under one heading.
#[derive(Debug, Clone)]
pub struct ProfileAnswerGroup {
    /// The heading.
    pub heading: String,
    /// The answers that differ.
    pub rows: Vec<ProfileAnswerRow>,
}

/// What applying a profile changes, before it happens.
#[derive(Debug, Clone)]
pub struct ProfilePreview {
    /// The profile.
    pub offer: ProfileOffer,
    /// The count of what changes.
    pub summary: String,
    /// The answers that differ.
    pub groups: Vec<ProfileAnswerGroup>,
    /// The questions the library already answers as the profile does.
    pub same: Vec<String>,
    /// What the page read, which the form sends back.
    pub read: String,
    /// The file of another library, which the form sends back; empty without one.
    pub file: String,
    /// The names in the file this program does not take.
    pub unknown: Vec<String>,
    /// What happens to the fines still owed, for a library without fines.
    pub fines: Option<String>,
}

/// What undoing the last application does, before it happens.
#[derive(Debug, Clone)]
pub struct ProfileUndo {
    /// The application.
    pub id: i64,
    /// The heading.
    pub heading: String,
    /// Each answer that goes back, with what it is and what it becomes.
    pub back: Vec<(String, String, String)>,
    /// The questions changed since, which stay.
    pub left: Vec<String>,
}

/// `GET /equipe/admin/perfil-da-biblioteca`.
#[derive(Template)]
#[template(path = "staff_library_profile.html")]
pub struct LibraryProfilePage<'a> {
    /// The interface language.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// The profile the library follows and what it changed since; `None` without one.
    pub current: Option<String>,
    /// The application the page offers to undo.
    pub undoable: Option<i64>,
    /// Every profile.
    pub offers: Vec<ProfileOffer>,
    /// Whether the person creates the staff profiles or the patron categories of one.
    pub people: bool,
    /// What the file of this library's choices leaves out.
    pub left_out: Option<String>,
    /// The profile being looked at.
    pub preview: Option<ProfilePreview>,
    /// The undoing being looked at.
    pub undo: Option<ProfileUndo>,
    /// The reason typed, shown again after a refusal.
    pub reason: String,
    /// What was just done.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}
