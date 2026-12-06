// SPDX-License-Identifier: GPL-3.0-or-later
//! The public catalog pages: search and record (docs/specs/opac/search-and-record.md).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use elzevir_app::catalog::{CatalogReader, CodeLists, ItemStatus, ItemView, Movement};
use elzevir_app::listing::FamilyHead;
use elzevir_app::opac::{self, RecordPage, ResultsPage};
use elzevir_app::search::SearchIndex;
use elzevir_domain::catalog::{InstanceId, NoteKind, WorkId};
use elzevir_web_templates::{
    FamilyLine, I18n, IconText, ItemLine, OpacHome, OpacNotFound, OpacRecord, OpacRecordBody,
    OpacResults, RecentCard, ResultLine,
};
use serde::Deserialize;

use crate::catalog::family_line;
use crate::icons::{agent_icon, material_badges, signal_icon, subject_icon};
use crate::patrons::shown;
use crate::{AppState, render};

/// Record bodies kept at most; past this the cache starts over. A body is a few kilobytes,
/// so the cache stays in the tens of megabytes.
const RECORD_CACHE_ENTRIES: usize = 10_000;

/// What the OPAC reads: the catalog and the search index. Neither reaches patrons or loans.
#[derive(Clone)]
pub struct OpacPorts {
    /// The catalog.
    pub catalog: Arc<dyn CatalogReader>,
    /// The full-text index.
    pub index: Arc<dyn SearchIndex>,
}

/// A rendered record: its title, for `<title>`, and its body.
pub(crate) struct RenderedRecord {
    title: String,
    /// Its Work, and the fields its canvas block shows.
    work: WorkId,
    work_fields: String,
    /// The fields of its own Instance's canvas block.
    edition_fields: String,
    /// The family the record belonged to when rendered, for the canvas. Should the Work
    /// have moved into or out of a Hub since, that family no longer holds the record and
    /// the canvas is left out until the record is rendered again.
    head: FamilyHead,
}

/// Rendered records, by Instance, with the record version they were rendered for. A body
/// is valid until the version changes, so a hit costs one small query instead of reading
/// and rendering the record again.
#[derive(Default)]
pub(crate) struct RecordCache {
    bodies: Mutex<HashMap<i64, (i64, Arc<RenderedRecord>)>>,
}

impl RecordCache {
    /// Forgets every body: something every record shows, such as the name of a code,
    /// changed without changing any record's version.
    pub(crate) fn clear(&self) {
        self.bodies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn get(&self, instance: InstanceId, version: i64) -> Option<Arc<RenderedRecord>> {
        let bodies = self.bodies.lock().unwrap_or_else(PoisonError::into_inner);
        bodies
            .get(&instance.0)
            .filter(|(cached, _)| *cached == version)
            .map(|(_, body)| Arc::clone(body))
    }

    fn put(&self, instance: InstanceId, version: i64, body: Arc<RenderedRecord>) {
        // A poisoned lock only means another request panicked while holding it; the map
        // itself is still whole.
        let mut bodies = self.bodies.lock().unwrap_or_else(PoisonError::into_inner);
        if bodies.len() >= RECORD_CACHE_ENTRIES && !bodies.contains_key(&instance.0) {
            bodies.clear();
        }
        bodies.insert(instance.0, (version, body));
    }
}

/// `GET /`: the home page, with the notice board, the Instances catalogued last and the
/// patron sign-in (a placeholder until task 3.10).
pub(crate) async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ports = state.inner.opac.clone();
    let read = tokio::task::spawn_blocking(move || opac::recent(&*ports.catalog)).await;
    // The strip is an extra: when the catalog cannot be read, the page still offers search.
    let recent = match read {
        Ok(Ok(recent)) => recent,
        Ok(Err(_)) | Err(_) => Vec::new(),
    };
    let shown = crate::contents_shown::opac_home(&state, &headers).await;
    let notes = crate::board::opac_cards(&state, shown.news.len()).await;
    let (panel, csrf) = crate::patron_login::panel(&state, &headers);
    let page = render(&OpacHome {
        repository: state.repository.is_some(),
        t: &state.inner.i18n,
        notes,
        news: shown.news,
        pages: shown.pages,
        recent: recent
            .into_iter()
            .map(|instance| RecentCard {
                id: instance.id.0,
                title: instance.title,
                contributor: instance.contributor,
                date: instance.date,
                call_number: instance.call_number,
            })
            .collect(),
        panel,
    });
    crate::patron_login::with_panel_cookie(&state, page, csrf.as_deref())
}

/// Query string of `/search`.
#[derive(Deserialize)]
pub(crate) struct SearchParams {
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: Option<String>,
}

