// SPDX-License-Identifier: GPL-3.0-or-later
//! The news, pages and blocks as readers see them: on the boards of both homes, on pages
//! of their own and in the blocks' places (docs/specs/interface/news-and-pages.md, items
//! 11 to 16; appearance.md, items 10 and 11; page-builder.md, items 2 to 5).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::contents::{
    BOARD_NEWS, BlockPlace, Content, ContentAudience, ContentBody, ContentDates, ContentId,
    ContentKind, ContentLibrary, ContentReader, ContentStatus, EXCERPT_CHARS,
};
use elzevir_app::page_address::page_number;
use elzevir_app::page_cards::{Card, Cards};
use elzevir_app::page_columns::{Cell, ColumnRatio, Columns};
use elzevir_app::page_destination::{Destination, DestinationKind};
use elzevir_app::page_document::PageBlock;
use elzevir_app::page_hero::{HeroFocus, PageButton};
use elzevir_app::page_links::{LinkStyle, Links, PageIcon};
use elzevir_app::registries::BranchContact;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    DrawnBlock, DrawnButton, DrawnCard, DrawnCell, DrawnLink, FoundPage, I18n, NewsBranch,
    NewsCard, OpacContentPage, OpacNewsList, PageBlocks, PageLink, ReadContent, SiteBlocks,
    StaffContentPage, markdown_excerpt, markdown_html, note_color,
};
use jiff::civil::Date;

use crate::content_showcase::{self, ShowcaseKey, ShownTitles};
use crate::opac_closed::{closed_to, in_library, is_policy};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::{shown, today};
use crate::staff::current_session;
use crate::{AppState, render};

/// What a home shows of the news and pages: the news on its board and its pages.
pub(crate) struct HomeContents {
    /// The news on the board, before the notes.
    pub(crate) news: Vec<NewsCard>,
    /// The pages under the board.
    pub(crate) pages: Vec<PageLink>,
    /// The home's Markdown blocks, as safe HTML, under the board.
    pub(crate) blocks: Vec<String>,
    /// The home's entries in blocks, as safe HTML, across the top of the home
    /// (page-builder.md, item 32).
    pub(crate) wide: Vec<String>,
}

/// Where readers find a page: on the OPAC, or on the staff interface for a page only the
/// staff sees (page-builder.md, item 8); `None` for news and blocks.
pub(crate) fn page_address(content: &Content) -> Option<String> {
    (content.draft.dates.kind() == ContentKind::Page).then(|| reader_url(content))
}

/// Where a reader opens a news item or a page: on the OPAC when it is shown there,
/// otherwise on the staff interface.
pub(crate) fn reader_url(content: &Content) -> String {
    let side = if content.draft.audience.on_opac() {
        Side::Opac
    } else {
        Side::Staff
    };
    side.url(content)
}

/// An editor's preview of a news item or page, whatever its state: the staff reading page
/// with a note on why readers do not see it, when they do not (page-builder.md, item 8).
pub(crate) async fn preview(state: &AppState, content: &Content) -> Response {
    let t = &state.inner.i18n;
    let note = match content.draft.dates.status(today(state)) {
        ContentStatus::Draft => Some("contents-preview-draft"),
        ContentStatus::Scheduled => Some("contents-preview-scheduled"),
        ContentStatus::Expired => Some("contents-preview-expired"),
        ContentStatus::Published => None,
    };
    preview_noted(state, content, note.map(|key| t.get(key))).await
}

/// `content` as readers will see it, under `note` when there is one: why they do not
/// see it yet, or that it is an earlier version (page-builder.md, item 35).
pub(crate) async fn preview_noted(
    state: &AppState,
    content: &Content,
    note: Option<String>,
) -> Response {
    let pages = PageAddresses::for_preview(state, content.draft.audience)
        .await
        .with_branches(state, [&content.draft.body])
        .await
        .with_showcases(state, [&content.draft.body])
        .await;
    let t = &state.inner.i18n;
    render(&StaffContentPage {
        t,
        content: read(t, content, Side::Staff, true, &pages),
        preview: note,
    })
}

/// Where a reader opens a content: the OPAC or the staff interface.
#[derive(Clone, Copy)]
enum Side {
    Opac,
    Staff,
}

impl Side {
    /// Where pages are read on this side, before their address name.
    const fn pages(self) -> &'static str {
        match self {
            Self::Opac => "/page/",
            Self::Staff => "/equipe/pagina/",
        }
    }

    fn url(self, content: &Content) -> String {
        let id = content.id.0;
        // A page is read at its name; its number only redirects there (page-builder.md,
        // item 2).
        let page = content
            .slug
            .as_ref()
            .map_or_else(|| id.to_string(), |slug| slug.as_str().to_owned());
        match (self, content.draft.dates.kind()) {
            (Self::Opac, ContentKind::News) => format!("/news/{id}"),
            (Self::Staff, ContentKind::News) => format!("/equipe/noticia/{id}"),
            (side, ContentKind::Page) => format!("{}{page}", side.pages()),
            // A block has no page of its own: it is read where it is shown.
            (Self::Opac, ContentKind::Block) => "/".to_owned(),
            (Self::Staff, ContentKind::Block) => "/equipe".to_owned(),
        }
    }
}

/// The contents `reader` sees today, in the language of this page; none when they cannot be
/// read, since a home still works without them.
async fn visible(state: &AppState, reader: ContentReader) -> Vec<Content> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    let (today, language) = (today(state), state.inner.i18n.language());
    tokio::task::spawn_blocking(move || seen(&*library, reader, today, language))
        .await
        .unwrap_or_default()
}

/// The contents `reader` sees on `today`, each in `language` when it is written there.
fn seen(
    library: &dyn ContentLibrary,
    reader: ContentReader,
    today: Date,
    language: Language,
) -> Vec<Content> {
    // The error is the store's to log; the board shows the notes alone.
    library
        .visible(reader, today)
        .and_then(|contents| library.said_in(language, contents))
        .unwrap_or_default()
}

