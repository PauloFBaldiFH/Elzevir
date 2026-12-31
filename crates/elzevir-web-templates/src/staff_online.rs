// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library subscribes to and does not keep: its home, its lists, and its forms
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5).

use askama::Template;

use crate::{I18n, Notice};

/// One value a field may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineOption {
    /// What is sent.
    pub value: String,
    /// What is read.
    pub label: String,
}

/// How a field is filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnlineInput {
    /// One line of text, of at most so many characters.
    Line(usize),
    /// Some lines of text, of at most so many characters.
    Text(usize),
    /// An address on the web, of at most so many characters.
    Address(usize),
    /// A day.
    Day,
    /// A whole number, up to this one.
    Number(u32),
    /// One of these.
    Choice(Vec<OnlineOption>),
    /// Yes or no.
    Tick,
}

/// A field of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineField {
    /// The name it is sent by, which is also its id.
    pub name: String,
    /// Its label.
    pub label: String,
    /// What it holds; for a tick, empty when it is not ticked.
    pub value: String,
    /// How it is filled in.
    pub input: OnlineInput,
    /// What helps to fill it in.
    pub hint: Option<String>,
    /// Whether it must be filled in.
    pub is_required: bool,
    /// Whether the focus starts on it.
    pub has_focus: bool,
}

impl OnlineField {
    /// What it holds, in words, for who only reads.
    fn said(&self) -> &str {
        match &self.input {
            OnlineInput::Choice(options) => options
                .iter()
                .find(|option| option.value == self.value)
                .map_or("", |option| option.label.as_str()),
            _ => &self.value,
        }
    }
}

/// A button that asks for the form again with one more line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineMore {
    /// What is sent.
    pub value: String,
    /// Its label.
    pub label: String,
}

/// A part of a form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnlineSection {
    /// Its title.
    pub title: String,
    /// What helps to fill it in.
    pub hint: Option<String>,
    /// Fields of the part itself.
    pub fields: Vec<OnlineField>,
    /// Its lines, each with its name and its fields.
    pub lines: Vec<(String, Vec<OnlineField>)>,
    /// Asks for one more line.
    pub more: Option<OnlineMore>,
}

/// Something a page says and does not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineSaid {
    /// Its page.
    pub href: Option<String>,
    /// What it is.
    pub text: String,
}

/// An agreement, a platform, or a package; or the form of a new one.
#[derive(Template)]
#[template(path = "staff_online_form.html")]
pub struct OnlineFormPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The way back.
    pub back: OnlineSaid,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The title.
    pub title: String,
    /// Whether it is kept already.
    pub is_kept: bool,
    /// The version read.
    pub row_version: i64,
    /// What it warns of.
    pub warnings: Vec<String>,
    /// The parts of the form.
    pub sections: Vec<OnlineSection>,
    /// The title of what the page says after the form, and what it says.
    pub said: Vec<(String, Vec<OnlineSaid>)>,
    /// What helps to delete; `None` for who may not change it.
    pub delete_hint: Option<String>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// A line of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The other columns.
    pub cells: Vec<String>,
}

/// A list of agreements, platforms, or packages.
#[derive(Template)]
#[template(path = "staff_online_list.html")]
pub struct OnlineListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The address of the list.
    pub url: &'static str,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The title.
    pub title: String,
    /// What the list is.
    pub hint: String,
    /// The words asked for.
    pub asked: String,
    /// The filters.
    pub filters: Vec<OnlineField>,
    /// The way to a new one, for who may make it.
    pub new: Option<OnlineSaid>,
    /// How many there are.
    pub total: String,
    /// The order they are in.
    pub order: String,
    /// The headings of the columns.
    pub columns: Vec<String>,
    /// Those of the page.
    pub rows: Vec<OnlineRow>,
    /// What to say when there is none.
    pub none: String,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// The home of the online collection.
#[derive(Template)]
#[template(path = "staff_online_home.html")]
pub struct OnlineHomePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the agreements warn of; `None` for who may not see them.
    pub warned: Option<Vec<OnlineRow>>,
    /// The ways to the lists, with how many there are.
    pub ways: Vec<OnlineSaid>,
}
