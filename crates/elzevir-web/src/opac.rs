// SPDX-License-Identifier: GPL-3.0-or-later
//! The public catalog pages: search and record (docs/specs/opac/search-and-record.md).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use elzevir_app::advanced_search::Rows;
use elzevir_app::catalog::{CatalogReader, CodeLists, ItemStatus, ItemView, Movement};
use elzevir_app::covers::ShownCover;
use elzevir_app::field_search::FieldQuery;
use elzevir_app::listing::FamilyHead;
use elzevir_app::opac::{
    self, CollectionValue, OpacScope, OpacSearch, RecordPage, Refined, ResultsPage,
};
use elzevir_app::repository::{
    DepositPage, DigitalCollectionId, DiscoveryReader, FileRole, viewable_inline,
};
use elzevir_app::search::{Facet, Filter, SearchIndex, Sort, YearRange, file_format};
use elzevir_domain::catalog::{InstanceId, NoteKind, WorkId};
use elzevir_web_templates::{
    ActiveFilter, CoverLink, DigitalFile, FacetLink, FamilyLine, I18n, IconText, ItemLine,
    OpacHome, OpacNotFound, OpacRecord, OpacRecordBody, OpacResults, RecentCard, ResultLine,
    url_encode,
};

use crate::catalog::family_line;
use crate::facets::{self, FILTER_PARAM};
use crate::icons::{agent_icon, file_format_badge, material_badges, signal_icon, subject_icon};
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
        t: &state.inner.i18n,
        notes,
        news: shown.news,
        pages: shown.pages,
        blocks: shown.blocks,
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

/// The query string of `/search`: `q`, `page` and `escopo`, the last of each name winning,
/// with the advanced search's rows, filters, range and sort.
struct SearchParams {
    q: String,
    page: usize,
    scope: OpacScope,
    collection: Option<DigitalCollectionId>,
    /// The rows, read as outside the staff: a staff-only field is `any`
    /// (advanced-search.md, item 35).
    rows: Rows,
    /// The rows joined, unless they are the plain search box.
    advanced: Option<FieldQuery>,
    filters: Vec<Filter>,
    years: Option<YearRange>,
    sort: Option<Sort>,
}

impl SearchParams {
    fn from_pairs(pairs: &[(String, String)]) -> Self {
        let last = |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        // The digital collection is the Repository scope's filter (deposit.md, stage 5,
        // item 6); a value that is not a collection ID is ignored.
        let collection = pairs
            .iter()
            .rev()
            .filter(|(key, _)| key == FILTER_PARAM)
            .find_map(|(_, value)| value.strip_prefix("digital_collection:"))
            .and_then(|id| crate::repository::id(id).ok())
            .map(DigitalCollectionId);
        let rows = Rows::from_pairs(pairs, false);
        let advanced = if rows.is_box() { None } else { rows.query() };
        Self {
            q: last("q").unwrap_or_default().to_owned(),
            // A page that is not a number is read as the first one.
            page: last("page")
                .and_then(|page| page.parse::<usize>().ok())
                .unwrap_or(1),
            scope: last("escopo").map(OpacScope::from_key).unwrap_or_default(),
            collection,
            rows,
            advanced,
            // Only the listing's facets filter the catalog (advanced-search.md, item 35).
            filters: facets::filters_of(pairs)
                .into_iter()
                .filter(|filter| Facet::ALL.contains(&filter.facet))
                .collect(),
            years: facets::years_of(pairs),
            sort: last(facets::SORT_PARAM).and_then(Sort::from_name),
        }
    }

    /// What the index is asked beyond the words.
    fn refined(&self) -> Refined<'_> {
        Refined {
            rows: self.advanced.as_ref(),
            filters: &self.filters,
            years: self.years,
            sort: self.sort,
        }
    }

    /// The search as its chips and links carry it.
    fn asked(&self) -> facets::Asked<'_> {
        facets::Asked {
            path: facets::OPAC_SEARCH,
            query: &self.rows.first.text,
            rows: &self.rows,
            filters: &self.filters,
            years: self.years,
            sort: self.sort,
        }
    }
}

