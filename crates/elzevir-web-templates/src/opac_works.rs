// SPDX-License-Identifier: GPL-3.0-or-later
//! The works an author sends to the repository, on the OPAC
//! (docs/specs/repository/academic-output.md, section 5).

use askama::Template;

use crate::{FormOption, I18n, Notice};

/// A work in the list of its author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacWorkRow {
    /// Its page.
    pub href: String,
    /// The title, or that it has none yet.
    pub title: String,
    /// The kind of work.
    pub kind: String,
    /// When it was sent or changed.
    pub when: String,
    /// Where it stands.
    pub status: String,
    /// The class of the chip.
    pub status_class: &'static str,
}

/// The works of who is signed in.
#[derive(Template)]
#[template(path = "opac_works.html")]
pub struct OpacWorks<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The address of the list.
    pub url: &'a str,
    /// What was just done.
    pub notice: Option<Notice>,
    /// Why they do not begin one.
    pub bar: Option<String>,
    /// The works.
    pub rows: Vec<OpacWorkRow>,
}

/// A file of a work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacWorkFile {
    /// Where it is read, and taken off.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Its size.
    pub size: String,
    /// Whether it is the work, and not a supplement.
    pub main: bool,
}

/// What was typed of a work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkTyped {
    /// The kind.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The authors, one on each line.
    pub authors: String,
    /// The advisors, one on each line.
    pub advisors: String,
    /// The degree.
    pub degree: String,
    /// The institution that grants it.
    pub institution: String,
    /// The abstract.
    pub summary: String,
    /// The keywords, one on each line.
    pub keywords: String,
    /// The code of the language.
    pub language: String,
    /// The year.
    pub year: String,
    /// The code of the licence.
    pub licence: String,
    /// The last day of the embargo.
    pub embargo_until: String,
    /// The code of its reason.
    pub embargo_reason: String,
    /// What is written beside it.
    pub embargo_words: String,
}

/// What the library answered about a work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkAnswer {
    /// What it decided.
    pub what: String,
    /// The day.
    pub day: String,
    /// What it said.
    pub words: String,
    /// What it changed before approving, by the name of each field.
    pub changed: Vec<(String, String)>,
    /// The record, once the public sees it.
    pub record: Option<String>,
}

/// The form of a work.
#[derive(Template)]
#[template(path = "opac_work_form.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a part of the form that shows"
)]
pub struct OpacWorkForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub list: &'a str,
    /// Where the form goes.
    pub action: String,
    /// Whether it is kept already, so that it takes files and is thrown away.
    pub begun: bool,
    /// Which change of the work the form was opened from.
    pub version: i64,
    /// Whether the form holds what was typed and not kept.
    pub warns: bool,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The kinds of work.
    pub kinds: Vec<FormOption>,
    /// The languages.
    pub languages: Vec<FormOption>,
    /// The licences.
    pub licences: Vec<FormOption>,
    /// The reasons of an embargo.
    pub reasons: Vec<FormOption>,
    /// How long an embargo may be; `None` when authors do not ask for one.
    pub embargo: Option<String>,
    /// The first day an embargo may end on.
    pub today: String,
    /// What was typed.
    pub typed: WorkTyped,
    /// What the library answered, the last first.
    pub answers: Vec<WorkAnswer>,
    /// Whether the author throws it away, and does not take it back.
    pub discards: bool,
    /// Whether the main file is there.
    pub has_main: bool,
    /// Whether one more supplement fits.
    pub takes_supplements: bool,
    /// The files.
    pub files: Vec<OpacWorkFile>,
    /// The types and the size taken.
    pub file_hint: String,
    /// The end of the name of a main file, or nothing for any.
    pub main_accept: &'static str,
}