/// The language of `content`'s words when it is not the one of the page around them, for
/// `lang` (docs/specs/opac/language.md, item 18): a content without a text in the
/// visitor's language shows its own, which is in the library's.
fn other_language(t: &I18n, content: &Content) -> Option<&'static str> {
    let said_in = content.language.unwrap_or_else(|| t.library_language());
    (said_in != t.language()).then(|| said_in.tag())
}

/// The day a news item was published, as shown; `None` for a page.
fn publication(t: &I18n, content: &Content) -> Option<String> {
    match content.draft.dates {
        ContentDates::News { published, .. } => Some(shown(t, published)),
        ContentDates::Page { .. } | ContentDates::Block(_) => None,
    }
}

/// The board's news and the pages of `contents`, which are in display order, with the
/// area's `blocks`, whose buttons lead to `pages`.
fn home(
    t: &I18n,
    contents: &[Content],
    blocks: &[Content],
    pages_shown: &PageAddresses,
    side: Side,
    editor: bool,
) -> HomeContents {
    // Blocks need the home's width; Markdown entries keep their place under the board.
    let (wide, narrow): (Vec<&Content>, Vec<&Content>) = blocks
        .iter()
        .partition(|block| matches!(block.draft.body, ContentBody::Blocks(_)));
    let (news, pages): (Vec<&Content>, Vec<&Content>) = contents
        .iter()
        .partition(|content| content.draft.dates.kind() == ContentKind::News);
    HomeContents {
        news: news
            .into_iter()
            .take(BOARD_NEWS)
            .enumerate()
            .map(|(index, content)| NewsCard {
                title: content.draft.title.as_str().to_owned(),
                excerpt: markdown_excerpt(&content.draft.body.stored(), EXCERPT_CHARS),
                day: publication(t, content).unwrap_or_default(),
                read: side.url(content),
                edit: editor.then(|| format!("/equipe/conteudo/{}", content.id.0)),
                color: note_color(index),
                lang: other_language(t, content),
            })
            .collect(),
        // Only the pages ticked for the home's list (page-builder.md, item 5).
        pages: pages
            .into_iter()
            .filter(|content| content.draft.dates.links().home)
            .map(|content| PageLink {
                title: content.draft.title.as_str().to_owned(),
                url: side.url(content),
                lang: other_language(t, content),
            })
            .collect(),
        blocks: html(t, narrow, pages_shown),
        wide: html(t, wide, pages_shown),
    }
}

/// Where each page a reader may see is read, by its number: where a button to a page
/// leads (page-builder.md, item 12). A page missing here is one the reader may not see,
/// so its buttons are left out.
#[derive(Default)]
pub(crate) struct PageAddresses {
    pages: HashMap<ContentId, String>,
    /// The branches contact cards may show, with their names and contact data; empty
    /// unless the page has such a card.
    branches: HashMap<BranchId, (String, BranchContact)>,
    /// The titles of the Showcases, by their settings; empty unless the page has one.
    showcases: HashMap<ShowcaseKey, ShownTitles>,
    /// Whether this is an editor's preview, where a Showcase with no title says so.
    preview: bool,
}

impl PageAddresses {
    /// The pages among `contents`, read on `side`.
    fn of(contents: &[Content], side: Side) -> Self {
        Self {
            pages: contents
                .iter()
                .filter(|content| content.draft.dates.kind() == ContentKind::Page)
                .map(|content| (content.id, side.url(content)))
                .collect(),
            branches: HashMap::new(),
            showcases: HashMap::new(),
            preview: false,
        }
    }

    /// These addresses with the titles of the Showcases of `bodies`, read now through
    /// the index (page-builder.md, item 33).
    pub(crate) async fn with_showcases<'a>(
        mut self,
        state: &AppState,
        bodies: impl IntoIterator<Item = &'a ContentBody>,
    ) -> Self {
        self.showcases = content_showcase::titles(state, bodies).await;
        self
    }

    /// These addresses with the branches the contact cards of `bodies` show, read from
    /// the branch registry now, so a change there shows on the next view
    /// (page-builder.md, item 28).
    pub(crate) async fn with_branches<'a>(
        mut self,
        state: &AppState,
        bodies: impl IntoIterator<Item = &'a ContentBody>,
    ) -> Self {
        let has_card = bodies.into_iter().any(
            |body| matches!(body, ContentBody::Blocks(document) if !document.branches().is_empty()),
        );
        if !has_card {
            return self;
        }
        let catalog = Arc::clone(&state.inner.opac.catalog);
        // An unreadable registry leaves the contact cards out, as a removed branch does;
        // the rest of the page still shows.
        let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
            return self;
        };
        let CodeLists {
            branches, contacts, ..
        } = codes;
        self.branches = branches
            .into_iter()
            .map(|branch| {
                let contact = contacts
                    .iter()
                    .find(|(id, _)| *id == branch.id)
                    .map(|(_, contact)| contact.clone())
                    .unwrap_or_default();
                (branch.id, (branch.name, contact))
            })
            .collect();
        self
    }

    /// The pages the readers of `content` see today, for an editor's preview of it: the
    /// OPAC's without a signed-in patron for a content shown there, else the staff's.
    pub(crate) async fn for_preview(state: &AppState, audience: ContentAudience) -> Self {
        let (reader, side) = if audience.on_opac() {
            (ContentReader::ANYONE, Side::Opac)
        } else {
            (ContentReader::Staff, Side::Staff)
        };
        Self {
            preview: true,
            ..Self::of(&visible(state, reader).await, side)
        }
    }
}

/// Whether `body` draws its own first-level heading: a document that opens with a Hero
/// (page-builder.md, item 15).
pub(crate) fn own_heading(body: &ContentBody) -> bool {
    matches!(body, ContentBody::Blocks(document)
        if matches!(document.blocks().first(), Some(PageBlock::Hero(_))))
}