/// `GET /search?q=&escopo=&f=&page=`: the whole page, or only the result list for an
/// HTMX request.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let params = SearchParams::from_pairs(&pairs);
    let ports = state.inner.opac.clone();
    let repository = state
        .repository
        .as_ref()
        .map(|access| Arc::clone(&access.port));
    let covers = state.covers.clone();
    let found = tokio::task::spawn_blocking(move || {
        let reader = repository
            .as_deref()
            .map(|port| port as &dyn DiscoveryReader);
        let asked = OpacSearch {
            text: &params.q,
            scope: params.scope,
            collection: params.collection,
            page: params.page,
            refined: params.refined(),
        };
        let results = opac::search(&*ports.index, &*ports.catalog, reader, &asked)?;
        // The names of places and collections, for the chips of their filters.
        let codes = if params.filters.is_empty() {
            CodeLists::default()
        } else {
            ports.catalog.codes()?
        };
        // Covers that cannot be read leave the placeholders (covers.md, item 9).
        let instances: Vec<InstanceId> = results.rows.iter().map(|row| row.hit.instance).collect();
        let covers = covers
            .and_then(|covers| covers.main_covers(&instances).ok())
            .unwrap_or_default();
        Ok::<_, opac::OpacError>((results, covers, codes, params))
    })
    .await;
    let Ok(Ok((results, covers, codes, params))) = found else {
        return unavailable();
    };
    let page = results_page(
        &state,
        &results,
        &covers,
        &refinement(&state, &params, &codes),
    );
    if headers.contains_key("hx-request") {
        match page.as_results().render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => unavailable(),
        }
    } else {
        render(&page)
    }
}

/// The address of a search for `query` in `scope`, keeping `collection`, without a page.
fn search_url(query: &str, scope: OpacScope, collection: Option<DigitalCollectionId>) -> String {
    let scope = match scope {
        OpacScope::Catalog => String::new(),
        OpacScope::Repository => format!("&escopo={}", scope.key()),
    };
    let collection = collection
        .map(|id| format!("&{FILTER_PARAM}=digital_collection:{:032x}", id.0))
        .unwrap_or_default();
    format!("/search?q={}{scope}{collection}", url_encode(query))
}

/// The chips of an OPAC search, the address that keeps only its words, and the address
/// of the whole search for the page links (advanced-search.md, item 37).
struct Refinement {
    chips: Vec<ActiveFilter>,
    clear_url: Option<String>,
    url: String,
}

fn refinement(state: &AppState, params: &SearchParams, codes: &CodeLists) -> Refinement {
    let asked = params.asked();
    let chips = facets::chips(asked, asked.filters, &state.inner.i18n, codes);
    let words = Rows {
        first: elzevir_app::advanced_search::Row {
            text: params.q.clone(),
            ..elzevir_app::advanced_search::Row::default()
        },
        later: Vec::new(),
    };
    let clear_url = (!chips.is_empty()).then(|| {
        facets::Asked {
            path: facets::OPAC_SEARCH,
            query: &params.q,
            rows: &words,
            filters: &[],
            years: None,
            sort: params.sort,
        }
        .url()
    });
    Refinement {
        chips,
        clear_url,
        url: asked.url(),
    }
}