/// The page that sends a work.
#[derive(Template)]
#[template(path = "opac_work_send.html")]
pub struct OpacWorkSend<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub list: &'a str,
    /// The form of the work.
    pub back: String,
    /// Why it was not sent.
    pub notice: Option<Notice>,
    /// Why the author does not send now.
    pub bar: Option<String>,
    /// The title.
    pub title: &'a str,
    /// Which change of the work is on the page.
    pub version: i64,
    /// What is still missing, a line each.
    pub missing: Vec<String>,
    /// The files that go.
    pub files: Vec<OpacWorkFile>,
    /// The declaration to accept.
    pub declaration: &'a str,
}

/// A work that was sent.
#[derive(Template)]
#[template(path = "opac_work.html")]
pub struct OpacWork<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub list: &'a str,
    /// The address of the work.
    pub action: String,
    /// Why something was not done.
    pub notice: Option<Notice>,
    /// The title.
    pub title: &'a str,
    /// Where it stands.
    pub status: String,
    /// The class of the chip.
    pub status_class: &'static str,
    /// What was written, by the name of each field.
    pub lines: Vec<(String, String)>,
    /// The abstract.
    pub summary: &'a str,
    /// The files.
    pub files: Vec<OpacWorkFile>,
    /// What the library answered, the last first.
    pub answers: Vec<WorkAnswer>,
    /// The declaration as it was accepted.
    pub declaration: Option<&'a str>,
    /// Whether the author may take it back.
    pub withdraws: bool,
}

/// A work in the worklist of who decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedWorkRow {
    /// Its page.
    pub href: String,
    /// The title.
    pub title: String,
    /// The first author, and how many more.
    pub authors: String,
    /// The kind.
    pub kind: String,
    /// The day it was sent.
    pub sent: String,
    /// The last day of the embargo asked for.
    pub embargo: String,
    /// Where it stands.
    pub status: String,
}

/// The works that wait for the library.
#[derive(Template)]
#[template(path = "staff_received_works.html")]
pub struct ReceivedWorksPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The address of the list.
    pub url: &'a str,
    /// What was just done.
    pub notice: Option<Notice>,
    /// Whether the decided ones show too.
    pub all: bool,
    /// How many there are.
    pub total: String,
    /// The works of the page.
    pub rows: Vec<ReceivedWorkRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A record of the catalog like the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlikeRecord {
    /// Its number.
    pub id: i64,
    /// Its page.
    pub href: String,
    /// What it is called.
    pub name: String,
}

/// A work that was sent, for who decides about it.
#[derive(Template)]
#[template(path = "staff_received_work.html")]
pub struct ReceivedWorkPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The worklist.
    pub list: &'a str,
    /// The address of the work.
    pub url: String,
    /// Why nothing was decided.
    pub notice: Option<Notice>,
    /// The title as it was sent.
    pub title: &'a str,
    /// Where it stands.
    pub status: String,
    /// Who sent it, with the address of their record for who may open it.
    pub sender: String,
    /// The address of their record.
    pub sender_href: Option<String>,
    /// When it was sent, and what was declared.
    pub sent: String,
    /// The declaration.
    pub declaration: String,
    /// The files.
    pub files: Vec<OpacWorkFile>,
    /// What was decided so far.
    pub answers: Vec<WorkAnswer>,
    /// The records like it.
    pub alike: Vec<AlikeRecord>,
    /// Whether it waits for a decision that this account may take.
    pub decides: bool,
    /// Why this account does not decide about it.
    pub bar: Option<String>,
    /// Which change of the work is on the page.
    pub version: i64,
    /// Whether the form holds what was typed and not kept.
    pub warns: bool,
    /// The kinds of work.
    pub kinds: Vec<FormOption>,
    /// The languages.
    pub languages: Vec<FormOption>,
    /// The licences.
    pub licences: Vec<FormOption>,
    /// The reasons of an embargo.
    pub reasons: Vec<FormOption>,
    /// What the embargo does.
    pub embargo: Option<String>,
    /// The first day an embargo may end on.
    pub today: String,
    /// The fields.
    pub typed: WorkTyped,
    /// The number of the record it goes to, as typed.
    pub record: String,
    /// Whether the record shows during the embargo.
    pub shows_record: bool,
    /// What is said to the author, as typed.
    pub words: String,
}
