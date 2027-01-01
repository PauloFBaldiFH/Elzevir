// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers of a whole search of the Items beside the ones the profiles give them,
//! read in parts (docs/specs/catalog/call-number.md, section 42). Nothing is written.
use std::io;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::call_number::Classed;
use elzevir_app::item_list::{ItemList, ListKind};
use elzevir_app::items_found::part_of;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{CallAuditScheme, StaffCallAuditWhole, url_encode};

use super::{Audit, cells, counts, heading, read, rows, shown};
use crate::catalog::CatalogParams;
use crate::csv_file::{CsvFile, csv_response};
use crate::facets::{Asked, STAFF_ITEMS};
use crate::inventory::session_of;
use crate::item_batches::number;
use crate::items_found::{AUDIT, lists_items};
use crate::{AppState, render};

/// How many Items one request reads: about a second of work on a small computer, and what
/// [`ItemList`] takes.
const PART: usize = 1000;

const PROFILE_PARAM: &str = "perfil";
const SCHEME_PARAM: &str = "esquema";
const SHOW_PARAM: &str = "resultado";
const AFTER_PARAM: &str = "apos";
const FORMAT_PARAM: &str = "formato";

/// What is asked beside the search.
#[derive(Clone)]
struct Choice {
    pairs: Vec<(String, String)>,
    profile: String,
    classed: Option<Classed>,
    show: String,
}

impl Choice {
    fn of(pairs: Vec<(String, String)>) -> Self {
        Self {
            profile: last(&pairs, PROFILE_PARAM).to_owned(),
            classed: Classed::from_code(last(&pairs, SCHEME_PARAM)),
            show: last(&pairs, SHOW_PARAM).to_owned(),
            pairs,
        }
    }

    /// The code of the scheme, or nothing for every record.
    fn scheme(&self) -> &'static str {
        self.classed.map_or("", Classed::code)
    }
}

fn last<'a>(pairs: &'a [(String, String)], name: &str) -> &'a str {
    let pair = pairs.iter().rev().find(|(key, _)| key == name);
    pair.map_or("", |(_, value)| value)
}

/// A part of the search beside its profiles.
struct Part {
    params: CatalogParams,
    /// How many Items were read, compared or not.
    read: usize,
    /// How many are left after this part.
    left: usize,
    /// The last Item read, when there are more.
    after: Option<ItemId>,
    audit: Audit,
}

/// Reads the part after the Item `after`, in a turn of the searches.
async fn part(state: &AppState, choice: &Choice, after: ItemId) -> Option<Part> {
    let (reading, choice) = (state.clone(), choice.clone());
    let items = state.items_found.clone()?;
    let slot = state.search_slot().await;
    let work = move || {
        let _slot = slot;
        let params = CatalogParams::from_pairs(&choice.pairs, reading.has_repository())
            .narrowed(&reading)
            .ok()?;
        let index = &*reading.inner.opac.index;
        let found = part_of(index, &*items, &params.asked(), after, PART).ok()?;
        let numbers: Vec<String> = found.items.iter().map(|id| id.0.to_string()).collect();
        // A list is never empty, a search may be.
        let list = ItemList::read(ListKind::ItemNumbers, &numbers.join("\n")).ok();
        let audit = read(&reading, list.as_ref(), &choice.profile, choice.classed).ok()?;
        let left = found.left.saturating_sub(numbers.len());
        Some(Part {
            params,
            read: numbers.len(),
            left,
            after: found.items.last().copied().filter(|_| left > 0),
            audit,
        })
    };
    tokio::task::spawn_blocking(work).await.ok().flatten()
}

/// `GET /equipe/acervo/exemplares/conferencia`: a part of the search beside its profiles, or
/// all of it as a file.
pub(crate) async fn whole(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !lists_items(&state, &session) || state.catalog_settings.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let is_file = last(&pairs, FORMAT_PARAM) == "csv";
    let after = ItemId(last(&pairs, AFTER_PARAM).parse().unwrap_or(0));
    let choice = Choice::of(pairs);
    if is_file {
        return file(state, choice);
    }
    let Some(part) = part(&state, &choice, after).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let titles = part.params.listing();
    let at = |path| Asked { path, ..titles };
    let search = at(AUDIT).url();
    let compared = format!(
        "{search}&{PROFILE_PARAM}={}&{SCHEME_PARAM}={}",
        url_encode(&choice.profile),
        choice.scheme()
    );
    let here = format!("{compared}&{SHOW_PARAM}={}", url_encode(&choice.show));
    let mut kept = titles.kept();
    kept.push(("q".to_owned(), titles.query.to_owned()));
    render(&StaffCallAuditWhole {
        t,
        csrf: &session.csrf,
        kept,
        list_url: at(STAFF_ITEMS).url(),
        file_url: format!("{here}&{FORMAT_PARAM}=csv"),
        next: part
            .after
            .map(|item| format!("{here}&{AFTER_PARAM}={}", item.0)),
        show_url: format!("{compared}&{SHOW_PARAM}="),
        profile: choice.profile.clone(),
        schemes: Classed::ALL
            .into_iter()
            .map(|scheme| CallAuditScheme {
                code: scheme.code(),
                label: t.get(&format!("call-audit-scheme-{}", scheme.code())),
                chosen: choice.classed == Some(scheme),
            })
            .collect(),
        read: number(part.read),
        left: number(part.left),
        later: after.0 > 0,
        counts: counts(t, &part.audit.lines, &choice.show),
        rows: rows(t, &part.audit.lines, &choice.show),
        names: part.audit.names,
        pin: part.audit.pin,
    })
}

/// The whole search as a file, one part for each time the reader asks for more: a download
/// that is stopped stops the reading.
fn file(state: AppState, choice: Choice) -> Response {
    let t = &state.inner.i18n;
    let (name, first) = (t.get("call-audit-file"), CsvFile::new(t, &heading(t)));
    let parts = futures_util::stream::try_unfold(
        (Some(ItemId(0)), first),
        move |(after, mut file): (Option<ItemId>, CsvFile)| {
            let (state, choice) = (state.clone(), choice.clone());
            async move {
                let Some(after) = after else {
                    return Ok(None);
                };
                let unread = || io::Error::other("catalog unavailable");
                let part = part(&state, &choice, after).await.ok_or_else(unread)?;
                let t = &state.inner.i18n;
                for line in shown(&part.audit.lines, &choice.show) {
                    file.line(&cells(t, line));
                }
                Ok::<_, io::Error>(Some((file.take(), (part.after, file))))
            }
        },
    );
    csv_response(&name, Body::from_stream(parts))
}