/// A content's text as safe HTML: its Markdown, or its blocks in order
/// (page-builder.md, item 16).
pub(crate) fn body_html(
    t: &I18n,
    body: &ContentBody,
    pages: &PageAddresses,
    drawn: Drawn,
) -> String {
    match body {
        ContentBody::Markdown(text) => markdown_html(t, text.as_str()),
        ContentBody::Blocks(document) => blocks_html(t, document.blocks(), pages, drawn),
    }
}

/// Where a content is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// On its own page, whose heading an opening Hero gives (page-builder.md, item 15).
    OwnPage,
    /// In an area of a page that has its own heading (page-builder.md, item 32).
    InArea,
}

/// A Columns block: its cells left first, which is also the order they stack in on a
/// narrow screen (page-builder.md, item 30).
fn drawn_columns(t: &I18n, columns: &Columns) -> DrawnBlock {
    DrawnBlock::Columns {
        ratio: match columns.ratio {
            ColumnRatio::Even => "pb-ratio-even",
            ColumnRatio::WideLeft => "pb-ratio-wide-left",
            ColumnRatio::WideRight => "pb-ratio-wide-right",
        },
        cells: columns
            .cells
            .iter()
            .map(|cell| match cell {
                Cell::Text(text) => DrawnCell::Text {
                    html: markdown_html(t, text),
                },
                Cell::Image(image) => DrawnCell::Image {
                    src: image.image.url(),
                    alt: image.description.clone(),
                    caption: image.caption.clone(),
                },
            })
            .collect(),
    }
}

/// `blocks` drawn in order; a Hero that opens them draws the page's first-level heading.
fn blocks_html(t: &I18n, blocks: &[PageBlock], pages: &PageAddresses, drawn: Drawn) -> String {
    let blocks = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| match block {
            PageBlock::Text(text) => Some(DrawnBlock::Text {
                html: markdown_html(t, text.as_str()),
            }),
            PageBlock::Links(links) => drawn_links(t, links, pages),
            PageBlock::Cards(cards) => drawn_cards(t, cards, pages),
            PageBlock::Columns(columns) => Some(drawn_columns(t, columns)),
            PageBlock::Html(html) => Some(DrawnBlock::Html {
                html: html.clean().to_owned(),
                left_out: if pages.preview {
                    crate::content_blocks::left_out(t, html)
                } else {
                    Vec::new()
                },
                left_out_title: t.get("contents-html-left"),
            }),
            PageBlock::Showcase(showcase) => content_showcase::drawn(
                t,
                showcase,
                pages.showcases.get(&ShowcaseKey::of(showcase)),
                pages.preview,
            ),
            PageBlock::Hero(hero) => Some(DrawnBlock::Hero {
                first: index == 0 && drawn == Drawn::OwnPage,
                title: hero.title.clone(),
                subtitle: hero.subtitle.clone(),
                classes: format!(
                    "pb-tone-{} pb-height-{}{}",
                    hero.tone.as_str(),
                    hero.height.as_str(),
                    if hero.image.is_some() {
                        " pb-has-image"
                    } else {
                        ""
                    }
                ),
                image: hero
                    .image
                    .map(|image| (image.url(), focus_class(hero.focus))),
                buttons: hero
                    .buttons
                    .iter()
                    .filter_map(|button| drawn_button(t, button, pages))
                    .collect(),
            }),
        })
        .collect();
    // Drawing escaped strings into a String cannot fail.
    PageBlocks { blocks }.render().unwrap_or_default()
}

/// A Links block as drawn; `None` when the reader may follow none of its items, so no
/// empty heading is left (page-builder.md, item 27).
fn drawn_links(t: &I18n, links: &Links, pages: &PageAddresses) -> Option<DrawnBlock> {
    let items: Vec<DrawnLink> = links
        .items
        .iter()
        .filter_map(|item| {
            Some(DrawnLink {
                button: drawn_button(t, &item.button, pages)?,
                description: item.description.clone(),
                icon: item.icon.map(icon_symbol),
            })
        })
        .collect();
    (!items.is_empty()).then(|| DrawnBlock::Links {
        heading: links.heading.clone(),
        style: match links.style {
            LinkStyle::Buttons => "pb-links-buttons",
            LinkStyle::Tiles => "pb-links-tiles",
            LinkStyle::List => "pb-links-list",
        },
        items,
    })
}

/// A Cards block as drawn: a card's link to a page the reader may not see is left out,
/// and the card stays; a contact card of a branch that no longer exists is left out,
/// and a block with no card left is not drawn (page-builder.md, item 28).
fn drawn_cards(t: &I18n, cards: &Cards, pages: &PageAddresses) -> Option<DrawnBlock> {
    let drawn: Vec<DrawnCard> = cards
        .cards
        .iter()
        .filter_map(|card| match card {
            Card::Written(card) => Some(DrawnCard {
                icon: card.icon.map(icon_symbol),
                title: card.title.clone(),
                html: if card.text.is_empty() {
                    String::new()
                } else {
                    markdown_html(t, &card.text)
                },
                link: card
                    .link
                    .as_ref()
                    .and_then(|link| drawn_button(t, link, pages)),
                contact: Vec::new(),
            }),
            Card::Branch(branch) => {
                let (name, contact) = pages.branches.get(branch)?;
                Some(DrawnCard {
                    icon: Some(icon_symbol(PageIcon::Place)),
                    title: name.clone(),
                    html: String::new(),
                    link: None,
                    contact: crate::page_contact::contact_lines(t, contact),
                })
            }
        })
        .collect();
    (!drawn.is_empty()).then(|| DrawnBlock::Cards {
        heading: cards.heading.clone(),
        cards: drawn,
    })
}

