// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of whoever asks (docs/specs/opac/language.md): the OPAC answers each
//! visitor in the offered language their browser prefers, and the staff interface always
//! in the library's.
//!
//! Every handler reads its texts from the state, so the language is chosen once, before
//! any of them: the same routes exist once for each language, over the same sessions,
//! settings and ports.

use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use elzevir_domain::language::{Language, OpacLanguages};
use elzevir_web_templates::I18n;
use tower::ServiceExt;

use crate::{AppState, Inner};

/// The texts of the interface in each language, and the languages the OPAC offers now.
#[derive(Clone)]
pub(crate) struct Languages {
    own: I18n,
    /// The other languages, each read when somebody first needs it: a library that offers
    /// one language does not pay for the memory of two.
    others: Arc<[(Language, OnceLock<Option<I18n>>)]>,
    offered: Arc<RwLock<OpacLanguages>>,
}

impl Languages {
    /// Every language of the interface, the library's `own` being the only one offered.
    pub(crate) fn of(own: I18n) -> Self {
        Self {
            offered: Arc::new(RwLock::new(OpacLanguages::only(own.language()))),
            others: Language::ALL
                .into_iter()
                .filter(|language| *language != own.language())
                .map(|language| (language, OnceLock::new()))
                .collect(),
            own,
        }
    }

    /// The texts in `language`, under the library's brand; `None` if they could not be
    /// read, which the tests of the texts rule out.
    fn texts(&self, language: Language) -> Option<&I18n> {
        let Some((_, texts)) = self.others.iter().find(|(other, _)| *other == language) else {
            return Some(&self.own);
        };
        texts
            .get_or_init(|| Some(I18n::of(language).ok()?.beside(&self.own)))
            .as_ref()
    }

    /// The texts already in use, the library's own first.
    pub(crate) fn in_use(&self) -> impl Iterator<Item = &I18n> {
        let others = self
            .others
            .iter()
            .filter_map(|(_, texts)| texts.get()?.as_ref());
        std::iter::once(&self.own).chain(others)
    }

    fn offered(&self) -> OpacLanguages {
        // A writer that panicked left a whole value behind: the next change replaces it.
        self.offered
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl AppState {
    /// Offers `languages` to the OPAC's visitors from the next request on
    /// (docs/specs/opac/language.md, item 1).
    pub fn offer_languages(&self, languages: OpacLanguages) {
        *self
            .languages
            .offered
            .write()
            .unwrap_or_else(PoisonError::into_inner) = languages;
    }

    /// This state, with its pages in `language`.
    fn speaking(&self, language: Language) -> Option<Self> {
        let mut state = self.clone();
        state.inner = Arc::new(Inner {
            i18n: self.languages.texts(language)?.clone(),
            shared: Arc::clone(&self.inner.shared),
        });
        Some(state)
    }
}

/// The routes of each language.
struct Answering {
    state: AppState,
    routes: fn(AppState) -> Router,
    /// In the library's own language, which the staff interface is in.
    own: Router,
    /// In the other languages, made when a visitor first reads one.
    others: Vec<(Language, OnceLock<Option<Router>>)>,
}

impl Answering {
    fn router(&self, language: Language) -> Router {
        self.others
            .iter()
            .find(|(other, _)| *other == language)
            .and_then(|(_, made)| {
                made.get_or_init(|| Some((self.routes)(self.state.speaking(language)?)))
                    .clone()
            })
            .unwrap_or_else(|| self.own.clone())
    }
}

/// `routes` in every language, each request going to the ones of its language.
pub(crate) fn answered(state: AppState, routes: fn(AppState) -> Router) -> Router {
    let answering = Answering {
        own: routes(state.clone()),
        others: state
            .languages
            .others
            .iter()
            .map(|(language, _)| (*language, OnceLock::new()))
            .collect(),
        routes,
        state,
    };
    Router::new()
        .fallback(answer)
        .with_state(Arc::new(answering))
}

/// Whether the address belongs to the staff interface, which is in the library's language
/// whoever asks (docs/specs/opac/language.md, item 6).
fn is_staff(path: &str) -> bool {
    path.strip_prefix("/equipe")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The value of `Accept-Language`, when it can be read.
fn accepted(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ACCEPT_LANGUAGE)?.to_str().ok()
}

async fn answer(State(answering): State<Arc<Answering>>, request: Request) -> Response {
    if is_staff(request.uri().path()) {
        return sent(answering.own.clone(), request).await;
    }
    let offered = answering.state.languages.offered();
    let language = offered.for_browser(accepted(request.headers()));
    let mut response = sent(answering.router(language), request).await;
    if offered.several() && is_page(&response) {
        let headers = response.headers_mut();
        headers.append(header::VARY, HeaderValue::from_static("Accept-Language"));
        headers.insert(
            header::CONTENT_LANGUAGE,
            HeaderValue::from_static(language.tag()),
        );
    }
    response
}

async fn sent(router: Router, request: Request) -> Response {
    match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

/// Whether the answer is a page or a part of one, the only answers with interface text.
fn is_page(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"))
}

#[cfg(test)]
mod tests {
    use super::is_staff;

    #[test]
    fn the_staff_interface_is_everything_under_its_address() {
        for path in ["/equipe", "/equipe/", "/equipe/leitores/1"] {
            assert!(is_staff(path), "{path}");
        }
        for path in ["/", "/equipes", "/conta", "/search", "/record/7"] {
            assert!(!is_staff(path), "{path}");
        }
    }
}
