// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves, at the desk and on the OPAC
//! (docs/specs/circulation/article-copies.md).

use askama::Template;

use crate::{I18n, IllChoice, IllComment, IllFact, IllTab, IllTerms, Notice};

/// On paper or as a file, to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyWay {
    /// What the form sends.
    pub value: &'static str,
    /// Its name.
    pub label: String,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// The fields of a copy. Each text has whether the library asks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyFields {
    /// The Items to choose from.
    pub items: Vec<IllChoice>,
    /// Whether one has to be chosen.
    pub item_needed: bool,
    /// How the library makes it.
    pub formats: Vec<CopyWay>,
    /// The title of the article.
    pub title: (String, bool),
    /// Its author.
    pub author: (String, bool),
    /// The volume.
    pub volume: (String, bool),
    /// The number of the issue.
    pub issue: (String, bool),
    /// The date of the issue.
    pub date: (String, bool),
    /// The pages.
    pub pages: (String, bool),
    /// The chapters.
    pub chapters: (String, bool),
    /// Whether the table of contents is enough.
    pub contents_only: bool,
    /// The note.
    pub note: String,
    /// What the form said it costs, in cents; empty for nothing.
    pub fee: String,
}

/// The form at the desk: a new copy, or the correction of one.
#[derive(Template)]
#[template(path = "staff_copy_form.html")]
pub struct CopyFormPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the form is sent.
    pub url: String,
    /// The page before.
    pub back: String,
    /// What the form does.
    pub heading: String,
    /// Why it was not saved.
    pub notice: Option<Notice>,
    /// The version that was read; zero for a new one.
    pub row_version: i64,
    /// The record it is in.
    pub instance: Option<i64>,
    /// The card of the patron.
    pub card: String,
    /// The title of the record.
    pub record: Option<String>,
    /// What it costs.
    pub fee: Option<String>,
    /// That one more is over the limit.
    pub over: Option<String>,
    /// Whether sending it confirms what the page said.
    pub confirms: bool,
    /// The terms the patron accepts.
    pub terms: Option<IllTerms>,
    /// The fields; `None` while the record or the patron is not known.
    pub fields: Option<CopyFields>,
    /// Where it is picked up.
    pub branches: Vec<IllChoice>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// A copy in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyLine {
    /// Its page.
    pub href: String,
    /// The title of the article.
    pub title: String,
    /// Its author.
    pub author: String,
    /// The title of the record it is in.
    pub record: String,
    /// The call number of the Item chosen.
    pub shelf: String,
    /// Its number, and how it is made.
    pub about: String,
    /// Who asked.
    pub asker: String,
    /// Where it is picked up.
    pub branch: String,
    /// The day it was asked.
    pub asked_on: String,
    /// Where it is.
    pub state: String,
}

/// The queue.
#[derive(Template)]
#[template(path = "staff_copies.html")]
pub struct ArticleCopiesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The parts of the queue.
    pub tabs: Vec<IllTab>,
    /// What the address calls the part shown.
    pub step: &'a str,
    /// The words searched.
    pub asked: String,
    /// Whether the list is narrowed.
    pub filtered: bool,
    /// The branches to choose from.
    pub branches: Vec<IllChoice>,
    /// How many there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<CopyLine>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// What a step asks the person for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyAsks {
    /// Nothing.
    Nothing,
    /// Why.
    Reason,
    /// Where the files are.
    Files,
}

/// A step that fits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyDoes {
    /// What the form sends.
    pub act: &'static str,
    /// The text of its button.
    pub label: String,
    /// What it asks for.
    pub asks: CopyAsks,
    /// Whether it leads to the copy.
    pub forward: bool,
}

/// The page of a copy.
#[derive(Template)]
#[template(path = "staff_copy.html")]
pub struct CopyDeskPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The title of the article.
    pub title: String,
    /// Its number, and how it is made.
    pub about: String,
    /// Where it is.
    pub state: String,
    /// What was just done, or why not.
    pub notices: Vec<Notice>,
    /// Where it is corrected, while it is open.
    pub change: Option<String>,
    /// The version that was read.
    pub row_version: i64,
    /// Whether nobody is there to give it to.
    pub forgotten: bool,
    /// Why the patron gets no message.
    pub unreached: Option<String>,
    /// The steps that fit.
    pub steps: Vec<CopyDoes>,
    /// What the field of the files takes.
    pub files_hint: String,
    /// What was typed for a step that somebody took meanwhile, and no form here asks for.
    pub unsent: String,
    /// The reason that was typed.
    pub reason: String,
    /// The addresses that were typed.
    pub files: String,
    /// What is known of it.
    pub facts: Vec<IllFact>,
    /// Where its files are.
    pub made: Vec<String>,
    /// What was charged, a line each.
    pub charges: Vec<String>,
    /// What the patron told the library.
    pub patron_note: String,
    /// When the terms were accepted, and what they said.
    pub terms: Option<(String, String)>,
    /// The note of the staff.
    pub note: String,
    /// The comments.
    pub comments: Vec<IllComment>,
    /// The comment that was typed.
    pub typed_comment: String,
}

/// The slip of a copy.
#[derive(Template)]
#[template(path = "staff_copy_slip.html")]
pub struct CopySlip<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page of the copy.
    pub back: String,
    /// Its number, and how it is made.
    pub about: String,
    /// The title of the article.
    pub title: String,
    /// Its author.
    pub author: String,
    /// Who asked.
    pub asker: String,
    /// What is known of it: what each is, and what it says.
    pub facts: Vec<(String, String)>,
    /// When it was printed.
    pub printed: String,
}

/// A copy of who is signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacCopyRow {
    /// Its number.
    pub id: i64,
    /// The title of the article.
    pub title: String,
    /// Its author.
    pub author: String,
    /// How it is made, and when it was asked.
    pub about: String,
    /// What is said of it, a line each.
    pub lines: Vec<String>,
    /// Where its files are.
    pub files: Vec<String>,
    /// Where it is.
    pub status: String,
    /// The class of its chip.
    pub status_class: &'static str,
    /// Whether it can be given up.
    pub open: bool,
}

/// The copies of who is signed in.
#[derive(Template)]
#[template(path = "opac_copies.html")]
pub struct OpacCopies<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub url: &'a str,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The copies.
    pub rows: Vec<OpacCopyRow>,
}

/// The form of a new copy on the OPAC.
#[derive(Template)]
#[template(path = "opac_copy_form.html")]
pub struct OpacCopyForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub url: &'a str,
    /// Why it was not sent.
    pub notice: Option<Notice>,
    /// Whether nothing may be asked, so that there is no form.
    pub barred: bool,
    /// The record it is in.
    pub instance: i64,
    /// The title of the record.
    pub record: String,
    /// What it costs.
    pub fee: String,
    /// Whether sending it confirms what the page said.
    pub confirms: bool,
    /// The terms they accept.
    pub terms: Option<IllTerms>,
    /// The fields.
    pub fields: CopyFields,
    /// Where it is picked up.
    pub branches: Vec<IllChoice>,
    /// Whether the form holds what was typed and not sent.
    pub warns: bool,
}