/// The symbol of `icon` in `elzevir-icons.svg` (page-builder.md, item 29): the
/// interface's own icons where one fits, and the page icons added for the others.
pub(crate) const fn icon_symbol(icon: PageIcon) -> &'static str {
    match icon {
        PageIcon::Book => "bar-catalog",
        PageIcon::Calendar => "mod-calendar",
        PageIcon::Clock => "circ-clock",
        PageIcon::News => "mod-news",
        PageIcon::Lists => "tool-lists",
        PageIcon::Repository => "mod-repositories",
        PageIcon::Search => "bar-search",
        PageIcon::Patrons => "bar-patrons",
        PageIcon::Place => "page-place",
        PageIcon::Phone => "page-phone",
        PageIcon::Email => "page-email",
        PageIcon::Wireless => "page-wireless",
        PageIcon::Computer => "page-computer",
        PageIcon::Form => "page-form",
        PageIcon::Accessibility => "page-accessibility",
        PageIcon::Children => "page-children",
    }
}

/// The class that keeps `focus` of a Hero's image in view.
const fn focus_class(focus: HeroFocus) -> &'static str {
    match focus {
        HeroFocus::Top => "pb-focus-top",
        HeroFocus::Center => "pb-focus-center",
        HeroFocus::Bottom => "pb-focus-bottom",
    }
}

/// `button` as drawn; `None` for a page the reader may not see (page-builder.md, item 12).
fn drawn_button(t: &I18n, button: &PageButton, pages: &PageAddresses) -> Option<DrawnButton> {
    let href = match &button.destination {
        Destination::Page(page) => pages.pages.get(page)?.clone(),
        Destination::News => "/news".to_owned(),
        Destination::Account => "/conta".to_owned(),
        // Encoding one pair of strings cannot fail.
        Destination::Search(words) => format!(
            "/search?{}",
            serde_urlencoded::to_string([("q", words)]).unwrap_or_default()
        ),
        Destination::Path(address) | Destination::Outside(address) => address.clone(),
    };
    let outside = button.destination.kind() == DestinationKind::Outside;
    let note = match (outside, button.new_tab) {
        (true, true) => t.get("contents-link-outside-new-tab"),
        (true, false) => t.get("contents-link-outside"),
        (false, true) => t.get("contents-link-new-tab"),
        (false, false) => String::new(),
    };
    Some(DrawnButton {
        label: button.label.clone(),
        href,
        new_tab: button.new_tab,
        outside,
        note,
    })
}

/// The texts of area entries `blocks` as safe HTML, in their order, their buttons
/// leading to `pages` (page-builder.md, item 32).
fn html<'a>(
    t: &I18n,
    blocks: impl IntoIterator<Item = &'a Content>,
    pages: &PageAddresses,
) -> Vec<String> {
    blocks
        .into_iter()
        .map(|block| {
            let drawn = body_html(t, &block.draft.body, pages, Drawn::InArea);
            match other_language(t, block) {
                // The tag is one of this program's own, so it needs no escaping.
                Some(tag) => format!("<div lang=\"{tag}\">{drawn}</div>"),
                None => drawn,
            }
        })
        .collect()
}

/// The blocks of `place` for `patron`, in `language` when written there; none when they
/// cannot be read, since a page still works without them.
fn blocks_of(
    library: &dyn ContentLibrary,
    place: BlockPlace,
    patron: Option<PatronId>,
    language: Language,
) -> Vec<Content> {
    // The error is the store's to log; the place is left empty.
    library
        .blocks(place, patron)
        .and_then(|blocks| library.said_in(language, blocks))
        .unwrap_or_default()
}

/// The routing slip's blocks for every branch and for `branch`, as safe HTML; none when
/// they cannot be read, since the slip still prints without them (routing-lists.md,
/// item 13). They are Markdown only, so they lead to no page.
pub(crate) async fn routing_slip_blocks(state: &AppState, branch: BranchId) -> Vec<String> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    // The error is the store's to log; the slip goes without the library's text.
    let blocks = tokio::task::spawn_blocking(move || {
        library
            .branch_blocks(BlockPlace::RoutingSlip, branch)
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    html(&state.inner.i18n, &blocks, &PageAddresses::default())
}

async fn blocks(state: &AppState, place: BlockPlace, patron: Option<PatronId>) -> Vec<Content> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    let language = state.inner.i18n.language();
    tokio::task::spawn_blocking(move || blocks_of(&*library, place, patron, language))
        .await
        .unwrap_or_default()
}

/// The pages linked from the OPAC footer among `shown`, what every OPAC reader sees
/// today: published, within their window, for every branch, in display order
/// (page-builder.md, item 5).
fn footer_links(t: &I18n, shown: &[Content]) -> Vec<PageLink> {
    shown
        .iter()
        .filter(|content| content.draft.dates.links().footer)
        .map(|content| PageLink {
            title: content.draft.title.as_str().to_owned(),
            url: Side::Opac.url(content),
            lang: other_language(t, content),
        })
        .collect()
}

/// The blocks and footer links every reader sees on `today`, read now.
fn site_blocks(t: &I18n, library: &dyn ContentLibrary, today: Date) -> SiteBlocks {
    // A reader with no branch sees only the contents for every branch, which is what the
    // footer may show and its buttons may lead to (page-builder.md, items 5 and 32). The
    // error is the store's to log; the footer goes without links.
    let language = t.language();
    let shown = seen(library, ContentReader::ANYONE, today, language);
    let pages = PageAddresses::of(&shown, Side::Opac);
    let place = |place| html(t, &blocks_of(library, place, None, language), &pages);
    SiteBlocks {
        opac_footer: place(BlockPlace::OpacFooter),
        opac_footer_links: footer_links(t, &shown),
        day: today.to_string(),
        opac_sign_in: place(BlockPlace::OpacSignIn),
        opac_maintenance: place(BlockPlace::OpacMaintenance),
        opac_no_results: place(BlockPlace::OpacNoResults),
        staff_sign_in: place(BlockPlace::StaffSignIn),
    }
}