/// `GET /search?q=&page=`: the whole page, or only the result list for an HTMX request.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Response {
    // A page that is not a number is read as the first one.
    let page = params
        .page
        .and_then(|page| page.parse::<usize>().ok())
        .unwrap_or(1);
    let ports = state.inner.opac.clone();
    let found = tokio::task::spawn_blocking(move || {
        opac::search(&*ports.index, &*ports.catalog, &params.q, page)
    })
    .await;
    let Ok(Ok(results)) = found else {
        return unavailable();
    };
    let page = results_page(&state, &results);
    if headers.contains_key("hx-request") {
        match page.as_results().render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => unavailable(),
        }
    } else {
        render(&page)
    }
}

fn results_page<'a>(state: &'a AppState, results: &'a ResultsPage) -> OpacResults<'a> {
    let rows = results
        .rows
        .iter()
        .map(|row| ResultLine {
            instance: row.hit.instance.0,
            title: row.hit.title.clone(),
            contributor: row.hit.main_contributor.clone(),
            date: row.hit.date.clone(),
            material: material_badges(row.hit.material),
            call_number: row.hit.call_number.clone(),
            items: row.items,
            available: row.available,
        })
        .collect();
    OpacResults {
        t: &state.inner.i18n,
        query: &results.query,
        total: results.total,
        page: results.page,
        has_next: results.has_next,
        rows,
    }
}

/// `GET /record/{id}`.
pub(crate) async fn record(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return not_found(&state);
    };
    let worker_state = state.clone();
    let rendered = tokio::task::spawn_blocking(move || {
        let Some((record, items, family)) = rendered_record(&worker_state, id)? else {
            return Ok(None);
        };
        let deposit = worker_state
            .repository
            .as_ref()
            .and_then(|repo| repo.port.for_instance(id).ok().flatten());
        Ok::<_, ()>(Some((record, items, family, deposit)))
    })
    .await;
    match rendered {
        Ok(Ok(Some((record, items, family, deposit)))) => render(&OpacRecord {
            t: &state.inner.i18n,
            title: &record.title,
            work_id: record.work.0,
            work_fields: &record.work_fields,
            edition_fields: &record.edition_fields,
            id: id.0,
            deposit_url: deposit.map(|d| format!("/repository/{:032x}", d.0)),
            // The same link for everyone: the hold page asks who is signed in.
            hold_url: (state.accounts.is_some() && state.loans.is_some() && !items.is_empty())
                .then(|| format!("/conta/reservar/{}", id.0)),
            items,
            family,
        }),
        Ok(Ok(None)) => not_found(&state),
        _ => unavailable(),
    }
}

/// A record's body, its Items and its family's canvas as shown now.
type Shown = (Arc<RenderedRecord>, Vec<ItemLine>, Option<FamilyLine>);

/// The record from the cache when its version has not changed, or read and rendered, with
/// its Items and its family's canvas read now: other Instances and Items of the family
/// change without this record's version. `Err` when the catalog or the template failed.
fn rendered_record(state: &AppState, id: InstanceId) -> Result<Option<Shown>, ()> {
    let catalog = &*state.inner.opac.catalog;
    let cache = &state.inner.records;
    // The version is read before the record: if the record changes in between, the newer
    // body is kept under the older version and simply rendered again next time.
    let Some(version) = catalog.record_version(id).map_err(drop)? else {
        return Ok(None);
    };
    let codes = catalog.codes().map_err(drop)?;
    let t = &state.inner.i18n;
    let lines = |items: &[ItemView]| -> Vec<ItemLine> {
        items
            .iter()
            .map(|item| item_line(t, item, &codes))
            .collect()
    };
    let canvas = |head: FamilyHead| -> Result<Option<FamilyLine>, ()> {
        let listing = &*state.inner.staff_ports.listing;
        let row = opac::family(listing, head, id).map_err(drop)?;
        Ok(row.map(|row| family_line(&row, &codes, t)))
    };
    if let Some(record) = cache.get(id, version) {
        let items = catalog.items(id).map_err(drop)?;
        let family = canvas(record.head)?;
        return Ok(Some((record, lines(&items), family)));
    }
    let Some(page) = opac::record(catalog, id).map_err(drop)? else {
        return Ok(None);
    };
    let body = record_body(state, &page);
    let work_fields = body.as_work().render().map_err(drop)?;
    let edition_fields = body.as_edition().render().map_err(drop)?;
    let head = opac::head_of(&page.instance);
    let record = Arc::new(RenderedRecord {
        title: page.instance.title.clone(),
        work: page.instance.work,
        work_fields,
        edition_fields,
        head,
    });
    cache.put(id, version, Arc::clone(&record));
    let family = canvas(head)?;
    Ok(Some((record, lines(&page.items), family)))
}