fn results_page<'a>(
    state: &'a AppState,
    results: &'a ResultsPage,
    covers: &BTreeMap<InstanceId, ShownCover>,
    refinement: &Refinement,
) -> OpacResults<'a> {
    let rows = results
        .rows
        .iter()
        .map(|row| ResultLine {
            instance: row.hit.instance.0,
            title: row.hit.title.clone(),
            contributor: row.hit.main_contributor.clone(),
            date: row.hit.date.clone(),
            material: material_badges(row.hit.material),
            digital: row.digital.map(file_format_badge),
            call_number: row.hit.call_number.clone(),
            items: row.items,
            available: row.available,
            cover: covers.get(&row.hit.instance).map(ShownCover::thumbnail_url),
            sketch: covers
                .get(&row.hit.instance)
                .and_then(ShownCover::sketch)
                .map(|sketch| sketch.as_str().to_owned()),
        })
        .collect();
    let t = &state.inner.i18n;
    let scope = results.scope;
    let chosen = results.collection.as_ref().map(|value| value.id);
    let link = |value: &CollectionValue, url: String| FacetLink {
        // A collection deleted since it was chosen has no name left.
        label: value
            .name
            .clone()
            .unwrap_or_else(|| t.get("facet-digital-collection")),
        families: value.families,
        url,
    };
    OpacResults {
        t,
        query: &results.query,
        total: results.total,
        page: results.page,
        has_next: results.has_next,
        rows,
        repository: scope == OpacScope::Repository,
        page_base: match scope {
            OpacScope::Catalog => refinement.url.clone(),
            OpacScope::Repository => search_url(&results.query, scope, chosen),
        },
        chips: match scope {
            OpacScope::Catalog => refinement.chips.clone(),
            OpacScope::Repository => Vec::new(),
        },
        clear_url: refinement
            .clear_url
            .clone()
            .filter(|_| scope == OpacScope::Catalog),
        collection: results
            .collection
            .as_ref()
            .map(|value| link(value, search_url(&results.query, scope, None))),
        collections: results
            .collections
            .iter()
            .filter(|value| Some(value.id) != chosen)
            .map(|value| link(value, search_url(&results.query, scope, Some(value.id))))
            .collect(),
    }
}

/// `GET /record/{id}`.
pub(crate) async fn record(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return not_found(&state);
    };
    record_page(state, id, None).await
}

/// The record page of `id` with the "Digital files" block of `deposit`, or, without one,
/// of the Instance's published deposit read now (docs/specs/repository/deposit.md, stage
/// 5, items 9 and 10).
pub(crate) async fn record_page(
    state: AppState,
    id: InstanceId,
    deposit: Option<DepositPage>,
) -> Response {
    let worker_state = state.clone();
    let rendered = tokio::task::spawn_blocking(move || {
        let Some((record, items, family)) = rendered_record(&worker_state, id)? else {
            return Ok(None);
        };
        let deposit = deposit.or_else(|| published_page(&worker_state, id));
        let covers = record_covers(&worker_state, id);
        let family = family
            .map(|(line, more)| (crate::catalog::with_main_covers(&worker_state, line), more));
        Ok::<_, ()>(Some((record, items, family, deposit, covers)))
    })
    .await;
    match rendered {
        Ok(Ok(Some((record, items, family, deposit, covers)))) => {
            let t = &state.inner.i18n;
            render(&OpacRecord {
                t,
                title: &record.title,
                work_id: record.work.0,
                work_fields: &record.work_fields,
                edition_fields: &record.edition_fields,
                id: id.0,
                deposit_url: deposit
                    .as_ref()
                    .map(|page| format!("/repository/{:032x}", page.id.0)),
                files: deposit
                    .map(|page| digital_files(t, page))
                    .unwrap_or_default(),
                // The same link for everyone: the hold page asks who is signed in.
                hold_url: (state.accounts.is_some() && state.loans.is_some() && !items.is_empty())
                    .then(|| format!("/conta/reservar/{}", id.0)),
                // The same link for everyone too: the form asks who is signed in.
                suggest_url: (state.accounts.is_some() && state.suggestion_settings.is_some())
                    .then(|| format!("/conta/sugestoes/nova?registro={}", id.0)),
                items,
                more_works: family.as_ref().map_or(0, |(_, more)| *more),
                family: family.map(|(line, _)| line),
                covers,
            })
        }
        Ok(Ok(None)) => not_found(&state),
        _ => unavailable(),
    }
}