/// Reads again the blocks every page draws the same for everyone, so a change shows on
/// the next page, in every language in use; a language read later reads them before its
/// first page.
pub(crate) fn load_site_blocks(state: &AppState, library: &dyn ContentLibrary, today: Date) {
    for t in state.languages.in_use() {
        t.set_site_blocks(site_blocks(t, library, today));
    }
}

/// [`load_site_blocks`] off the async runtime, after a change.
pub(crate) async fn refresh_site_blocks(state: &AppState) {
    let Some(library) = state.contents.clone() else {
        return;
    };
    let today = today(state);
    let state = state.clone();
    // Should the task fail, the pages keep the blocks they had until the next change.
    drop(tokio::task::spawn_blocking(move || load_site_blocks(&state, &*library, today)).await);
}

/// Before any request, reads the site blocks again once the library's day has changed
/// since they were read, so a footer link follows its page's window
/// (page-builder.md, item 4).
pub(crate) async fn keep_site_day(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if state.contents.is_some() && state.inner.i18n.site_day() != today(&state).to_string() {
        refresh_site_blocks(&state).await;
    }
    next.run(request).await
}

/// The OPAC reader of this request: a signed-in patron sees their branch's contents.
fn opac_reader(state: &AppState, headers: &HeaderMap) -> ContentReader {
    let patron = current_patron(state, headers).map(|session| session.identity.id);
    ContentReader::Opac {
        patron,
        restricted: patron.is_some() || in_library(headers),
    }
}

/// Whether this request reads the pages only for who signed in: a patron's session, the
/// staff's, or a computer of the library (docs/specs/opac/restricted-pages.md, items 2 and 7).
pub(crate) fn reads_restricted(state: &AppState, headers: &HeaderMap) -> bool {
    current_patron(state, headers).is_some()
        || current_session(state, headers).is_some()
        || in_library(headers)
}

/// [`opac_reader`] of one page by its address. The library's own privacy policy is read by
/// anyone, whatever the page says: people read it before they have an account
/// (docs/specs/opac/restricted-pages.md, item 3).
fn page_reader(state: &AppState, headers: &HeaderMap, path: &str) -> ContentReader {
    ContentReader::Opac {
        patron: current_patron(state, headers).map(|session| session.identity.id),
        restricted: reads_restricted(state, headers) || is_policy(state, path),
    }
}

/// What the same visitor would read signed in, whatever their branch: what a page only for
/// who signed in is looked for in, before anyone is sent to sign in.
const SIGNED_IN: ContentReader = ContentReader::Opac {
    patron: None,
    restricted: true,
};

/// What the OPAC home shows of the news and pages (spec, items 11 and 14).
pub(crate) async fn opac_home(state: &AppState, headers: &HeaderMap) -> HomeContents {
    let reader = opac_reader(state, headers);
    let contents = visible(state, reader).await;
    let patron = match reader {
        ContentReader::Opac { patron, .. } => patron,
        ContentReader::Staff | ContentReader::OpacBranch(_) | ContentReader::OpacAnyBranch => None,
    };
    let blocks = blocks(state, BlockPlace::OpacHome, patron).await;
    let pages = PageAddresses::of(&contents, Side::Opac)
        .with_branches(state, blocks.iter().map(|block| &block.draft.body))
        .await
        .with_showcases(state, blocks.iter().map(|block| &block.draft.body))
        .await;
    home(
        &state.inner.i18n,
        &contents,
        &blocks,
        &pages,
        Side::Opac,
        false,
    )
}

/// Most pages the "Library pages" box shows (page-builder.md, item 34).
const LIBRARY_PAGES: usize = 3;

/// How much of a found page's text the box shows.
const FOUND_EXCERPT_CHARS: usize = 160;

/// A lookup of the library's pages with the words of a search, ready to run in a blocking
/// task: the search's own, so the box costs the request no task of its own.
pub(crate) struct LibraryPagesLookup {
    index: Arc<dyn elzevir_app::page_search::PageIndex>,
    library: Option<Arc<dyn ContentLibrary>>,
    reader: ContentReader,
    today: Date,
    words: String,
    texts: I18n,
}

/// The lookup of the pages with every word of `words` for this OPAC reader; `None`
/// without words or without the index, since the results work without the box.
pub(crate) fn library_pages_lookup(
    state: &AppState,
    headers: &HeaderMap,
    words: &str,
) -> Option<LibraryPagesLookup> {
    let index = state.pages.clone()?;
    if words.trim().is_empty() {
        return None;
    }
    Some(LibraryPagesLookup {
        index,
        library: state.contents.clone(),
        reader: opac_reader(state, headers),
        today: today(state),
        words: words.to_owned(),
        texts: state.inner.i18n.clone(),
    })
}

impl LibraryPagesLookup {
    /// The pages this OPAC reader may see today, best first, for the "Library pages" box
    /// above the search results (page-builder.md, item 34): the index finds them, and
    /// what the reader sees today applies the window, the state and the reader's branch.
    /// None when the index or the contents cannot be read.
    ///
    /// Blocking: it reads the index and, when it finds a page, the store.
    pub(crate) fn find(self) -> Vec<FoundPage> {
        // The error is the index's to report on its next run; the box is left out.
        let Ok(found) = self.index.find_pages(&self.words) else {
            return Vec::new();
        };
        if found.is_empty() {
            return Vec::new();
        }
        // The error is the store's to log; the box is left out.
        let shown = self
            .library
            .map(|library| {
                let language = self.texts.language();
                seen(&*library, self.reader, self.today, language)
            })
            .unwrap_or_default();
        found
            .iter()
            .filter_map(|id| {
                shown.iter().find(|content| {
                    content.id == *id && content.draft.dates.kind() == ContentKind::Page
                })
            })
            .take(LIBRARY_PAGES)
            .map(|page| FoundPage {
                title: page.draft.title.as_str().to_owned(),
                url: Side::Opac.url(page),
                excerpt: found_excerpt(&page.draft.body),
                lang: other_language(&self.texts, page),
            })
            .collect()
    }
}

