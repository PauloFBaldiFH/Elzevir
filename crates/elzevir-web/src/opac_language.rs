// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of whoever asks (docs/specs/opac/language.md): the OPAC answers each
//! visitor in the offered language they chose, or else the one their browser prefers, and
//! the staff interface each account in the one it chose, or else in the library's.
//!
//! Every handler reads its texts from the state, so the language is chosen once, before
//! any of them: the same routes exist once for each language, over the same sessions,
//! settings and ports.

use std::sync::{Arc, OnceLock};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Router};
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::written_forms::WrittenForms;
use elzevir_web_templates::{I18n, LanguagesOffered};
use serde::Deserialize;
use tower::ServiceExt;

use crate::staff::{cookie, set_cookie};
use crate::{AppState, Inner};

/// The cookie that remembers the language a visitor chose (item 14). It holds the tag of a
/// language and nothing of the visitor.
const LANGUAGE_COOKIE: &str = "elzevir_language";

/// How long the choice is remembered after it was last made: a year.
const REMEMBERED_SECONDS: u32 = 365 * 24 * 60 * 60;

/// The part of an address that names the language to read it in (item 12).
const PARAMETER: &str = "idioma";

/// The texts of the interface in each language. Which of them the OPAC offers now is kept
/// with what every page shows of the library ([`I18n::languages_offered`]).
#[derive(Clone)]
pub(crate) struct Languages {
    own: I18n,
    /// The other languages, each read when somebody first needs it: a library that offers
    /// one language does not pay for the memory of two.
    others: Arc<[(Language, OnceLock<Option<I18n>>)]>,
}

impl Languages {
    /// Every language of the interface, the library's `own` being the only one offered.
    pub(crate) fn of(own: I18n) -> Self {
        Self {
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
        self.own.languages_offered().languages
    }
}

impl AppState {
    /// Offers `languages` to the OPAC's visitors from the next request on
    /// (docs/specs/opac/language.md, item 1); `None` is the library's own alone.
    pub fn offer_languages(&self, languages: Option<OpacLanguages>, selector: LanguageSelector) {
        let own = &self.languages.own;
        own.set_languages_offered(LanguagesOffered {
            languages: languages.unwrap_or_else(|| OpacLanguages::only(own.language())),
            selector,
        });
    }

    /// Writes dates, times and amounts as `forms` says from the next request on
    /// (docs/specs/opac/written-forms.md, item 1). The records kept as rendered are read
    /// again, since what they say is written the old way.
    pub(crate) fn show_forms(&self, forms: WrittenForms) {
        let own = &self.languages.own;
        if own.forms() != forms {
            own.set_forms(forms);
            self.inner.records.clear();
        }
    }

    /// The languages a content may also be written in: the ones the OPAC offers now but the
    /// library's own (docs/specs/opac/language.md, item 16).
    pub(crate) fn other_languages(&self) -> Vec<Language> {
        let own = self.languages.own.language();
        self.languages
            .offered()
            .iter()
            .filter(|language| *language != own)
            .collect()
    }

    /// The library's own language.
    pub(crate) const fn library_language(&self) -> Language {
        self.languages.own.language()
    }

    /// The library's own texts, under its brand and its forms of dates and amounts as they
    /// stand at each moment: whoever sends notices writes with them.
    #[must_use]
    pub fn texts(&self) -> I18n {
        self.languages.own.clone()
    }

    /// The library's own texts, for what leaves the staff interface: a paper for a patron, a
    /// letter to a vendor. The account that prints or sends it may read another language
    /// (docs/specs/interface/account-preferences.md, item 28).
    pub(crate) const fn library_texts(&self) -> &I18n {
        &self.languages.own
    }