/// The covers of `id`, main cover first, or else its outside address; covers that cannot
/// be read leave the record without them, as the record stays readable (covers.md,
/// items 10 and 27).
fn record_covers(state: &AppState, id: InstanceId) -> Vec<CoverLink> {
    let Some(covers) = &state.covers else {
        return Vec::new();
    };
    let kept: Vec<CoverLink> = covers
        .covers(id)
        .unwrap_or_default()
        .into_iter()
        .map(|cover| CoverLink {
            image: cover.id.url(),
            thumbnail: cover.id.thumbnail_url(),
            size: (cover.width, cover.height),
            sketch: cover.sketch.map(String::from),
        })
        .collect();
    if !kept.is_empty() {
        return kept;
    }
    // Without a kept cover, the outside address shows (covers.md, item 27).
    covers
        .link(id)
        .ok()
        .flatten()
        .map(|link| CoverLink {
            image: link.url(),
            thumbnail: link.thumbnail_url(),
            size: CoverLink::USUAL_SIZE,
            sketch: link.sketch().map(|sketch| sketch.as_str().to_owned()),
        })
        .into_iter()
        .collect()
}

/// The public page of the published deposit of `id`. A deposit that cannot be read now
/// leaves the record without its files, as the record stays readable.
fn published_page(state: &AppState, id: InstanceId) -> Option<DepositPage> {
    let port = &state.repository.as_ref()?.port;
    let deposit = port.for_instance(id).ok().flatten()?;
    port.page(deposit).ok()
}

/// The rows of the "Digital files" block: the current public files of `page`, already in
/// order (stage 5, item 9).
fn digital_files(t: &I18n, page: DepositPage) -> Vec<DigitalFile> {
    page.files
        .into_iter()
        .filter_map(|(file, current)| {
            let current = current?;
            let version = current.version;
            let shown = viewable_inline(&current.media_type);
            let url = format!(
                "/repository/{:032x}/files/{:032x}/versions/{}",
                version.deposit.0, version.file.0, version.seq
            );
            Some(DigitalFile {
                label: file.label,
                role_key: match file.role {
                    FileRole::Primary => "desk-primary",
                    FileRole::Supplement => "desk-supplement",
                    FileRole::Administrative => "desk-administrative",
                    FileRole::Label => "desk-label",
                },
                format: file_format_badge(file_format(&current.media_type)),
                size: size_text(t, current.bytes),
                view_url: shown.map(|_| format!("{url}?view=1")),
                viewer: if shown.is_some_and(|media_type| media_type.starts_with("image/")) {
                    "image"
                } else {
                    "document"
                },
                download_url: url,
            })
        })
        .collect()
}

/// A file size in bytes, or in binary kilo-, mega- or gigabytes with one decimal.
pub(crate) fn size_text(t: &I18n, bytes: u64) -> String {
    const KILO: u64 = 1 << 10;
    const MEGA: u64 = 1 << 20;
    const GIGA: u64 = 1 << 30;
    let (key, scale) = match bytes {
        0..KILO => return t.get_numbers("file-size-bytes", &[("bytes", bytes)]),
        KILO..MEGA => ("file-size-kilobytes", KILO),
        MEGA..GIGA => ("file-size-megabytes", MEGA),
        _ => ("file-size-gigabytes", GIGA),
    };
    let tenths = bytes.saturating_mul(10).saturating_add(scale / 2) / scale;
    t.get_numbers(key, &[("whole", tenths / 10), ("tenth", tenths % 10)])
}

/// A record's body, its Items and its family's canvas as shown now.
type Shown = (Arc<RenderedRecord>, Vec<ItemLine>, Option<Canvas>);

/// A family's canvas and how many of its public Works it leaves out.
type Canvas = (FamilyLine, usize);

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
    let canvas = |head: FamilyHead| -> Result<Option<Canvas>, ()> {
        let listing = &*state.inner.staff_ports.listing;
        let family = opac::family(listing, head, id).map_err(drop)?;
        Ok(family.map(|family| (family_line(&family.row, &codes, t), family.more_works)))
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
    fn sizes_are_shown_in_bytes_then_binary_units_with_one_decimal() {
        let t = I18n::english().unwrap();
        let shown: Vec<String> = [0, 1023, 1024, 1536, 10 << 20, (3 << 30) + (1 << 29)]
            .into_iter()
            .map(|bytes| size_text(&t, bytes))
            .collect();
        assert_eq!(
            shown,
            ["0 B", "1023 B", "1.0 KB", "1.5 KB", "10.0 MB", "3.5 GB"]
        );
    }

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
