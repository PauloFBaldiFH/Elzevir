// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the news and pages (docs/specs/interface/news-and-pages.md,
//! item 8).

use askama::Template;

use crate::I18n;

/// One content in the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentRow {
    /// Where its form opens.
    pub url: String,
    /// Its title.
    pub title: String,
    /// Fluent key of its audience.
    pub audience_key: &'static str,
    /// Its branch's name, or `None` for every branch.
    pub branch: Option<String>,
    /// Its position, if any.
    pub position: Option<u16>,
    /// When a news item is shown, as one phrase; empty for a page.
    pub period: String,
    /// Fluent key of its status, and the class of its pill; `None` for a page.
    pub status: Option<(&'static str, &'static str)>,
}

/// `GET /equipe/conteudo`: the news and the pages.
#[derive(Template)]
#[template(path = "staff_contents.html")]
pub struct StaffContents<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The news, in display order.
    pub news: Vec<ContentRow>,
    /// The pages, in display order.
    pub pages: Vec<ContentRow>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
}

/// A value of a `<select>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentChoice {
    /// The value sent.
    pub value: String,
    /// What the person reads.
    pub label: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// The form of a new or a stored content.
#[derive(Template)]
#[template(path = "staff_content_form.html")]
pub struct StaffContentForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// `news` or `page`.
    pub kind: &'static str,
    /// Fluent key of the page's title.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where the remove button posts; `None` for a new content.
    pub remove: Option<String>,
    /// The version edited; 0 for a new content.
    pub row_version: i64,
    /// The title, as stored or typed.
    pub title: String,
    /// The Markdown text, as stored or typed.
    pub text: String,
    /// The audiences, one chosen.
    pub audiences: Vec<ContentChoice>,
    /// Every branch, then each branch; one chosen.
    pub branches: Vec<ContentChoice>,
    /// The position, as stored or typed.
    pub position: String,
    /// The publication day (`YYYY-MM-DD`), for news.
    pub published: String,
    /// The expiry day (`YYYY-MM-DD`), for news; may be empty.
    pub expires: String,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// The text as the reader will see it, for the form's preview.
#[derive(Template)]
#[template(path = "content_preview.html")]
pub struct ContentPreview<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The title, as typed.
    pub title: String,
    /// The text turned into safe HTML by [`crate::markdown_html`].
    pub html: String,
}
