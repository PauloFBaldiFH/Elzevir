// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices screen (docs/specs/circulation/notices.md, items 28 to 30).

use askama::Template;

use crate::{Choice, I18n};

/// The overdue notice rules, the one open, and the categories' message preferences.
#[derive(Template)]
#[template(path = "staff_notice_rules.html")]
pub struct StaffNoticeRules<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Every overdue notice rule, "any branch" first.
    pub rules: Vec<NoticeRuleLine>,
    /// Branches to choose from, `0` for "any" first.
    pub branches: Vec<Choice>,
    /// Patron categories to choose from.
    pub categories: Vec<Choice>,
    /// The three levels of the open rule.
    pub levels: Vec<NoticeLevelRow>,
    /// Each patron category's name and the message preferences its new patrons start from.
    pub due: Vec<(String, crate::DueNoticesForm)>,
    /// The text of each notice.
    pub texts: Vec<NoticeTextForm>,
    /// Whether the library has a channel to the phone: the short texts and the test message
    /// show only then (docs/specs/circulation/message-preferences.md, items 23 and 24).
    pub phone: bool,
    /// What became of the test message just sent, as the screen says it.
    pub tested: Option<String>,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One overdue notice rule of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeRuleLine {
    /// Where it opens.
    pub url: String,
    /// Branch name, or "any".
    pub branch: String,
    /// Patron category name.
    pub category: String,
    /// Each level in words.
    pub levels: Vec<String>,
    /// Whether it is the rule open below.
    pub current: bool,
}

/// One level of the open rule, as stored or typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeLevelRow {
    /// 1 to 3.
    pub number: u8,
    /// Days overdue, empty for no level.
    pub delay: String,
    /// Sent by e-mail.
    pub email: bool,
    /// Sent on paper.
    pub print: bool,
    /// Restricts the patron.
    pub restrict: bool,
}

/// The text of one notice, as the library wrote it or built in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTextForm {
    /// The notice's name, sent back with the form.
    pub kind: &'static str,
    /// Its heading.
    pub title: String,
    /// The subject.
    pub subject: String,
    /// The body.
    pub body: String,
    /// The placeholders it may use, as shown.
    pub placeholders: String,
    /// Whether it is the library's own text.
    pub own: bool,
    /// Whether the notice goes only once the library has saved its text
    /// (docs/specs/circulation/holds.md, item 24b).
    pub waits: bool,
    /// The short text for the phone (docs/specs/circulation/message-preferences.md,
    /// item 23); none for a notice that never goes to a phone.
    pub short: Option<String>,
    /// Whether the short text is the library's own.
    pub short_own: bool,
}

/// The printed notices pending, ready to print (docs/specs/circulation/notices.md, items 31
/// to 33).
#[derive(Template)]
#[template(path = "staff_print_notices.html")]
pub struct StaffPrintNotices<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The notices, oldest first.
    pub notices: Vec<PrintedNotice>,
    /// How many were just marked as sent, as shown.
    pub marked: Option<String>,
}

/// One notice to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedNotice {
    /// Notice id, sent back when marking.
    pub id: i64,
    /// The patron's name.
    pub name: String,
    /// The patron's postal address.
    pub address: Option<String>,
    /// The subject.
    pub subject: String,
    /// The text, with line breaks.
    pub text: String,
}