/// The start of what readers see in a found page, as plain text: its Markdown, or its
/// blocks' texts one after another, each set apart by " · " so a heading does not run
/// into the line under it.
fn found_excerpt(body: &ContentBody) -> String {
    match body {
        ContentBody::Markdown(text) => markdown_excerpt(text.as_str(), FOUND_EXCERPT_CHARS),
        ContentBody::Blocks(document) => {
            let parts: Vec<String> = document
                .words()
                .into_iter()
                .map(|words| markdown_excerpt(words, FOUND_EXCERPT_CHARS))
                .filter(|part| !part.is_empty())
                .collect();
            markdown_excerpt(&parts.join(" · "), FOUND_EXCERPT_CHARS)
        }
    }
}

/// What the staff home shows of the news and pages (spec, item 15).
pub(crate) async fn staff_home(state: &AppState, editor: bool) -> HomeContents {
    let contents = visible(state, ContentReader::Staff).await;
    let blocks = blocks(state, BlockPlace::StaffHome, None).await;
    let pages = PageAddresses::of(&contents, Side::Staff)
        .with_branches(state, blocks.iter().map(|block| &block.draft.body))
        .await
        .with_showcases(state, blocks.iter().map(|block| &block.draft.body))
        .await;
    home(
        &state.inner.i18n,
        &contents,
        &blocks,
        &pages,
        Side::Staff,
        editor,
    )
}

/// `content` read on `side`, its buttons leading to the pages it may reach.
fn read(
    t: &I18n,
    content: &Content,
    side: Side,
    editor: bool,
    pages: &PageAddresses,
) -> ReadContent {
    ReadContent {
        title: content.draft.title.as_str().to_owned(),
        url: side.url(content),
        day: publication(t, content),
        html: body_html(t, &content.draft.body, pages, Drawn::OwnPage),
        own_heading: own_heading(&content.draft.body),
        lang: other_language(t, content),
        edit: editor.then(|| format!("/equipe/conteudo/{}", content.id.0)),
    }
}

/// The content `id` of `kind` among `contents`; `None` gives 404 (spec, items 13 to 15).
fn find(contents: &[Content], kind: ContentKind, id: i64) -> Option<&Content> {
    contents
        .iter()
        .find(|content| content.id.0 == id && content.draft.dates.kind() == kind)
}

/// A page with a signed-in patron's branch in it, or a staff member's reading of a page only
/// for who signed in, is never stored by a cache.
fn opac_answer(state: &AppState, headers: &HeaderMap, page: Response) -> Response {
    if reads_restricted(state, headers) {
        no_store(page)
    } else {
        page
    }
}

/// `GET /news`: every published news item the reader may see (spec, item 13).
///
/// Where the library lets the visitor choose, `unidade` says whose news they read besides
/// those for every branch: one branch's, or none with `0` (docs/specs/opac/branches.md,
/// item 13). Without it, those of the signed-in patron's branch, as before.
///
/// Koha: `opac-main.pl`, with `OpacNewsLibrarySelect`
pub(crate) async fn opac_news_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<NewsOf>,
) -> Response {
    let t = &state.inner.i18n;
    let branches = if t.portal().news_of_any_branch {
        crate::branch_pages::public_branches(&state).await
    } else {
        Vec::new()
    };
    let chosen = asked
        .branch
        .as_deref()
        .filter(|_| branches.len() > 1)
        .and_then(|branch| branch.parse::<i64>().ok())
        .filter(|id| *id == 0 || branches.iter().any(|branch| branch.id.0 == *id));
    let reader = match chosen {
        Some(id) => ContentReader::OpacBranch((id != 0).then_some(BranchId(id))),
        None => opac_reader(&state, &headers),
    };
    let news = news_of(&state, reader).await;
    // A patron who chose nothing yet reads their own branch's, and the form says so.
    let shown = match (chosen, reader) {
        (Some(id), _) => id,
        (
            None,
            ContentReader::Opac {
                patron: Some(patron),
                ..
            },
        ) if branches.len() > 1 => crate::branch_pages::branch_of(&state, patron)
            .await
            .unwrap_or(0),
        _ => 0,
    };
    let page = render(&OpacNewsList {
        t,
        news,
        branches: if branches.len() > 1 {
            branches
                .iter()
                .map(|branch| NewsBranch {
                    id: branch.id.0,
                    name: branch.name.clone(),
                    chosen: branch.id.0 == shown,
                })
                .collect()
        } else {
            Vec::new()
        },
    });
    opac_answer(&state, &headers, page)
}

/// Whose news a visitor asks for.
#[derive(serde::Deserialize)]
pub(crate) struct NewsOf {
    #[serde(rename = "unidade")]
    branch: Option<String>,
}

/// The news `reader` sees today, whole, in display order.
pub(crate) async fn news_of(state: &AppState, reader: ContentReader) -> Vec<ReadContent> {
    let t = &state.inner.i18n;
    visible(state, reader)
        .await
        .iter()
        .filter(|content| content.draft.dates.kind() == ContentKind::News)
        .map(|content| read(t, content, Side::Opac, false, &PageAddresses::default()))
        .collect()
}

