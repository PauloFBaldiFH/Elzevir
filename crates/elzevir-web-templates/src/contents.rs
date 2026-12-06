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
    /// Where readers find a page, as a path; `None` for news and blocks
    /// (page-builder.md, item 8).
    pub address: Option<String>,
    /// Its title.
    pub title: String,
    /// Fluent key of its audience, or of a block's place.
    pub audience_key: &'static str,
    /// Its branch's name, or `None` for every branch.
    pub branch: Option<String>,
    /// Its position, if any.
    pub position: Option<u16>,
    /// When a news item or a page with a window is shown, as one phrase; empty
    /// otherwise.
    pub period: String,
    /// Fluent key of its status, and the class of its pill; `None` for a block.
    pub status: Option<(&'static str, &'static str)>,
}

/// `GET /equipe/conteudo`: the news, the pages and the home page blocks.
#[derive(Template)]
#[template(path = "staff_contents.html")]
pub struct StaffContents<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The news, in display order.
    pub news: Vec<ContentRow>,
    /// The pages, in display order.
    pub pages: Vec<ContentRow>,
    /// The home page blocks, in display order.
    pub blocks: Vec<ContentRow>,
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
    /// `news`, `page` or `block`.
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
    /// A page's address name, as stored or typed; empty makes it from the title
    /// (page-builder.md, item 1).
    pub slug: String,
    /// Where the page's address starts: `/page/`, or `/equipe/pagina/` for a staff page.
    pub address_prefix: &'static str,
    /// The audiences, one chosen; for news and pages.
    pub audiences: Vec<ContentChoice>,
    /// The places, one chosen; for blocks.
    pub places: Vec<ContentChoice>,
    /// Every branch, then each branch; one chosen.
    pub branches: Vec<ContentChoice>,
    /// The position, as stored or typed.
    pub position: String,
    /// The publication day (`YYYY-MM-DD`) of a news item, or a page's first day; a
    /// page's may be empty.
    pub published: String,
    /// The expiry day (`YYYY-MM-DD`) of a news item, or a page's last day; may be empty.
    pub expires: String,
    /// What a page's form offers for its state (page-builder.md, item 3); `None` for
    /// news and blocks.
    pub page_state: Option<PageStateForm>,
    /// Whether a page is ticked for its home's list.
    pub on_home: bool,
    /// Whether a page is ticked for the footer links.
    pub in_footer: bool,
    /// How the page reaches readers, as sentences (page-builder.md, item 9); empty for
    /// news and blocks.
    pub reach: Vec<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// A page's state in its form (page-builder.md, item 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageStateForm {
    /// A new page or a draft: "Save draft" and "Publish".
    Draft,
    /// A published page: "Save", and "Return to draft", which posts here.
    Published {
        /// Where "Return to draft" posts.
        unpublish: String,
    },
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

/// One news item on a home's board (spec, items 11 and 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsCard {
    /// Its title.
    pub title: String,
    /// Its first words as plain text.
    pub excerpt: String,
    /// Its publication day, as shown.
    pub day: String,
    /// Where it is read whole.
    pub read: String,
    /// Where it is edited; `None` without the news and pages permission.
    pub edit: Option<String>,
    /// Its colour class.
    pub color: &'static str,
}

/// A link to a page, under a home's board (spec, items 14 and 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    /// The page's title.
    pub title: String,
    /// Where it is read.
    pub url: String,
}

/// A news item or a page, read whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadContent {
    /// Its title.
    pub title: String,
    /// Where it is read on its own.
    pub url: String,
    /// The publication day of a news item, as shown; `None` for a page.
    pub day: Option<String>,
    /// Its text as safe HTML.
    pub html: String,
    /// Where it is edited; `None` on the OPAC and without the permission.
    pub edit: Option<String>,
}

/// `GET /news/{id}` and `GET /page/{id}`: one news item or page on the OPAC.
#[derive(Template)]
#[template(path = "opac_content.html")]
pub struct OpacContentPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is read.
    pub content: ReadContent,
}

/// `GET /news`: every published news item the reader may see.
#[derive(Template)]
#[template(path = "opac_news.html")]
pub struct OpacNewsList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The news, in display order.
    pub news: Vec<ReadContent>,
}

/// `GET /equipe/noticia/{id}` and `GET /equipe/pagina/{id}`: one news item or page.
#[derive(Template)]
#[template(path = "staff_content.html")]
pub struct StaffContentPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What is read.
    pub content: ReadContent,
}
