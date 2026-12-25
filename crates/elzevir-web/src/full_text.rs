// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Full text by subscription" group of the appearance page, and the ways it opens on
//! the public pages (docs/specs/opac/full-text.md).

use std::sync::{Arc, PoisonError};

use axum::Router;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::full_text::{FullText, FullTextRefusal, Proxy, Resolver};
use elzevir_app::material::ContentKind;
use elzevir_web_templates::{FullTextGroup, FullTextKind, I18n, ResolverLink};

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::found_by::Told;
use crate::icons::content_badge;
use crate::security::tokens_match;

/// The address of the form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/aparencia/texto-completo", post(save))
}

impl AppState {
    /// The ways to the full text now.
    pub(crate) fn full_text(&self) -> Arc<FullText> {
        // A writer that panicked left a whole value behind: the next change replaces it.
        let kept = self.inner.full_text.read();
        Arc::clone(&kept.unwrap_or_else(PoisonError::into_inner))
    }

    /// Opens `full_text` from the next request on. The records kept as rendered are read
    /// again, since their links go the old way.
    pub(crate) fn open_full_text(&self, full_text: &FullText) {
        if *self.full_text() != *full_text {
            let kept = self.inner.full_text.write();
            *kept.unwrap_or_else(PoisonError::into_inner) = Arc::new(full_text.clone());
            self.inner.records.clear();
        }
    }

    /// The link that asks the institution's resolver for the record that `told` tells of
    /// (items 6 to 8).
    pub(crate) fn resolver_link(&self, t: &I18n, told: &Told) -> Option<ResolverLink> {
        let full_text = self.full_text();
        let resolver = full_text.resolver.as_ref()?;
        Some(ResolverLink {
            address: resolver.link(told.content(), told.keys())?,
            label: (resolver.label()).map_or_else(|| t.get("opac-full-text"), str::to_owned),
        })
    }
}

/// What was typed, or is kept, in the form.
#[derive(Debug, Clone, Default)]
pub(crate) struct Typed {
    proxy: String,
    sites: String,
    resolver: String,
    label: String,
    kinds: Vec<ContentKind>,
}

impl Typed {
    fn of(full_text: &FullText) -> Self {
        let (proxy, resolver) = (full_text.proxy.as_ref(), full_text.resolver.as_ref());
        let all = || ContentKind::all().to_vec();
        Self {
            proxy: proxy.map_or("", Proxy::address).to_owned(),
            sites: proxy.map_or_else(String::new, |proxy| proxy.sites().join("\n")),
            resolver: resolver.map_or("", Resolver::address).to_owned(),
            label: (resolver.and_then(Resolver::label))
                .unwrap_or_default()
                .to_owned(),
            kinds: resolver
                .and_then(Resolver::kinds)
                .map_or_else(all, <[_]>::to_vec),
        }
    }

    fn checked(&self) -> Result<FullText, FullTextRefusal> {
        Ok(FullText {
            proxy: Proxy::typed(&self.proxy, &self.sites)?,
            resolver: Resolver::typed(&self.resolver, &self.label, self.kinds.clone())?,
        })
    }
}

/// The group as the appearance page shows it: as `typed`, or as `kept`.
pub(crate) fn group(t: &I18n, typed: Option<Typed>, kept: &FullText) -> FullTextGroup {
    let typed = typed.unwrap_or_else(|| Typed::of(kept));
    FullTextGroup {
        kinds: ContentKind::all()
            .iter()
            .map(|&kind| FullTextKind {
                value: kind.name(),
                label: t.get(content_badge(kind).label_key),
                chosen: typed.kinds.contains(&kind),
            })
            .collect(),
        proxy: typed.proxy,
        sites: typed.sites,
        resolver: typed.resolver,
        label: typed.label,
    }
}

/// Why it was refused, in words.
fn reason(t: &I18n, refusal: &FullTextRefusal) -> String {
    match refusal {
        FullTextRefusal::ProxyAddress => t.get("appearance-full-text-proxy-error"),
        FullTextRefusal::NoSite => t.get("appearance-full-text-no-site"),
        FullTextRefusal::NoProxy => t.get("appearance-full-text-no-proxy"),
        FullTextRefusal::Site(line) => t.get_with("appearance-full-text-site-error", "line", line),
        FullTextRefusal::TooManySites => t.get("appearance-full-text-many-sites"),
        FullTextRefusal::ResolverAddress => t.get("appearance-full-text-resolver-error"),
        FullTextRefusal::Label => t.get("appearance-full-text-label-error"),
        FullTextRefusal::NoKind => t.get("appearance-full-text-no-kind"),
    }
}

/// `POST /equipe/admin/aparencia/texto-completo`: saves the proxy and the resolver
/// (item 10).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawForm(body): RawForm,
) -> Response {
    let Ok(fields) = serde_urlencoded::from_bytes::<Vec<(String, String)>>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (mut typed, mut token, mut row_version) = (Typed::default(), String::new(), 0);
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => token = value,
            // A version that is no number is of no page: the store finds it stale.
            "row_version" => row_version = value.parse().unwrap_or(0),
            "proxy" => typed.proxy = value,
            "sites" => typed.sites = value,
            "resolver" => typed.resolver = value,
            "label" => typed.label = value,
            "kind" => typed.kinds.extend(ContentKind::from_name(&value)),
            _ => {}
        }
    }
    if !tokens_match(&session.csrf, &token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let checked = typed.checked();
    let shown = Shown {
        row_version,
        full_text: Some(typed),
        ..Shown::of(&appearance)
    };
    let full_text = match checked {
        Ok(full_text) => full_text,
        Err(refusal) => {
            let message = reason(&state.inner.i18n, &refusal);
            let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, message));
            return page(&state, &session, &appearance, Some(shown), None, refused).await;
        }
    };
    let command = AppearanceCommand::FullText {
        full_text,
        row_version,
    };
    after(
        &state,
        &session,
        &settings,
        command,
        Some(shown),
        "texto-completo",
    )
    .await
}