async fn opac_one(state: &AppState, headers: &HeaderMap, kind: ContentKind, id: i64) -> Response {
    let t = &state.inner.i18n;
    // Where any visitor may read the news of any branch, each opens by its address.
    let reader = if kind == ContentKind::News && t.portal().news_of_any_branch {
        ContentReader::OpacAnyBranch
    } else {
        opac_reader(state, headers)
    };
    let contents = visible(state, reader).await;
    let Some(content) = find(&contents, kind, id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content = read(
        t,
        content,
        Side::Opac,
        false,
        &PageAddresses::of(&contents, Side::Opac),
    );
    opac_answer(state, headers, render(&OpacContentPage { t, content }))
}

/// `GET /news/{id}`: one news item (spec, item 13).
pub(crate) async fn opac_news(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    opac_one(&state, &headers, ContentKind::News, id).await
}

/// What an address under `/page/` names (page-builder.md, item 2).
enum Addressed<'a> {
    /// The page itself, read there.
    Page(&'a Content),
    /// A page read elsewhere: its number or a former name was used.
    Moved(String),
    /// Nothing this reader may see.
    Missing,
}

/// The page `address` names among the pages `contents` this reader may see. A number or a
/// former name leads to the page's current address only when the reader may see it, so a
/// hidden page's name is never revealed.
async fn addressed<'a>(
    state: &AppState,
    contents: &'a [Content],
    side: Side,
    address: &str,
) -> Addressed<'a> {
    let pages = || {
        contents
            .iter()
            .filter(|content| content.draft.dates.kind() == ContentKind::Page)
    };
    let moved = |id: ContentId| {
        pages()
            .find(|content| content.id == id)
            .map_or(Addressed::Missing, |content| {
                Addressed::Moved(side.url(content))
            })
    };
    if let Some(id) = page_number(address) {
        return moved(id);
    }
    if let Some(page) = pages().find(|content| {
        content
            .slug
            .as_ref()
            .is_some_and(|slug| slug.as_str() == address)
    }) {
        return Addressed::Page(page);
    }
    let Some(library) = state.contents.clone() else {
        return Addressed::Missing;
    };
    let name = address.to_owned();
    match tokio::task::spawn_blocking(move || library.former_page(&name)).await {
        Ok(Ok(Some(id))) => moved(id),
        // The error is the store's to log; an unreadable name is no page.
        Ok(Ok(None) | Err(_)) | Err(_) => Addressed::Missing,
    }
}