fn record_body<'a>(state: &'a AppState, page: &'a RecordPage) -> OpacRecordBody<'a> {
    let instance = &page.instance;
    let publisher = match (&instance.publisher, &instance.date) {
        (Some(publisher), Some(date)) => Some(format!("{publisher}, {date}")),
        (Some(only), None) | (None, Some(only)) => Some(only.clone()),
        (None, None) => None,
    };
    // The imprint as the staff card writes it: "Place : Publisher, Date".
    let publication = match (&instance.place, publisher) {
        (Some(place), Some(rest)) => Some(format!("{place} : {rest}")),
        (Some(place), None) => Some(place.clone()),
        (None, rest) => rest,
    };
    OpacRecordBody {
        t: &state.inner.i18n,
        title: &instance.title,
        other_titles: instance.other_titles.iter().map(String::as_str).collect(),
        contributors: instance
            .contributors
            .iter()
            .map(|(kind, name)| IconText {
                icon: agent_icon(*kind),
                text: name,
            })
            .collect(),
        genres: instance.genres.iter().map(String::as_str).collect(),
        material: material_badges(instance.material),
        publication,
        classification: instance.classification.as_deref(),
        subjects: instance
            .subjects
            .iter()
            .map(|(kind, term)| IconText {
                icon: subject_icon(*kind),
                text: term,
            })
            .collect(),
        series: instance.series.as_deref(),
        identifiers: instance
            .identifiers
            .iter()
            .map(|(_, value)| &**value)
            .collect(),
        languages: instance.languages.iter().map(String::as_str).collect(),
        summary: instance.summary.as_deref(),
        audience: instance.audience.as_deref(),
        notes: notes(&instance.notes, |kind| kind != NoteKind::Contents)
            .into_iter()
            .chain(instance.typed_notes.iter().map(String::as_str))
            .collect(),
        contents: notes(&instance.notes, |kind| kind == NoteKind::Contents),
    }
}

/// The texts of the notes whose kind passes `keep`, in order.
fn notes(notes: &[(NoteKind, String)], keep: impl Fn(NoteKind) -> bool) -> Vec<&str> {
    notes
        .iter()
        .filter(|(kind, _)| keep(*kind))
        .map(|(_, text)| text.as_str())
        .collect()
}

/// One Item, with names in place of codes (exemplares.md, item 29).
fn item_line(t: &I18n, item: &ItemView, codes: &CodeLists) -> ItemLine {
    let state = item.state();
    // The staff card's signal, except that a lost Item reads as lost, as its status
    // text does, even while on loan.
    let shelf = if item.status.lost == 0 {
        item.signal()
    } else {
        item.status.signal()
    };
    ItemLine {
        branch: codes.branch(item.home_branch).to_owned(),
        location: item.location.map(|id| codes.location(id).to_owned()),
        call_number: item.call_number.clone(),
        available: state.is_available(),
        status: status_text(t, item),
        icon: signal_icon(shelf),
        signal: crate::catalog::signal(shelf).0,
    }
}

/// An Item's status as the public reads it: lost first, then where it is in circulation
/// (on loan with its due day, in transit, on the hold shelf), then the gravest status
/// number; never who has it (busca-e-registro.md, item 7).
///
/// Koha: the order of `item-status.inc` in the OPAC.
fn status_text(t: &I18n, item: &ItemView) -> String {
    if item.status.lost != 0 {
        return t.get(status_key(item.status));
    }
    match (item.due, item.movement) {
        (Some(due), _) => t.get_with("item-status-on-loan", "date", &shown(t, due)),
        (None, Movement::InTransit) => t.get("item-status-in-transit"),
        (None, Movement::OnHoldShelf) => t.get("item-status-on-hold"),
        (None, Movement::Shelved) => t.get(status_key(item.status)),
    }
}

/// The message key of an Item's status: the gravest one set, or available.
pub(crate) const fn status_key(status: ItemStatus) -> &'static str {
    if status.lost != 0 {
        "item-status-lost"
    } else if status.withdrawn != 0 {
        "item-status-withdrawn"
    } else if status.damaged != 0 {
        "item-status-damaged"
    } else if status.restricted != 0 {
        "item-status-restricted"
    } else if status.not_for_loan != 0 {
        "item-status-not-for-loan"
    } else {
        "item-status-available"
    }
}

pub(crate) fn not_found(state: &AppState) -> Response {
    let page = OpacNotFound {
        t: &state.inner.i18n,
    };
    match page.render() {
        Ok(html) => (StatusCode::NOT_FOUND, Html(html)).into_response(),
        Err(_) => unavailable(),
    }
}

/// The catalog or the index failed: answer 503 without details for the visitor.
pub(crate) fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_has_a_message() {
        let t = I18n::english().unwrap();
        let statuses = [
            ItemStatus::default(),
            ItemStatus {
                lost: 1,
                ..ItemStatus::default()
            },
            ItemStatus {
                withdrawn: 1,
                ..ItemStatus::default()
            },
            ItemStatus {
                damaged: 1,
                ..ItemStatus::default()
            },
            ItemStatus {
                restricted: 1,
                ..ItemStatus::default()
            },
            ItemStatus {
                not_for_loan: 1,
                ..ItemStatus::default()
            },
        ];
        let keys: std::collections::BTreeSet<_> = statuses.into_iter().map(status_key).collect();
        assert_eq!(keys.len(), statuses.len());
        for key in keys {
            assert!(t.has(key), "{key}");
        }
    }
}