    /// The interface texts in `language`; the library's when they could not be read.
    pub(crate) fn texts_in(&self, language: Language) -> &I18n {
        self.languages
            .texts(language)
            .unwrap_or(&self.languages.own)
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
    /// In the library's own language, which the staff interface starts in.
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

/// Whether the address belongs to the staff interface, which is in the language of the
/// account, or else in the library's (docs/specs/opac/language.md, item 6).
fn is_staff(path: &str) -> bool {
    path.strip_prefix("/equipe")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The value of `Accept-Language`, when it can be read.
fn accepted(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ACCEPT_LANGUAGE)?.to_str().ok()
}

/// The offered language the address names (item 12).
fn named(uri: &Uri, offered: &OpacLanguages) -> Option<Language> {
    // A tag has only letters and a hyphen, so nothing in it is ever escaped.
    uri.query()?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == PARAMETER)
        .and_then(|(_, tag)| offered.chosen(tag))
}

/// Remembers `language` in the visitor's browser (item 14).
fn remember(state: &AppState, response: &mut Response, language: Language) {
    let secure = if state.inner.config.secure_cookies {
        "; Secure"
    } else {
        ""
    };
    let tag = language.tag();
    set_cookie(
        response,
        &format!(
            "{LANGUAGE_COOKIE}={tag}; Path=/; HttpOnly; SameSite=Lax; \
             Max-Age={REMEMBERED_SECONDS}{secure}"
        ),
    );
}

/// The language chosen in the bar or at the foot of a page.
#[derive(Deserialize)]
pub(crate) struct Choice {
    #[serde(default)]
    idioma: String,
}

/// `POST /idioma`: remembers the language chosen and shows the page it was chosen on
/// again (item 13). One the library no longer offers only shows the page again.
///
/// Koha: `opac/opac-changelanguage.pl`.
pub(crate) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(choice): Form<Choice>,
) -> Response {
    let mut response = Redirect::to(&page_left(&headers)).into_response();
    if let Some(language) = state.languages.offered().chosen(&choice.idioma) {
        remember(&state, &mut response, language);
    }
    response
}

/// The address of the page the visitor was on, without the language it may name; the home
/// when the browser does not say. Only the path and the query of `Referer` are read, so it
/// never leads out of this server.
///
/// Koha: `Koha::Util::Navigation::local_referer`.
fn page_left(headers: &HeaderMap) -> String {
    let home = || "/".to_owned();
    let Some(from) = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok()?.parse::<Uri>().ok())
    else {
        return home();
    };
    let path = from.path();
    // `//host` would be read as another server's address.
    if !path.starts_with('/') || path.starts_with("//") {
        return home();
    }
    let kept: Vec<&str> = from
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| {
            !pair.is_empty() && pair.split('=').next().is_some_and(|name| name != PARAMETER)
        })
        .collect();
    if kept.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

async fn answer(State(answering): State<Arc<Answering>>, request: Request) -> Response {
    if is_staff(request.uri().path()) {
        let language = crate::staff_preferences::language_of(&answering.state, request.headers());
        let router = language.map_or_else(|| answering.own.clone(), |one| answering.router(one));
        return sent(router, request).await;
    }
    let offered = answering.state.languages.offered();
    if !offered.several() {
        return sent(answering.router(offered.first()), request).await;
    }
    let named = named(request.uri(), &offered);
    let language = named
        .or_else(|| offered.chosen(&cookie(request.headers(), LANGUAGE_COOKIE)?))
        .unwrap_or_else(|| offered.for_browser(accepted(request.headers())));
    let read = request.method() == Method::GET;
    let mut response = sent(answering.router(language), request).await;
    if is_page(&response) {
        let headers = response.headers_mut();
        headers.append(
            header::VARY,
            HeaderValue::from_static("Accept-Language, Cookie"),
        );
        headers.insert(
            header::CONTENT_LANGUAGE,
            HeaderValue::from_static(language.tag()),
        );
        // The parts a script asks for next name no language, and neither do the links.
        if read && let Some(language) = named {
            remember(&answering.state, &mut response, language);
        }
    }
    response
}

async fn sent(router: Router, request: Request) -> Response {
    match router.oneshot(request).await {
        Ok(response) => crate::modules::without_methods(response),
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
    use axum::http::{HeaderMap, header};

    use super::{is_staff, page_left};

    #[test]
    fn the_page_left_is_always_one_of_this_server_and_names_no_language() {
        for (from, back) in [
            (Some("https://library.example/record/7"), "/record/7"),
            (
                Some("http://127.0.0.1:8080/search?q=a%26b&idioma=en&page=2"),
                "/search?q=a%26b&page=2",
            ),
            (Some("https://library.example/?idioma=pt-BR"), "/"),
            (Some("https://library.example"), "/"),
            (Some("https://library.example//evil.example/x"), "/"),
            (Some("javascript:alert(1)"), "/"),
            (Some("not an address"), "/"),
            (None, "/"),
        ] {
            let mut headers = HeaderMap::new();
            if let Some(from) = from {
                headers.insert(header::REFERER, from.parse().unwrap());
            }
            assert_eq!(page_left(&headers), back, "{from:?}");
        }
    }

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
