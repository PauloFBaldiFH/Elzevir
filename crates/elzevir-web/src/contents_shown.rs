// SPDX-License-Identifier: GPL-3.0-or-later
//! The news and pages as readers see them: on the boards of both homes and on pages of
//! their own (docs/specs/interface/news-and-pages.md, items 11 to 16).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::contents::{
    BOARD_NEWS, Content, ContentDates, ContentKind, ContentReader, EXCERPT_CHARS,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, NewsCard, OpacContentPage, OpacNewsList, PageLink, ReadContent, StaffContentPage,
    markdown_excerpt, markdown_html, note_color,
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
        ContentDates::Page => None,
    }
}

/// The board's news and the pages of `contents`, which are in display order.
fn home(t: &I18n, contents: &[Content], side: Side, editor: bool) -> HomeContents {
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
    let contents = visible(state, opac_reader(state, headers)).await;
    home(&state.inner.i18n, &contents, Side::Opac, false)
}

/// What the staff home shows of the news and pages (spec, item 15).
pub(crate) async fn staff_home(state: &AppState, editor: bool) -> HomeContents {
    let contents = visible(state, ContentReader::Staff).await;
    home(&state.inner.i18n, &contents, Side::Staff, editor)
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
        let opac = home(&t, &contents, Side::Opac, false);
        assert_eq!(opac.news.len(), BOARD_NEWS);
        assert_eq!(opac.news[0].read, "/news/1");
        assert_eq!(opac.news[0].excerpt, "Fechados.");
        assert_eq!(opac.news[0].day, "05/12/2026");
        assert_eq!(opac.news[0].edit, None);
        assert_eq!(opac.news[1].color, "note-blue");
        assert_eq!(opac.pages[0].url, "/page/8");
        let staff = home(&t, &contents, Side::Staff, true);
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
