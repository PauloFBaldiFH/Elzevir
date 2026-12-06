// SPDX-License-Identifier: GPL-3.0-or-later
//! The news, pages and blocks as readers see them: on the boards of both homes, on pages
//! of their own and in the blocks' places (docs/specs/interface/news-and-pages.md, items
//! 11 to 16; appearance.md, items 10 and 11).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::contents::{
    BOARD_NEWS, BlockPlace, Content, ContentDates, ContentKind, ContentLibrary, ContentReader,
    EXCERPT_CHARS,
};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, NewsCard, OpacContentPage, OpacNewsList, PageLink, ReadContent, SiteBlocks,
    StaffContentPage, markdown_excerpt, markdown_html, note_color,
};

use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::staff::current_session;
use crate::{AppState, render};

/// What a home shows of the news and pages: the news on its board and its pages.
pub(crate) struct HomeContents {
    /// The news on the board, before the notes.
    pub(crate) news: Vec<NewsCard>,
    /// The pages under the board.
    pub(crate) pages: Vec<PageLink>,
    /// The home's blocks, as safe HTML.
    pub(crate) blocks: Vec<String>,
}

/// Where a reader opens a content: the OPAC or the staff interface.
#[derive(Clone, Copy)]
enum Side {
    Opac,
    Staff,
}

impl Side {
    fn url(self, content: &Content) -> String {
        let id = content.id.0;
        match (self, content.draft.dates.kind()) {
            (Self::Opac, ContentKind::News) => format!("/news/{id}"),
            (Self::Opac, ContentKind::Page) => format!("/page/{id}"),
            (Self::Staff, ContentKind::News) => format!("/equipe/noticia/{id}"),
            (Self::Staff, ContentKind::Page) => format!("/equipe/pagina/{id}"),
            // A block has no page of its own: it is read where it is shown.
            (Self::Opac, ContentKind::Block) => "/".to_owned(),
            (Self::Staff, ContentKind::Block) => "/equipe".to_owned(),
        }
    }
}

/// The contents `reader` sees today; none when they cannot be read, since a home
/// still works without them.
async fn visible(state: &AppState, reader: ContentReader) -> Vec<Content> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    let today = today(state);
    match tokio::task::spawn_blocking(move || library.visible(reader, today)).await {
        Ok(Ok(contents)) => contents,
        // The error is the store's to log; the board shows the notes alone.
        Ok(Err(_)) | Err(_) => Vec::new(),
    }
}

/// The day a news item was published, as shown; `None` for a page.
fn publication(t: &I18n, content: &Content) -> Option<String> {
    match content.draft.dates {
        ContentDates::News { published, .. } => Some(shown(t, published)),
        ContentDates::Page | ContentDates::Block(_) => None,
    }
}

/// The board's news and the pages of `contents`, which are in display order.
fn home(
    t: &I18n,
    contents: &[Content],
    blocks: &[Content],
    side: Side,
    editor: bool,
) -> HomeContents {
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
                excerpt: markdown_excerpt(content.draft.text.as_str(), EXCERPT_CHARS),
                day: publication(t, content).unwrap_or_default(),
                read: side.url(content),
                edit: editor.then(|| format!("/equipe/conteudo/{}", content.id.0)),
                color: note_color(index),
            })
            .collect(),
        pages: pages
            .into_iter()
            .map(|content| PageLink {
                title: content.draft.title.as_str().to_owned(),
                url: side.url(content),
            })
            .collect(),
        blocks: html(blocks),
    }
}

/// The texts of `blocks` as safe HTML, in their order.
fn html(blocks: &[Content]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| markdown_html(block.draft.text.as_str()))
        .collect()
}

/// The blocks of `place` for `patron`; none when they cannot be read, since a page still
/// works without them.
fn blocks_of(
    library: &dyn ContentLibrary,
    place: BlockPlace,
    patron: Option<PatronId>,
) -> Vec<Content> {
    // The error is the store's to log; the place is left empty.
    library.blocks(place, patron).unwrap_or_default()
}

async fn blocks(state: &AppState, place: BlockPlace, patron: Option<PatronId>) -> Vec<Content> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    tokio::task::spawn_blocking(move || blocks_of(&*library, place, patron))
        .await
        .unwrap_or_default()
}

/// The blocks every reader sees, read now.
fn site_blocks(library: &dyn ContentLibrary) -> SiteBlocks {
    let place = |place| html(&blocks_of(library, place, None));
    SiteBlocks {
        opac_footer: place(BlockPlace::OpacFooter),
        opac_sign_in: place(BlockPlace::OpacSignIn),
        staff_sign_in: place(BlockPlace::StaffSignIn),
    }
}

/// Reads again the blocks every page draws the same for everyone, so a change shows on
/// the next page.
pub(crate) fn load_site_blocks(i18n: &I18n, library: &dyn ContentLibrary) {
    i18n.set_site_blocks(site_blocks(library));
}

/// [`load_site_blocks`] off the async runtime, after a change.
pub(crate) async fn refresh_site_blocks(state: &AppState) {
    let Some(library) = state.contents.clone() else {
        return;
    };
    if let Ok(blocks) = tokio::task::spawn_blocking(move || site_blocks(&*library)).await {
        state.inner.i18n.set_site_blocks(blocks);
    }
}

