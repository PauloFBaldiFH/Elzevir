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
    /// Branches with categories that receive no overdue notice, with those categories.
    pub gaps: Vec<(&'a str, Vec<&'a str>)>,
    /// Branches to choose from, `0` for "any" first.
    pub branches: Vec<Choice>,
    /// Patron categories to choose from.
    pub categories: Vec<Choice>,
    /// The three levels of the open rule.
    pub levels: Vec<NoticeLevelRow>,
    /// The mark of the open rule as read, which its form sends back.
    pub levels_read: String,
    /// Each patron category's name, the message preferences its new patrons start from and
    /// their mark as read, which the form sends back.
    pub due: Vec<(String, crate::DueNoticesForm, String)>,
    /// The text of each notice, in the language of `languages` that is current.
    pub texts: Vec<NoticeTextForm>,
    /// The languages the texts are written in, the library's first; none while the library
    /// offers one (docs/specs/circulation/notice-language.md, item 5).
    pub languages: Vec<NoticeTextLanguage>,
    /// Whose texts there are, the library's first; none while it has one branch
    /// (docs/specs/circulation/notices.md, item 57).
    pub text_branches: Vec<NoticeTextBranch>,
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

/// A language the notices' texts are written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTextLanguage {
    /// The tag.
    pub tag: &'static str,
    /// Its name in itself.
    pub name: &'static str,
    /// Where its texts show.
    pub url: String,
    /// Whether its texts are the ones shown.
    pub current: bool,
    /// Whether it is another than the library's.
    pub other: bool,
}

/// Whose texts of the notices are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTextBranch {
    /// The branch; `None` is the library.
    pub id: Option<i64>,
    /// Its name, or what the page calls the library's texts.
    pub name: String,
    /// Where its texts show.
    pub url: String,
    /// Whether its texts are the ones shown.
    pub current: bool,
}

impl StaffNoticeRules<'_> {
    /// The branch of the texts shown, when they are not the library's.
    fn text_branch(&self) -> Option<(i64, &str)> {
        let shown = self.text_branches.iter().find(|branch| branch.current)?;
        Some((shown.id?, shown.name.as_str()))
    }

    /// The language of the texts shown, when it is not the library's.
    fn other_language(&self) -> Option<&NoticeTextLanguage> {
        self.languages
            .iter()
            .find(|language| language.current && language.other)
    }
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
    /// Whether the notice goes only once the library has saved its text
    /// (docs/specs/circulation/holds.md, item 24b).
    pub waits: bool,
    /// The mark of the text as read, which its form sends back.
    pub read: String,
    /// Where the subject and the body come from.
    pub state: NoticeTextState,
    /// The short text for the phone (docs/specs/circulation/message-preferences.md,
    /// item 23); none for a notice that never goes to a phone.
    pub short: Option<String>,
    /// The mark of the short text as read, which its form sends back.
    pub short_read: String,
    /// Where the short text comes from.
    pub short_state: NoticeTextState,
    /// The preview of the text just asked for, under its form
    /// (docs/specs/circulation/notices.md, items 51 to 55).
    pub preview: Option<NoticePreview>,
}

/// Where a text of the form comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeTextState {
    /// Whether the library saved its own.
    pub own: bool,
    /// In another language than the library's: nothing is written there, and what goes out is
    /// the text the library wrote in its own.
    pub main: bool,
    /// Whether it is typed and not saved: leaving the page asks first.
    pub unsaved: bool,
}

/// A text filled in for a fictional reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticePreview {
    /// Whether it is the short text for the phone.
    pub short: bool,
    /// The notice with every value and, when the text uses one that may be missing, again
    /// without it.
    pub cases: Vec<NoticePreviewCase>,
}

/// One way the notice may go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticePreviewCase {
    /// What takes the place of each missing value, as shown; empty when all are there.
    pub missing: Vec<String>,
    /// The notice as each channel gives it.
    pub messages: Vec<NoticePreviewMessage>,
}

/// The notice as one channel gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticePreviewMessage {
    /// The channel's name.
    pub channel: String,
    /// The subject; none for the phone.
    pub subject: Option<String>,
    /// The text.
    pub text: String,
    /// How long the text is, or that the channel cuts it.
    pub length: Option<String>,
    /// Whether the channel cuts it.
    pub cut: bool,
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
    /// How many are on the page, as shown.
    pub count: String,
    /// Whether others wait after these.
    pub more: bool,
    /// How many were just marked as sent, as shown.
    pub marked: Option<String>,
}

/// One notice to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedNotice {
    /// Notice id, sent back when marking.
    pub id: i64,
    /// The tag of the language it is in, when it is not the library's.
    pub lang: Option<&'static str>,
    /// The patron's name.
    pub name: String,
    /// The patron's postal address.
    pub address: Option<String>,
    /// The subject.
    pub subject: String,
    /// The text, with line breaks.
    pub text: String,
}