/// `GET /page/{address}`: one page by its name; its number and former names redirect
/// there (spec, item 14; page-builder.md, item 2).
pub(crate) async fn opac_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    Path(address): Path<String>,
) -> Response {
    let reader = page_reader(&state, &headers, uri.path());
    let contents = visible(&state, reader).await;
    let t = &state.inner.i18n;
    match addressed(&state, &contents, Side::Opac, &address).await {
        // A computer of the library reads only the restricted pages of a closed catalog.
        Addressed::Page(page)
            if closed_to(&state, &headers)
                && !page.draft.dates.restricted()
                && !is_policy(&state, uri.path()) =>
        {
            sign_in_then(uri.path())
        }
        Addressed::Page(page) => {
            let pages = PageAddresses::of(&contents, Side::Opac)
                .with_branches(&state, [&page.draft.body])
                .await
                .with_showcases(&state, [&page.draft.body])
                .await;
            let content = read(t, page, Side::Opac, false, &pages);
            opac_answer(&state, &headers, render(&OpacContentPage { t, content }))
        }
        Addressed::Moved(url) => opac_answer(&state, &headers, moved(&url)),
        Addressed::Missing if !reader.restricted() => {
            let signed_in = visible(&state, SIGNED_IN).await;
            match addressed(&state, &signed_in, Side::Opac, &address).await {
                // The address asked, not the page's name, which only its readers are told.
                Addressed::Page(_) | Addressed::Moved(_) => sign_in_then(uri.path()),
                Addressed::Missing => StatusCode::NOT_FOUND.into_response(),
            }
        }
        Addressed::Missing => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `301 Moved Permanently` to `url` (page-builder.md, items 2 and 37). Axum's permanent
/// redirect is a 308; 301 is what Koha's old links and search engines expect.
fn moved(url: &str) -> Response {
    let mut response = StatusCode::MOVED_PERMANENTLY.into_response();
    // The address is a path of ASCII letters, digits and `-` or `/`, always a valid
    // header; one that is not leaves the bare 301, which no address could follow.
    if let Ok(value) = axum::http::HeaderValue::from_str(url) {
        response
            .headers_mut()
            .insert(axum::http::header::LOCATION, value);
    }
    response
}

/// Query string of Koha's old OPAC addresses.
#[derive(serde::Deserialize)]
pub(crate) struct KohaParams {
    #[serde(default)]
    page_id: Option<String>,
    #[serde(default)]
    news_id: Option<String>,
}

/// The content Koha's id `typed` came to, of `kind`, among those the reader may see.
async fn from_koha(
    state: &AppState,
    headers: &HeaderMap,
    kind: ContentKind,
    koha_id: Option<i64>,
    asked: &Uri,
) -> Response {
    let (Some(library), Some(koha_id)) = (state.contents.clone(), koha_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The error is the store's to log; an unreadable id is no content.
    let Ok(Ok(Some(id))) = tokio::task::spawn_blocking(move || library.koha_content(koha_id)).await
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let reader = page_reader(state, headers, asked.path());
    if let Some(content) = find(&visible(state, reader).await, kind, id.0) {
        return opac_answer(state, headers, moved(&Side::Opac.url(content)));
    }
    if !reader.restricted() && find(&visible(state, SIGNED_IN).await, kind, id.0).is_some() {
        return sign_in_then(&asked.to_string());
    }
    StatusCode::NOT_FOUND.into_response()
}

/// Koha's number typed in an old address.
fn koha_number(typed: Option<&str>) -> Option<i64> {
    typed.and_then(|typed| typed.trim().parse().ok())
}

/// `GET /cgi-bin/koha/opac-page.pl?page_id={n}`: Koha's address of a page that came with
/// the switch (page-builder.md, item 37).
pub(crate) async fn koha_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    Query(params): Query<KohaParams>,
) -> Response {
    let koha_id = koha_number(params.page_id.as_deref());
    from_koha(&state, &headers, ContentKind::Page, koha_id, &uri).await
}

/// `GET /cgi-bin/koha/opac-main.pl?news_id={n}`: Koha's address of a news item that came
/// with the switch (page-builder.md, item 37).
pub(crate) async fn koha_news(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    Query(params): Query<KohaParams>,
) -> Response {
    let koha_id = koha_number(params.news_id.as_deref());
    from_koha(&state, &headers, ContentKind::News, koha_id, &uri).await
}

/// `GET /cgi-bin/koha/opac-restrictedpage.pl`: Koha's address of its one page for who signed
/// in or is in the library, which came with the switch
/// (docs/specs/opac/restricted-pages.md, item 11).
pub(crate) async fn koha_restricted_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let koha_id = i64::try_from(elzevir_app::koha_migration::RESTRICTED_PAGE).ok();
    from_koha(&state, &headers, ContentKind::Page, koha_id, &uri).await
}

/// `GET /equipe/noticia/{id}`: one news item for the staff (spec, item 15).
pub(crate) async fn staff_news(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let editor = session.identity.can(Permission::NewsAndPages);
    let contents = visible(&state, ContentReader::Staff).await;
    let t = &state.inner.i18n;
    match find(&contents, ContentKind::News, id) {
        Some(content) => render(&StaffContentPage {
            t,
            content: read(
                t,
                content,
                Side::Staff,
                editor,
                &PageAddresses::of(&contents, Side::Staff),
            ),
            preview: None,
        }),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /equipe/pagina/{address}`: one page for the staff by its name; its number and
/// former names redirect there (spec, item 15; page-builder.md, item 2).
pub(crate) async fn staff_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(address): Path<String>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let editor = session.identity.can(Permission::NewsAndPages);
    let contents = visible(&state, ContentReader::Staff).await;
    let t = &state.inner.i18n;
    match addressed(&state, &contents, Side::Staff, &address).await {
        Addressed::Page(page) => {
            let pages = PageAddresses::of(&contents, Side::Staff)
                .with_branches(&state, [&page.draft.body])
                .await
                .with_showcases(&state, [&page.draft.body])
                .await;
            render(&StaffContentPage {
                t,
                content: read(t, page, Side::Staff, editor, &pages),
                preview: None,
            })
        }
        Addressed::Moved(url) => moved(&url),
        Addressed::Missing => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::contents::{
        ContentAudience, ContentDraft, ContentId, ContentText, ContentTitle,
    };

    fn content(id: i64, dates: ContentDates, text: &str) -> Content {
        Content {
            id: ContentId(id),
            draft: ContentDraft {
                dates,
                title: ContentTitle::new(&format!("Título {id}")).unwrap(),
                body: ContentBody::Markdown(ContentText::new(text).unwrap()),
                audience: ContentAudience::Both,
                branch: None,
                position: None,
            },
            language: None,
            slug: None,
            author: Some("ana".to_owned()),
            updated_at: jiff::Timestamp::UNIX_EPOCH,
            row_version: 1,
        }
    }

    #[test]
    fn the_board_takes_six_news_and_the_pages_go_under_it() {
        let day = jiff::civil::date(2026, 12, 5);
        let mut contents: Vec<Content> = (1..=7)
            .map(|id| content(id, ContentDates::news(day, None).unwrap(), "**Fechados**."))
            .collect();
        contents.push(content(8, ContentDates::listed_page(), "Regras"));
        let standalone = ContentDates::page(
            elzevir_app::contents::PageState::Published,
            None,
            None,
            elzevir_app::contents::PageLinks::default(),
        )
        .unwrap();
        contents.push(content(9, standalone, "Sozinha"));
        let t = I18n::portuguese().unwrap();
        let opac = home(
            &t,
            &contents,
            &[],
            &PageAddresses::default(),
            Side::Opac,
            false,
        );
        assert_eq!(opac.news.len(), BOARD_NEWS);
        assert_eq!(opac.news[0].read, "/news/1");
        assert_eq!(opac.news[0].excerpt, "Fechados.");
        assert_eq!(opac.news[0].day, "05/12/2026");
        assert_eq!(opac.news[0].edit, None);
        assert_eq!(opac.news[1].color, "note-blue");
        assert_eq!(opac.pages[0].url, "/page/8");
        // A page not ticked for the home's list is left out of it.
        assert_eq!(opac.pages.len(), 1);
        let staff = home(
            &t,
            &contents,
            &[],
            &PageAddresses::default(),
            Side::Staff,
            true,
        );
        assert_eq!(staff.news[0].read, "/equipe/noticia/1");
        assert_eq!(staff.news[0].edit.as_deref(), Some("/equipe/conteudo/1"));
        assert_eq!(staff.pages[0].url, "/equipe/pagina/8");
    }

    #[test]
    fn a_content_is_found_only_by_its_kind() {
        let contents = [content(3, ContentDates::listed_page(), "x")];
        assert!(find(&contents, ContentKind::Page, 3).is_some());
        assert!(find(&contents, ContentKind::News, 3).is_none());
        assert!(find(&contents, ContentKind::Page, 4).is_none());
    }

    #[test]
    fn every_page_icon_has_its_symbol() {
        let icons = include_str!("../assets/elzevir-icons.svg");
        for icon in PageIcon::ALL {
            let symbol = icon_symbol(icon);
            assert!(icons.contains(&format!("id=\"{symbol}\"")), "{symbol}");
        }
        for symbol in ["link-outside", "link-new-tab"] {
            assert!(icons.contains(&format!("id=\"{symbol}\"")), "{symbol}");
        }
    }

    #[test]
    fn every_key_the_reading_pages_use_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for key in [
                "board-kind-news",
                "board-news-read",
                "home-pages",
                "content-published-on",
                "content-back-home",
                "content-all-news",
                "content-no-news",
            ] {
                assert!(lang.has(key), "{key}");
            }
        }
    }
}