/// The OPAC reader of this request: a signed-in patron sees their branch's contents.
fn opac_reader(state: &AppState, headers: &HeaderMap) -> ContentReader {
    ContentReader::Opac {
        patron: current_patron(state, headers).map(|session| session.identity.id),
    }
}

/// What the OPAC home shows of the news and pages (spec, items 11 and 14).
pub(crate) async fn opac_home(state: &AppState, headers: &HeaderMap) -> HomeContents {
    let reader = opac_reader(state, headers);
    let contents = visible(state, reader).await;
    let patron = match reader {
        ContentReader::Opac { patron } => patron,
        ContentReader::Staff => None,
    };
    let blocks = blocks(state, BlockPlace::OpacHome, patron).await;
    home(&state.inner.i18n, &contents, &blocks, Side::Opac, false)
}

/// What the staff home shows of the news and pages (spec, item 15).
pub(crate) async fn staff_home(state: &AppState, editor: bool) -> HomeContents {
    let contents = visible(state, ContentReader::Staff).await;
    let blocks = blocks(state, BlockPlace::StaffHome, None).await;
    home(&state.inner.i18n, &contents, &blocks, Side::Staff, editor)
}

fn read(t: &I18n, content: &Content, side: Side, editor: bool) -> ReadContent {
    ReadContent {
        title: content.draft.title.as_str().to_owned(),
        url: side.url(content),
        day: publication(t, content),
        html: markdown_html(content.draft.text.as_str()),
        edit: editor.then(|| format!("/equipe/conteudo/{}", content.id.0)),
    }
}

/// The content `id` of `kind` among `contents`; `None` gives 404 (spec, items 13 to 15).
fn find(contents: &[Content], kind: ContentKind, id: i64) -> Option<&Content> {
    contents
        .iter()
        .find(|content| content.id.0 == id && content.draft.dates.kind() == kind)
}

/// A page with a signed-in patron's branch in it is never stored by a cache.
fn opac_answer(state: &AppState, headers: &HeaderMap, page: Response) -> Response {
    if current_patron(state, headers).is_some() {
        no_store(page)
    } else {
        page
    }
}

/// `GET /news`: every published news item the reader may see (spec, item 13).
pub(crate) async fn opac_news_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let contents = visible(&state, opac_reader(&state, &headers)).await;
    let t = &state.inner.i18n;
    let news = contents
        .iter()
        .filter(|content| content.draft.dates.kind() == ContentKind::News)
        .map(|content| read(t, content, Side::Opac, false))
        .collect();
    let page = render(&OpacNewsList { t, news });
    opac_answer(&state, &headers, page)
}

async fn opac_one(state: &AppState, headers: &HeaderMap, kind: ContentKind, id: i64) -> Response {
    let contents = visible(state, opac_reader(state, headers)).await;
    let t = &state.inner.i18n;
    let Some(content) = find(&contents, kind, id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content = read(t, content, Side::Opac, false);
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

/// `GET /page/{id}`: one page (spec, item 14).
pub(crate) async fn opac_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    opac_one(&state, &headers, ContentKind::Page, id).await
}

async fn staff_one(state: &AppState, headers: &HeaderMap, kind: ContentKind, id: i64) -> Response {
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let editor = session.identity.can(Permission::NewsAndPages);
    let contents = visible(state, ContentReader::Staff).await;
    let t = &state.inner.i18n;
    match find(&contents, kind, id) {
        Some(content) => render(&StaffContentPage {
            t,
            content: read(t, content, Side::Staff, editor),
        }),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /equipe/noticia/{id}`: one news item for the staff (spec, item 15).
pub(crate) async fn staff_news(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    staff_one(&state, &headers, ContentKind::News, id).await
}

/// `GET /equipe/pagina/{id}`: one page for the staff (spec, item 15).
pub(crate) async fn staff_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    staff_one(&state, &headers, ContentKind::Page, id).await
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
                text: ContentText::new(text).unwrap(),
                audience: ContentAudience::Both,
                branch: None,
                position: None,
            },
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
        contents.push(content(8, ContentDates::Page, "Regras"));
        let t = I18n::portuguese().unwrap();
        let opac = home(&t, &contents, &[], Side::Opac, false);
        assert_eq!(opac.news.len(), BOARD_NEWS);
        assert_eq!(opac.news[0].read, "/news/1");
        assert_eq!(opac.news[0].excerpt, "Fechados.");
        assert_eq!(opac.news[0].day, "05/12/2026");
        assert_eq!(opac.news[0].edit, None);
        assert_eq!(opac.news[1].color, "note-blue");
        assert_eq!(opac.pages[0].url, "/page/8");
        let staff = home(&t, &contents, &[], Side::Staff, true);
        assert_eq!(staff.news[0].read, "/equipe/noticia/1");
        assert_eq!(staff.news[0].edit.as_deref(), Some("/equipe/conteudo/1"));
        assert_eq!(staff.pages[0].url, "/equipe/pagina/8");
    }

    #[test]
    fn a_content_is_found_only_by_its_kind() {
        let contents = [content(3, ContentDates::Page, "x")];
        assert!(find(&contents, ContentKind::Page, 3).is_some());
        assert!(find(&contents, ContentKind::News, 3).is_none());
        assert!(find(&contents, ContentKind::Page, 4).is_none());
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
