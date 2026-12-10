// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved searches of the staff listing (docs/specs/catalog/advanced-search.md, items 54
//! to 56): the strip's menu, the panel's "Save search" and the form it posts.

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::saved_searches::{SavedSearch, SavedSearchChange, SavedSearchId};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{FacetStrip, PanelSaving, SavedSearchLink};
use serde::Deserialize;

use crate::AppState;
use crate::facets::{Asked, STAFF_LISTING};
use crate::security::tokens_match;
use crate::staff::current_session;

/// Where the panel's form posts.
pub(crate) const SAVED_SEARCHES: &str = "/equipe/acervo/buscas";

/// The query parameter naming the saved search a page was opened from.
pub(crate) const SAVED_PARAM: &str = "saved";

/// The query parameter naming why the last change was refused.
const ERROR_PARAM: &str = "saved_error";

/// The refusals a page can be told about, as the address and Fluent name them.
const ERRORS: [(&str, &str); 4] = [
    ("name", "saved-search-error-name"),
    ("taken", "saved-search-error-taken"),
    ("address", "saved-search-error-address"),
    ("unknown", "saved-search-error-unknown"),
];

/// What the listing's address says of the saved searches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    /// The saved search the page was opened from.
    pub(crate) saved: Option<SavedSearchId>,
    /// Why the last change was refused, as a Fluent key.
    pub(crate) error_key: Option<&'static str>,
}

impl Shown {
    /// Reads `saved` and `saved_error`, the last of each winning.
    pub(crate) fn of(pairs: &[(String, String)]) -> Self {
        let last = |wanted: &str| {
            pairs
                .iter()
                .rev()
                .find(|(name, _)| name == wanted)
                .map(|(_, value)| value.as_str())
        };
        Self {
            saved: last(SAVED_PARAM)
                .and_then(|value| value.parse().ok())
                .map(SavedSearchId),
            error_key: last(ERROR_PARAM).and_then(|code| {
                ERRORS
                    .iter()
                    .find(|(name, _)| *name == code)
                    .map(|(_, key)| *key)
            }),
        }
    }
}

/// The search `asked` as address parameters, without the listing's path.
pub(crate) fn address(asked: &Asked<'_>) -> String {
    let url = asked.url();
    url.split_once('?')
        .map_or_else(String::new, |(_, address)| address.to_owned())
}

/// The listing with `address`'s parameters and the panel open, marked as opened from
/// `saved`, with `error` when a change was refused. Parameters that are not plain
/// address characters are dropped: only the listing's own form writes them.
fn listing(address: &str, saved: Option<SavedSearchId>, error: Option<&str>) -> String {
    let address = if address.bytes().all(|byte| byte.is_ascii_graphic()) {
        address
    } else {
        ""
    };
    let saved = saved.map_or_else(String::new, |saved| format!("&{SAVED_PARAM}={}", saved.0));
    let error = error.map_or_else(String::new, |error| format!("&{ERROR_PARAM}={error}"));
    format!("{STAFF_LISTING}?{address}&advanced=1{saved}{error}")
}

/// `strip` with the saved searches in its menu and, for a cataloguer, the panel's
/// "Save search" for the search shown.
pub(crate) fn fill(
    strip: &mut FacetStrip,
    searches: &[SavedSearch],
    shown: Shown,
    saving: Option<(&str, String)>,
) {
    let current = searches
        .iter()
        .find(|search| Some(search.id) == shown.saved);
    strip.searches = searches
        .iter()
        .map(|search| SavedSearchLink {
            name: search.name.clone(),
            url: listing(&search.address, Some(search.id), None),
            current: Some(search.id) == shown.saved,
        })
        .collect();
    if let (Some(panel), Some((csrf, address))) = (strip.panel.as_mut(), saving) {
        panel.saving = Some(PanelSaving {
            action: SAVED_SEARCHES,
            csrf: csrf.to_owned(),
            address,
            current: current.map(|search| (search.id.0, search.name.clone())),
            error_key: shown.error_key,
        });
    }
}

/// The page's strip with the saved searches, and "Save search" for the search shown when
/// a cataloguer asks for a full page.
pub(crate) fn with_searches(
    strip: &mut Option<FacetStrip>,
    searches: &[SavedSearch],
    pairs: &[(String, String)],
    asked: &Asked<'_>,
    saving_csrf: Option<&str>,
) {
    if let Some(strip) = strip.as_mut() {
        let saving = saving_csrf.map(|csrf| (csrf, address(asked)));
        fill(strip, searches, Shown::of(pairs), saving);
    }
}

/// The fields of the panel's "Save search" form.
#[derive(Debug, Deserialize)]
pub(crate) struct SavingFields {
    csrf: String,
    action: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    address: String,
    saved: Option<i64>,
}

impl SavingFields {
    /// The change the pressed button asks for; `None` for an unknown action or one that
    /// needs the open saved search without it.
    fn change(&self) -> Option<SavedSearchChange> {
        let saved = self.saved.map(SavedSearchId);
        Some(match self.action.as_str() {
            "create" => SavedSearchChange::Create {
                name: self.name.clone(),
                address: self.address.clone(),
            },
            "replace" => SavedSearchChange::Replace {
                search: saved?,
                address: self.address.clone(),
            },
            "rename" => SavedSearchChange::Rename {
                search: saved?,
                name: self.name.clone(),
            },
            "delete" => SavedSearchChange::Delete { search: saved? },
            _ => return None,
        })
    }
}

/// `POST /equipe/acervo/buscas`: a saved search created, updated, renamed or deleted;
/// back to the listing, opened from the search changed, or with why it was refused.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<SavingFields>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) || !session.identity.can(Permission::Cataloguing)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = fields.change() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let deleting = matches!(change, SavedSearchChange::Delete { .. });
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::SavedSearch(change))).await;
    let saved = fields.saved.map(SavedSearchId);
    match outcome {
        Ok(Ok(CatalogOutput::SavedSearchChanged(search))) => {
            let opened = (!deleting).then_some(search);
            Redirect::to(&listing(&fields.address, opened, None)).into_response()
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::SavedSearch(refusal)))) => {
            let code = refusal
                .message_key()
                .strip_prefix("saved-search-error-")
                .unwrap_or("unknown");
            Redirect::to(&listing(&fields.address, saved, Some(code))).into_response()
        }
        Ok(Ok(_) | Err(EditFailed::Refused(_))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response()
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_names_the_saved_search_and_a_known_refusal() {
        let pairs = |raw: &[(&str, &str)]| -> Vec<(String, String)> {
            raw.iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        assert_eq!(
            Shown::of(&pairs(&[("saved", "4"), ("saved_error", "taken")])),
            Shown {
                saved: Some(SavedSearchId(4)),
                error_key: Some("saved-search-error-taken"),
            }
        );
        assert_eq!(
            Shown::of(&pairs(&[("saved", "x"), ("saved_error", "<b>")])),
            Shown::default()
        );
        assert_eq!(
            listing("q=mar&f=genre:Poesia", Some(SavedSearchId(2)), None),
            "/equipe/acervo?q=mar&f=genre:Poesia&advanced=1&saved=2"
        );
        assert_eq!(
            listing("q=a\r\nLocation: x", None, Some("name")),
            "/equipe/acervo?&advanced=1&saved_error=name"
        );
    }
}
