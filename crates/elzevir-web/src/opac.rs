// SPDX-License-Identifier: GPL-3.0-or-later
//! The public catalog pages: search and record (docs/specs/opac/search-and-record.md).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use elzevir_app::advanced_search::Rows;
use elzevir_app::browse::{BrowseField, BrowseFrom};
use elzevir_app::catalog::{
    CatalogReader, CodeLists, InstanceView, ItemStatus, ItemView, LoanedUntil, Movement,
};
use elzevir_app::covers::ShownCover;
use elzevir_app::description::{ElectronicLocation, LocationKind, is_link_address};
use elzevir_app::field_search::FieldQuery;
use elzevir_app::listing::FamilyHead;
use elzevir_app::opac::{
    self, CollectionValue, OpacScope, OpacSearch, RecordPage, Refined, ResultRow, ResultsPage,
};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::repository::{DepositPage, DigitalCollectionId, DiscoveryReader, FileRole};
use elzevir_app::search::{
    Facet, FacetCounts, Filter, SearchError, SearchIndex, SearchQuery, SearchScope, Sort,
    YearRange, file_format,
};
use elzevir_app::search_place::{SearchPlace, placed};
use elzevir_domain::catalog::{BranchId, InstanceId, NoteKind, WorkId};
use elzevir_domain::hidden_notes::HiddenNotes;
use elzevir_domain::language::Language;
use elzevir_domain::opac_policy::ItemPlace;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    ActiveFilter, AdvancedPanel, ContributorText, CoverLink, DigitalFile, FacetLink, FamilyLine,
    HeadingsView, I18n, IconText, ItemLine, OnlineLink, OpacHome, OpacNotFound, OpacRecord,
    OpacRecordBody, OpacResults, OpacWithdrawn, PatronPanel, PickedTitles, PlaceLine, RecentCard,
    RecordDetail, ResultLine, ResultsPanel, SearchKeeping, url_encode, with_words,
};

use crate::catalog::family_line;
use crate::contents_shown::LibraryPagesLookup;
use crate::facets::{self, FILTER_PARAM};
use crate::icons::{agent_icon, file_format_badge, material_badges, signal_icon, subject_icon};
use crate::opac_rules::Viewer;
use crate::patrons::shown;
use crate::record_data::{self, Data};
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
    /// The kinds of note it was written without.
    hidden_notes: HiddenNotes,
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
    /// Its electronic locations that are the resource itself (search-and-record.md, item 22).
    addresses: Vec<ElectronicLocation>,
    /// Whether one of them opens it online (item 24).
    online: bool,
    /// Whether everyone sees it; no when rendered for a patron the rules do not hold for.
    public: bool,
    /// What it tells the programs that read it.
    told: crate::found_by::Told,
}

/// An Instance's id and the language its record was rendered in.
type RecordKey = (i64, Language);

/// Rendered records, by Instance and language, with the record version they were rendered
/// for. A body is valid until the version changes, so a hit costs one small query instead
/// of reading and rendering the record again. The language is part of the key, so nobody
/// gets the body rendered for a reader of another one (language.md, item 7).
#[derive(Default)]
pub(crate) struct RecordCache {
    bodies: Mutex<HashMap<RecordKey, (i64, Arc<RenderedRecord>)>>,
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

    fn get(
        &self,
        instance: InstanceId,
        language: Language,
        version: i64,
        hidden_notes: HiddenNotes,
    ) -> Option<Arc<RenderedRecord>> {
        let bodies = self.bodies.lock().unwrap_or_else(PoisonError::into_inner);
        bodies
            .get(&(instance.0, language))
            .filter(|(cached, body)| *cached == version && body.hidden_notes == hidden_notes)
            .map(|(_, body)| Arc::clone(body))
    }

    fn put(
        &self,
        instance: InstanceId,
        language: Language,
        version: i64,
        body: Arc<RenderedRecord>,
    ) {
        // A poisoned lock only means another request panicked while holding it; the map
        // itself is still whole.
        let mut bodies = self.bodies.lock().unwrap_or_else(PoisonError::into_inner);
        if bodies.len() >= RECORD_CACHE_ENTRIES && !bodies.contains_key(&(instance.0, language)) {
            bodies.clear();
        }
        bodies.insert((instance.0, language), (version, body));
    }
}

/// `GET /`: the home page, with the notice board, the cover carousel or else the
/// Instances catalogued last, and the patron sign-in.
pub(crate) async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let carousel = crate::home_carousel::view(&state).await;
    let recent = if carousel.is_some() {
        Vec::new()
    } else {
        let ports = state.inner.opac.clone();
        let read = tokio::task::spawn_blocking(move || opac::recent(&*ports.catalog)).await;
        // The strip is an extra: when the catalog cannot be read, the page still offers
        // search.
        match read {
            Ok(Ok(recent)) => recent,
            Ok(Err(_)) | Err(_) => Vec::new(),
        }
    };
    let shown = crate::contents_shown::opac_home(&state, &headers).await;
    let notes = crate::board::opac_cards(&state, shown.news.len()).await;
    let (mut panel, csrf) = crate::patron_login::panel(&state, &headers).await;
    if let (PatronPanel::SignedIn { savings, .. }, Some(session)) = (
        &mut panel,
        crate::patron_login::current_patron(&state, &headers),
    ) {
        let patron = session.identity.id;
        *savings = crate::opac_virtual_card::savings(&state, patron, |pages| pages.home).await;
    }
    let page = render(&OpacHome {
        t: &state.inner.i18n,
        notes,
        news: shown.news,
        pages: shown.pages,
        blocks: shown.blocks,
        wide: shown.wide,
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
        carousel,
        panel,
    });
    crate::patron_login::with_panel_cookie(&state, page, csrf.as_deref())
}

/// The query string of `/search`: `q`, `page` and `escopo`, the last of each name winning,
/// with the advanced search's rows, filters, range and sort.
pub(crate) struct SearchParams {
    pub(crate) q: String,
    pub(crate) page: usize,
    pub(crate) scope: OpacScope,
    collection: Option<DigitalCollectionId>,
    /// The rows, read as outside the staff: a staff-only field is `any`
    /// (advanced-search.md, item 35).
    rows: Rows,
    /// The rows joined, unless they are the plain search box.
    advanced: Option<FieldQuery>,
    pub(crate) filters: Vec<Filter>,
    /// `filters` with the place as the branches it stands for, once [`Self::placed`] read
    /// them; until then a place finds nothing.
    placed: Vec<Filter>,
    /// The branch of the signed-in patron, where the library lets them search it first
    /// (docs/specs/opac/branches.md, item 9).
    own_branch: Option<BranchId>,
    /// What the index is given: `placed`, with the published deposits in the Repository
    /// scope (deposit.md, stage 5, item 22).
    searched: Vec<Filter>,
    years: Option<YearRange>,
    sort: Option<Sort>,
    /// The one the library chose to start in, while none is asked for
    /// (advanced-search.md, item 10a).
    starts: Option<Sort>,
    /// Whether the advanced search panel opens shown (`advanced=1`, item 38).
    advanced_open: bool,
    /// The field row 1 browses and where its page starts, in the Catalog scope
    /// (advanced-search.md, item 58).
    browse: Option<(BrowseField, BrowseFrom)>,
}

impl SearchParams {
    /// The search of `pairs`; the Repository scope only when the institution has a
    /// `repository`.
    pub(crate) fn from_pairs(pairs: &[(String, String)], repository: bool) -> Self {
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
        let scope = last("escopo")
            .map(OpacScope::from_key)
            .filter(|scope| repository || *scope == OpacScope::Catalog)
            .unwrap_or_default();
        let shelf = scope == OpacScope::Repository;
        let browse = (!shelf)
            .then(|| elzevir_app::browse::browsed(&rows, pairs))
            .flatten();
        // Only the listing's facets filter the catalog (advanced-search.md, item 35); the
        // Repository scope adds its own, never the deposit state (deposit.md, stage 5,
        // item 22).
        let filters: Vec<Filter> = facets::filters_of(pairs)
            .into_iter()
            .filter(|filter| {
                Facet::ALL.contains(&filter.facet)
                    || shelf && Facet::REPOSITORY.contains(&filter.facet)
                    // A deposit has no Item, so its scope has no place to look in.
                    || !shelf && filter.facet == Facet::Place
            })
            .collect();
        Self {
            q: last("q").unwrap_or_default().to_owned(),
            // A page that is not a number is read as the first one.
            page: last("page")
                .and_then(|page| page.parse::<usize>().ok())
                .unwrap_or(1),
            scope,
            collection,
            rows,
            advanced,
            placed: filters.clone(),
            own_branch: None,
            searched: searched(&filters, scope),
            filters,
            years: facets::years_of(pairs),
            // A staff order is not the OPAC's: its default stays (item 50).
            sort: last(facets::SORT_PARAM)
                .and_then(Sort::from_name)
                .filter(|sort| !sort.is_staff_only()),
            starts: None,
            advanced_open: last("advanced") == Some("1"),
            browse,
        }
    }

    /// The search with its place read from the registries in `codes`, looking `by` the branch
    /// the library chose. A signed-in patron of the branch `own` who asks for something and
    /// names no place looks in it (docs/specs/opac/branches.md, items 5 to 9).
    pub(crate) fn placed(
        mut self,
        codes: &CodeLists,
        by: ItemPlace,
        own: Option<BranchId>,
    ) -> Self {
        self.own_branch = own.filter(|_| {
            self.scope == OpacScope::Catalog && self.browse.is_none() && codes.branches.len() > 1
        });
        let asks = !self.q.trim().is_empty()
            || self.advanced.is_some()
            || !self.filters.is_empty()
            || self.years.is_some();
        if let Some(own) = self.own_branch
            && asks
            && SearchPlace::of(&self.filters).is_none()
        {
            self.filters.push(SearchPlace::Branch(own).filter());
        }
        self.placed = placed(&self.filters, codes, by);
        self.searched = searched(&self.placed, self.scope);
        self
    }

    /// The filters that narrow by something else than the place.
    fn chosen(&self) -> Vec<Filter> {
        self.filters
            .iter()
            .filter(|filter| filter.facet != Facet::Place)
            .cloned()
            .collect()
    }

    /// The filter of the place alone, when the search has one.
    fn place_filter(&self) -> Vec<Filter> {
        SearchPlace::of(&self.filters)
            .and_then(Result::ok)
            .map(SearchPlace::filter)
            .into_iter()
            .collect()
    }

    /// Where the search looks and the way to look everywhere, for the line above the results;
    /// `None` when it looks everywhere.
    fn looking_in(&self, t: &I18n, codes: &CodeLists) -> Option<PlaceLine> {
        let place = SearchPlace::of(&self.filters)?;
        if place == Ok(SearchPlace::Everywhere) {
            return None;
        }
        let name = place.ok().and_then(|place| place.name(codes));
        let own = self.own_branch.map(SearchPlace::Branch);
        let text = match name {
            None => t.get("search-place-gone"),
            Some(name) if own.is_some() && place.ok() == own => {
                t.get_with("search-place-own", "place", name)
            }
            Some(name) => t.get_with("search-place-in", "place", name),
        };
        let mut wider = self.chosen();
        // Without a place the patron's own branch would answer again.
        wider.extend(own.map(|_| SearchPlace::Everywhere.filter()));
        Some(PlaceLine {
            text,
            url: facets::Asked {
                filters: &wider,
                ..self.asked()
            }
            .url(),
        })
    }

    /// What the index is asked beyond the words.
    /// The search of the API's `pairs` (advanced-search.md, item 61): the OPAC's Catalog
    /// scope, a browse row read as the words of its field.
    pub(crate) fn of_api(pairs: &[(String, String)]) -> Self {
        Self {
            browse: None,
            ..Self::from_pairs(pairs, false)
        }
    }

    /// The same search with its words corrected, for one that found nothing (item 60).
    fn corrected(
        &self,
        index: &dyn SearchIndex,
        scope: SearchScope,
    ) -> Result<Option<elzevir_web_templates::Suggestion>, SearchError> {
        let fixed = elzevir_app::spelling::suggestion(index, &self.rows, self.query(), scope)?;
        Ok(fixed.map(|fixed| crate::browse_view::suggestion(&fixed, self.asked())))
    }

    /// The search without the words that kept it from finding anything, which takes the place
    /// of this one (search.md, item 5d).
    fn with_fewer_words(
        &mut self,
        index: &dyn SearchIndex,
        scope: SearchScope,
    ) -> Result<Option<elzevir_web_templates::FewerWordsLine>, SearchError> {
        let found = elzevir_app::fewer_words::fewer_words(index, &self.rows, self.query(), scope)?;
        Ok(found.map(|fewer| {
            self.q.clone_from(&fewer.rows.first.text);
            self.rows = fewer.rows.clone();
            crate::browse_view::fewer_line(fewer)
        }))
    }

    /// Whether nothing but the words of the box was asked of the whole catalog.
    fn only_words(&self) -> bool {
        self.scope == OpacScope::Catalog
            && self.browse.is_none()
            && self.collection.is_none()
            && self.page <= 1
            && self.advanced.is_none()
            && self.chosen().is_empty()
            && self.years.is_none()
            && self.sort.is_none()
    }

    pub(crate) fn refined(&self) -> Refined<'_> {
        // Browsing searches nothing: the page lists headings instead.
        if self.browse.is_some() {
            return Refined {
                rows: None,
                filters: &[],
                years: None,
                sort: None,
                starts: None,
            };
        }
        Refined {
            rows: self.advanced.as_ref(),
            filters: &self.placed,
            years: self.years,
            sort: self.sort,
            starts: self.starts,
        }
    }

    /// The same, listed in the order the library chose to start in, while the address asks
    /// for none.
    pub(crate) fn starting(self, state: &AppState) -> Self {
        let order = crate::catalog::starting_order(&state.inner.opac_search_order);
        Self {
            starts: order.filter(|order| !order.is_staff_only()),
            ..self
        }
    }

    /// The search of a saved `address` (`q=…&f=…`), as the OPAC reads it: staff-only
    /// fields, filters and orders are ignored (advanced-search.md, item 35); an address
    /// that cannot be read asks nothing.
    pub(crate) fn of_address(address: &str, repository: bool) -> Self {
        let pairs: Vec<(String, String)> = serde_urlencoded::from_str(address).unwrap_or_default();
        Self::from_pairs(&pairs, repository)
    }

    /// What a Showcase that searches asks the index (page-builder.md, item 33): the
    /// search as the OPAC lists it; `None` where the OPAC lists nothing, that is a browse
    /// or, in the Catalog scope, an address that asks nothing the OPAC reads.
    pub(crate) fn showcase_query(&self) -> Option<SearchQuery<'_>> {
        if self.browse.is_some() {
            return None;
        }
        let query = self.query();
        let asks = !query.text.trim().is_empty()
            || query.rows.is_some()
            || !query.filters.is_empty()
            || query.years.is_some()
            || query.sort.is_some();
        asks.then_some(query)
    }

    /// The search that decides what is in a set for harvest
    /// (docs/specs/opac/oai-pmh.md, item 11b): the one the OPAC makes at `address`, and
    /// `None` when the OPAC would ignore part of it, or lists the whole catalog, since
    /// the set would then hold more than the library chose.
    pub(crate) fn of_set(address: &str, repository: bool) -> Option<Self> {
        let pairs: Vec<(String, String)> = serde_urlencoded::from_str(address).ok()?;
        let params = Self::from_pairs(&pairs, repository);
        let given = |name: &str| {
            pairs
                .iter()
                .filter(|(key, value)| key == name && !value.trim().is_empty())
                .map(|(_, value)| value.trim())
                .collect::<BTreeSet<&str>>()
        };
        let whole = params.browse.is_none()
            && given(FILTER_PARAM).len() == params.filters.len()
            // A set is of its records, not of a group whose branches change.
            && params.filters.iter().all(|filter| filter.facet != Facet::Place)
            && params.rows == Rows::from_pairs(&pairs, true)
            && [facets::YEAR_FROM_PARAM, facets::YEAR_TO_PARAM]
                .iter()
                .flat_map(|name| given(name))
                .all(|year| YearRange::parse(Some(year), None).is_some())
            && (params.scope == OpacScope::Repository
                || given("escopo")
                    .iter()
                    .all(|scope| OpacScope::from_key(scope) == OpacScope::Catalog));
        let query = params.set_query();
        let narrows = !query.text.trim().is_empty()
            || query.rows.is_some()
            || !query.filters.is_empty()
            || query.years.is_some();
        (whole && narrows).then_some(params)
    }

    /// What the index is asked for a set: no order.
    pub(crate) fn set_query(&self) -> SearchQuery<'_> {
        SearchQuery {
            sort: None,
            ..self.query()
        }
    }

    /// What the index is asked, as the OPAC's search asks it (item 35), for the counts.
    pub(crate) fn query(&self) -> SearchQuery<'_> {
        // The panel counts the whole catalog while browsing.
        if self.browse.is_some() {
            return SearchQuery::words("");
        }
        let refined = self.refined();
        SearchQuery {
            text: if refined.rows.is_some() { "" } else { &self.q },
            rows: refined.rows,
            filters: &self.searched,
            years: refined.years,
            sort: refined.sort,
            acquired: None,
            within: None,
        }
    }

    /// Counts a search that found nothing, when only its words can be why: one row of words
    /// in the whole catalog, with no filter, years or headings
    /// (docs/specs/opac/searches-without-result.md, items 1 to 3).
    fn count_missed(&self, state: &AppState) {
        let only_words = self.scope == OpacScope::Catalog
            && self.collection.is_none()
            && self.browse.is_none()
            && self.rows.later.is_empty()
            && self.chosen().is_empty()
            && matches!(
                SearchPlace::of(&self.filters),
                None | Some(Ok(SearchPlace::Everywhere))
            )
            && self.years.is_none()
            && self.page <= 1;
        if only_words {
            let zone = &state.inner.config.time_zone;
            // Whether it counted says nothing to the page.
            let _ = state
                .inner
                .missed
                .note(&self.rows.first.text, jiff::Timestamp::now(), zone);
        }
    }

    /// The search as its chips and links carry it, in its scope.
    pub(crate) fn asked(&self) -> facets::Asked<'_> {
        facets::Asked {
            path: match self.scope {
                OpacScope::Catalog => facets::OPAC_SEARCH,
                OpacScope::Repository => facets::OPAC_REPOSITORY,
            },
            query: &self.rows.first.text,
            rows: &self.rows,
            filters: &self.filters,
            years: self.years,
            sort: self.sort,
            acquired: None,
            incomplete: None,
        }
    }
}

/// What the index is given for `placed` in `scope`: only the published deposits in the
/// Repository's (deposit.md, stage 5, item 22).
fn searched(placed: &[Filter], scope: OpacScope) -> Vec<Filter> {
    let published = Filter {
        facet: Facet::Deposit,
        value: "published".to_owned(),
    };
    placed
        .iter()
        .cloned()
        .chain((scope == OpacScope::Repository).then_some(published))
        .collect()
}

/// The branch of the signed-in `patron`, where the library lets them search it first; none
/// when it cannot be read, so the search looks everywhere. It reads the database.
///
/// Koha: `C4::Auth::get_template_and_user`, with `SearchMyLibraryFirst`
fn own_branch(state: &AppState, patron: Option<PatronId>) -> Option<BranchId> {
    if !state.inner.i18n.portal().own_branch_first {
        return None;
    }
    let accounts = state.accounts.as_ref()?;
    accounts.home_branch(patron?).ok().flatten()
}

/// What the authorities say above the results: the headings to see for the words typed, and
/// the page of the one author or subject asked for, when something was found
/// (authorities.md, item 125). `found` is `None` where the page says neither.
fn authority_lines(
    state: &AppState,
    index: &dyn SearchIndex,
    params: &SearchParams,
    found: Option<bool>,
) -> (Vec<crate::see_references::Seen>, Option<PlaceLine>) {
    let Some(found) = found else {
        return (Vec::new(), None);
    };
    let seen = (state.authority_lookup.as_deref())
        .map(|lookup| crate::see_references::above(state, lookup, index, &params.rows))
        .unwrap_or_default();
    let about = found
        .then(|| crate::opac_authority::of_filter(state, &params.filters))
        .flatten();
    (seen, about)
}

/// `GET /search?q=&escopo=&f=&page=`: the whole page, or only the result list for an
/// HTMX request.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let params =
        SearchParams::from_pairs(&pairs, state.modules.repository().is_some()).starting(&state);
    let ports = state.inner.opac.clone();
    let repository = (state.modules.repository()).map(|access| Arc::clone(&access.port));
    let viewer = crate::opac_rules::viewer(&state, &headers);
    let worker_state = state.clone();
    // The library's pages with the words, on the first page of a catalog search that
    // browses no headings (page-builder.md, item 34).
    let pages_asked =
        params.scope == OpacScope::Catalog && params.browse.is_none() && params.page <= 1;
    let library_pages = pages_asked
        .then(|| crate::contents_shown::library_pages_lookup(&state, &headers, &params.q))
        .flatten();
    let asks = pages_asked.then(|| crate::opac_online::Asks::of(&state, &headers, viewer.patron));
    // An HTMX request swaps only the result list.
    let list_only = headers.contains_key("hx-request");
    let slot = state.search_slot().await;
    let found = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let sight = crate::opac_rules::sight_of(&worker_state, viewer);
        let mut codes = ports.catalog.codes()?;
        let own = own_branch(&worker_state, viewer.patron);
        let mut params =
            params.placed(&codes, worker_state.inner.i18n.portal().place_looks_at, own);
        let reader = repository
            .as_deref()
            .map(|port| port as &dyn DiscoveryReader);
        let headings = browsed(&ports, &params, sight)?;
        let (results, fewer) = looked(&ports, reader, &mut params, headings.is_some(), sight)?;
        // An ISBN or an ISSN alone, of one record, opens it (item 1a).
        if params.only_words()
            && let Some(record) = opac::record_of_number(&*ports.catalog, &results, &params.q)?
        {
            return Ok(Found::Record(record));
        }
        // The advanced search panel and its counts, in both scopes (deposit.md, stage 5,
        // item 22), with the names of places and collections for its values and the chips.
        // The list alone shows no count, so its answer counts none (advanced-search.md,
        // item 38).
        let counts = if list_only {
            None
        } else {
            Some(ports.index.facets(&params.query(), sight.scope())?)
        };
        codes.digital_collections =
            facets::digital_collection_names(reader, counts.as_ref(), &params.filters)?;
        // A search with words that found nothing offers a corrected one (item 60).
        let nothing = results.total == 0 && headings.is_none();
        let suggestion = nothing
            .then(|| params.corrected(&*ports.index, sight.scope()))
            .transpose()?
            .flatten();
        // Covers that cannot be read leave the placeholders (covers.md, item 9).
        let instances: Vec<InstanceId> = results.rows.iter().map(|row| row.hit.instance).collect();
        let beside = BesideRows::of(&worker_state, &instances);
        let copied = crate::copies::led_from(&worker_state, viewer.patron, &instances, true);
        let library_pages = library_pages
            .map(LibraryPagesLookup::find)
            .unwrap_or_default();
        // The headings to see for a variant form, where the library's pages also show.
        let above = pages_asked.then_some(results.total > 0);
        let authorities = authority_lines(&worker_state, &*ports.index, &params, above);
        let asks = asks.filter(|_| params.only_words());
        let loose = crate::opac_online::loose(&worker_state, &params.q, asks);
        let shown = (
            headings,
            (suggestion, fewer),
            library_pages,
            authorities,
            loose,
            copied,
        );
        let read = (results, beside, (counts, codes), params, (shown, sight));
        Ok::<_, opac::OpacError>(Found::Results(Box::new(read)))
    })
    .await;
    let (results, beside, panel, params, (shown, sight)) = match found {
        Ok(Ok(Found::Results(read))) => *read,
        Ok(Ok(Found::Record(record))) => return to_record(record, list_only),
        _ => return unavailable(),
    };
    let (
        headings,
        (suggestion, fewer),
        library_pages,
        (seen, about),
        (loose, depends_on_reader),
        copied,
    ) = shown;
    if results.total == 0 {
        params.count_missed(&state);
    }
    let (counts, codes) = &panel;
    let refined = Some(refinement(&state, &params, counts.as_ref(), codes));
    let holding = crate::opac_several_holds::offered(&state).await;
    let with = (headings, holding, &copied);
    let mut page = results_page(&state, &results, &beside, refined, with);
    page.suggestion = suggestion;
    page.fewer = fewer;
    page.library_pages = library_pages;
    page.loose = loose;
    page.see = crate::see_references::lines(&state.inner.i18n, &params.rows.first.text, &seen);
    page.about = about;
    page.keeping = crate::opac_rules::own_searches::keeping(&state, &headers).await;
    page.place = params.looking_in(&state.inner.i18n, codes);
    // Who signed in has the links of their own category.
    let copies_of_patron = viewer.patron.is_some() && !copied.is_empty();
    let by_patron = params.own_branch.is_some() || depends_on_reader || copies_of_patron;
    results_answer(&page, list_only, sight, by_patron)
}

/// What the search of `params` finds, nothing by its words when it is `browsing` headings.
/// One that finds nothing with all its words becomes the one without some of them that does,
/// and what it left out is said (search.md, item 5d).
fn looked(
    ports: &OpacPorts,
    reader: Option<&dyn DiscoveryReader>,
    params: &mut SearchParams,
    browsing: bool,
    sight: OpacSight,
) -> Result<(ResultsPage, Option<elzevir_web_templates::FewerWordsLine>), opac::OpacError> {
    let look = |params: &SearchParams| {
        let asked = OpacSearch {
            text: if browsing { "" } else { &params.q },
            scope: params.scope,
            collection: params.collection,
            page: params.page,
            refined: params.refined(),
            sight,
        };
        opac::search(&*ports.index, &*ports.catalog, reader, &asked)
    };
    let results = look(params)?;
    if results.total > 0 || browsing {
        return Ok((results, None));
    }
    match params.with_fewer_words(&*ports.index, sight.scope())? {
        Some(fewer) => Ok((look(params)?, Some(fewer))),
        None => Ok((results, None)),
    }
}

/// The headings a search looks through, when it does.
fn browsed(
    ports: &OpacPorts,
    params: &SearchParams,
    sight: OpacSight,
) -> Result<Option<HeadingsView>, opac::OpacError> {
    let Some((field, from)) = &params.browse else {
        return Ok(None);
    };
    let page = ports.index.browse(*field, from, sight.scope())?;
    let asked = params.asked();
    Ok(Some(crate::browse_view::view(&page, *field, asked)))
}

/// The page of the results, or their list alone, kept by no cache when it is not the
/// public's.
fn results_answer(
    page: &OpacResults<'_>,
    list_only: bool,
    sight: OpacSight,
    by_patron: bool,
) -> Response {
    let answer = if list_only {
        match page.as_results().render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => unavailable(),
        }
    } else {
        render(page)
    };
    // A page with the token of a session, or that looks in the branch of who asks, is that
    // patron's alone.
    if by_patron || matches!(page.keeping, SearchKeeping::OnTheAccount(_)) {
        return crate::patron_login::no_store(answer);
    }
    kept_by_no_cache(answer, sight)
}

/// What a search led to: the page of its results, or one record.
enum Found<T> {
    Results(Box<T>),
    Record(InstanceId),
}

/// Opens the record a number led to; `by_htmx` asks the browser to, since the answer would
/// only take the place of the list.
fn to_record(record: InstanceId, by_htmx: bool) -> Response {
    let address = format!("/record/{}", record.0);
    if by_htmx {
        return crate::bar_strip::elsewhere(&address);
    }
    Redirect::to(&address).into_response()
}

/// What a patron the rules do not hold for sees, or a reader at a computer that shows the
/// hidden records, is not the public's: no cache keeps it
/// (docs/specs/catalog/opac-visibility.md, item 28).
pub(crate) fn kept_by_no_cache(answer: Response, sight: OpacSight) -> Response {
    if sight == OpacSight::Public {
        answer
    } else {
        crate::patron_login::no_store(answer)
    }
}

/// The same, and no cache keeps a page that is of its reader alone.
fn kept_for(answer: Response, sight: OpacSight, by_reader: bool) -> Response {
    if by_reader {
        crate::patron_login::no_store(answer)
    } else {
        kept_by_no_cache(answer, sight)
    }
}

/// `GET /search/contagem?…`: the live count of the OPAC's advanced search panel, in the
/// public scope and without a sign-in, with the same parameters as `/search`
/// (docs/specs/catalog/advanced-search.md, item 38).
pub(crate) async fn count(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let index = Arc::clone(&state.inner.opac.index);
    let repository = state.modules.repository().is_some();
    let viewer = crate::opac_rules::viewer(&state, &headers);
    let worker_state = state.clone();
    let slot = state.search_slot().await;
    let counted = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let looks_at = worker_state.inner.i18n.portal().place_looks_at;
        let codes = worker_state.inner.opac.catalog.codes()?;
        let params = SearchParams::from_pairs(&pairs, repository).placed(&codes, looks_at, None);
        let sight = crate::opac_rules::sight_of(&worker_state, viewer);
        let counts = index.facets(&params.query(), sight.scope())?;
        Ok::<_, opac::OpacError>((counts, sight))
    })
    .await;
    let Ok(Ok((counts, sight))) = counted else {
        return unavailable();
    };
    let answer = crate::advanced_panel::count_answer(&state.inner.i18n, &counts, true);
    kept_by_no_cache(answer, sight)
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

/// What the Catalog scope adds to the results: the chips, the address that keeps only the
/// words, the address of the whole search for the page links (advanced-search.md, item 37),
/// the panel and what the bar's form carries (item 38).
struct Refinement {
    chips: Vec<ActiveFilter>,
    clear_url: Option<String>,
    url: String,
    /// `None` for the answer with the list alone, which shows no panel.
    panel: Option<AdvancedPanel>,
    kept: Vec<(String, String)>,
}

fn refinement(
    state: &AppState,
    params: &SearchParams,
    counts: Option<&FacetCounts>,
    codes: &CodeLists,
) -> Refinement {
    let asked = params.asked();
    let chips = facets::chips(asked, &params.chosen(), &state.inner.i18n, codes);
    let place = params.place_filter();
    let words = Rows {
        first: elzevir_app::advanced_search::Row {
            text: params.q.clone(),
            ..elzevir_app::advanced_search::Row::default()
        },
        later: Vec::new(),
    };
    let clear_url = (!chips.is_empty()).then(|| {
        facets::Asked {
            path: asked.path,
            query: &params.q,
            rows: &words,
            filters: &place,
            years: None,
            sort: params.sort,
            acquired: None,
            incomplete: None,
        }
        .url()
    });
    Refinement {
        chips,
        clear_url,
        url: asked.url(),
        panel: counts.map(|counts| {
            crate::advanced_panel::panel(
                asked,
                counts,
                params.advanced_open,
                &state.inner.i18n,
                codes,
            )
        }),
        kept: asked.kept(),
    }
}

/// What the OPAC shows of the Instances of a page beside what the index and the Items say.
/// What cannot be read is left out, as the rows stay readable (covers.md, item 9).
#[derive(Default)]
pub(crate) struct BesideRows {
    covers: BTreeMap<InstanceId, ShownCover>,
    /// What warns of their content (docs/specs/catalog/editing.md, item 69).
    warnings: BTreeMap<InstanceId, Vec<String>>,
    /// What it says of the copies on the way.
    on_the_way: BTreeMap<i64, String>,
    /// The names of the branches and which one of a copy to say, in a network
    /// (docs/specs/opac/branches.md, item 1a).
    branches: Option<(CodeLists, ItemPlace)>,
    /// The ways to the full text (docs/specs/opac/full-text.md, item 2).
    full_text: Arc<elzevir_app::full_text::FullText>,
    /// Those that the library subscribes to and somebody can read
    /// (docs/specs/acquisitions/electronic-resources.md, item 41).
    subscribed: BTreeSet<InstanceId>,
}

impl BesideRows {
    /// Of `instances`; it reads the database, so it is called where blocking is allowed.
    pub(crate) fn of(state: &AppState, instances: &[InstanceId]) -> Self {
        Self {
            covers: (state.covers.as_ref())
                .and_then(|covers| covers.main_covers(instances).ok())
                .unwrap_or_default(),
            warnings: (state.inner.opac.catalog.content_warnings(instances)).unwrap_or_default(),
            on_the_way: crate::opac_on_order::texts(state, instances),
            branches: (state.inner.opac.catalog.codes().ok())
                .filter(|codes| codes.branches.len() > 1)
                .map(|codes| (codes, state.inner.i18n.portal().results_show)),
            full_text: state.full_text(),
            subscribed: (state.modules.online_collection())
                .and_then(|port| port.readable_now(instances).ok())
                .unwrap_or_default(),
        }
    }

    /// The way to read `row` online: the address of the record, through the proxy, or the
    /// block of the record for what the library subscribes to, which says for whom it is.
    fn online(&self, row: &ResultRow) -> Option<String> {
        let id = row.hit.instance;
        let own = row.online.as_ref().map(|address| {
            let proxy = self.full_text.proxy.as_ref();
            (proxy.and_then(|proxy| proxy.through(address))).unwrap_or_else(|| address.clone())
        });
        own.or_else(|| {
            let is_there = self.subscribed.contains(&id);
            is_there.then(|| format!("/record/{}#acesso-online", id.0))
        })
    }

    /// The branches with a copy of `row` available, in the order of the list of branches,
    /// with how many when there is more than one: "Central (2), Bairro".
    ///
    /// Koha: `MARC21slim2OPACResults.xsl`, with `OPACResultsLibrary`.
    fn where_available(&self, row: &ResultRow) -> Option<String> {
        let (codes, shows) = self.branches.as_ref()?;
        let said: Vec<String> = codes
            .branches
            .iter()
            .filter_map(|branch| {
                let there = |(home, holding): &&(BranchId, BranchId)| {
                    branch.id == if shows.home() { *home } else { *holding }
                };
                match row.places.iter().filter(there).count() {
                    0 => None,
                    1 => Some(branch.name.clone()),
                    copies => Some(format!("{} ({copies})", branch.name)),
                }
            })
            .collect();
        (!said.is_empty()).then(|| said.join(", "))
    }
}

/// One result as the OPAC shows it, with its cover when it has one; also a list's entry
/// (docs/specs/opac/lists.md, item 6).
pub(crate) fn result_line(row: &ResultRow, beside: &BesideRows) -> ResultLine {
    let covers = &beside.covers;
    ResultLine {
        instance: row.hit.instance.0,
        title: row.hit.title.clone(),
        contributor: row.hit.main_contributor.clone(),
        date: row.hit.date.clone(),
        material: material_badges(row.hit.material),
        digital: row.digital.map(file_format_badge),
        call_number: row.hit.call_number.clone(),
        items: row.items,
        available: row.available,
        read_here: row.read_here,
        where_available: beside.where_available(row),
        online: beside.online(row),
        cover: covers.get(&row.hit.instance).map(ShownCover::thumbnail_url),
        sketch: covers
            .get(&row.hit.instance)
            .and_then(ShownCover::sketch)
            .map(|sketch| sketch.as_str().to_owned()),
        content_warnings: (beside.warnings.get(&row.hit.instance).cloned()).unwrap_or_default(),
        on_the_way: beside.on_the_way.get(&row.hit.instance.0).cloned(),
        coins: crate::found_by::row_coins(&row.hit),
        saving: false,
        picking: false,
        copy_url: None,
    }
}

fn results_page<'a>(
    state: &'a AppState,
    results: &'a ResultsPage,
    beside: &BesideRows,
    refinement: Option<Refinement>,
    (headings, holding, copied): (Option<HeadingsView>, bool, &HashSet<InstanceId>),
) -> OpacResults<'a> {
    let scope = results.scope;
    // Patron lists and holds are of catalog records (docs/specs/opac/lists.md, item 19).
    let of_catalog = scope == OpacScope::Catalog;
    let picked = PickedTitles {
        saving: state.keeps_patron_lists() && of_catalog,
        holding: holding && of_catalog,
    };
    let rows = results
        .rows
        .iter()
        .map(|row| ResultLine {
            saving: picked.saving,
            picking: picked.any(),
            copy_url: (copied.contains(&row.hit.instance))
                .then(|| crate::copies::address_of(row.hit.instance)),
            ..result_line(row, beside)
        })
        .collect();
    let t = &state.inner.i18n;
    let browsing = headings.is_some();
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
        page_base: refinement.as_ref().map_or_else(
            || search_url(&results.query, scope, chosen),
            |refined| refined.url.clone(),
        ),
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
        chips: refinement
            .as_ref()
            .map(|refined| refined.chips.clone())
            .unwrap_or_default(),
        clear_url: refinement
            .as_ref()
            .and_then(|refined| refined.clear_url.clone()),
        kept: refinement
            .as_ref()
            .map(|refined| refined.kept.clone())
            .unwrap_or_default(),
        panel: match refinement {
            None => ResultsPanel::Absent,
            Some(Refinement { panel: None, .. }) => ResultsPanel::LeftOut,
            Some(Refinement {
                panel: Some(panel), ..
            }) => ResultsPanel::Shown(Box::new(panel)),
        },
        library_pages: Vec::new(),
        loose: elzevir_web_templates::LooseTitles::default(),
        headings,
        suggestion: None,
        fewer: None,
        no_results: if browsing {
            Vec::new()
        } else {
            no_results(t, results)
        },
        see: Vec::new(),
        about: None,
        place: None,
        picked,
        keeping: SearchKeeping::InTheTab,
    }
}

/// The most of the words searched that the library's text repeats.
const REPEATED_WORDS: usize = 200;

/// What the library says under a search of the catalog that found nothing, with the words
/// searched in it (docs/specs/opac/searches-without-result.md, items 23 to 25).
fn no_results(t: &I18n, results: &ResultsPage) -> Vec<String> {
    let nothing = results.total == 0 && !results.query.is_empty();
    if !nothing || results.scope != OpacScope::Catalog {
        return Vec::new();
    }
    let words: String = results.query.chars().take(REPEATED_WORDS).collect();
    t.site_blocks()
        .opac_no_results
        .iter()
        .map(|html| with_words(html, &words))
        .collect()
}

/// `GET /record/{id}`: the page, or the data for a program that asks for it
/// (docs/specs/opac/record-as-data.md).
pub(crate) async fn record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Some((id, form)) = Data::addressed(&id) {
        return record_data::answer(state, &headers, id, form).await;
    }
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return not_found(&state);
    };
    let answer = match Data::asked(&headers) {
        Some(form) => record_data::answer(state, &headers, id, form).await,
        None => record_page(state, &headers, id, None).await,
    };
    record_data::one_of_many(answer)
}

/// The record page of `id` with the "Digital files" block of `deposit`, or, without one,
/// of the Instance's published deposit read now (docs/specs/repository/deposit.md, stage
/// 5, items 9 and 10). The request's `headers` say who reads it, for the alert buttons of
/// its subscriptions (docs/specs/serials/history-and-alerts.md, item 20).
pub(crate) async fn record_page(
    state: AppState,
    headers: &HeaderMap,
    id: InstanceId,
    deposit: Option<DepositPage>,
) -> Response {
    let reader = crate::serials::opac_alerts::Reader::of(&state, headers);
    let signed_in = reader.signed_in();
    let viewer = crate::opac_rules::viewer(&state, headers);
    let asks = crate::opac_online::Asks::of(&state, headers, viewer.patron);
    let worker_state = state.clone();
    let rendered = tokio::task::spawn_blocking(move || {
        let sight = crate::opac_rules::sight_of(&worker_state, viewer);
        let Some((record, items, family)) = rendered_record(&worker_state, id, sight)? else {
            return Ok(None);
        };
        let deposit = deposit.or_else(|| published_page(&worker_state, id));
        let opens_on = opens_on(&worker_state, id);
        let covers = record_covers(&worker_state, id);
        let hosts = crate::opac_hosts::record_hosts(&worker_state, id);
        let links =
            crate::link_lines::block_links(&worker_state, id, crate::link_lines::Reader::Public);
        let subscriptions =
            crate::serials::opac_subscriptions::record_subscriptions(&worker_state, id, reader);
        let family = family
            .map(|(line, more)| (crate::catalog::with_main_covers(&worker_state, line), more));
        let shown = with_its_family(id, family.as_ref().map(|(line, _)| line));
        let on_the_way = crate::opac_on_order::texts(&worker_state, &shown);
        let reading_lists = crate::courses::portal::asking(&worker_state, id, signed_in);
        let authors = crate::opac_authors::of(&worker_state, id);
        let access = crate::opac_online::of(&worker_state, id, &record.addresses, asks);
        let copied = crate::copies::led_from(&worker_state, viewer.patron, &[id], false);
        Ok::<_, ()>(Some((
            record,
            items,
            family,
            (deposit, opens_on),
            (
                covers,
                hosts,
                links,
                subscriptions,
                on_the_way,
                (reading_lists, authors, access, !copied.is_empty()),
            ),
            crate::record_reports::offered(&worker_state, id),
            sight,
        )))
    })
    .await;
    match rendered {
        Ok(Ok(Some((record, items, family, (deposit, opens_on), blocks, report_url, sight)))) => {
            let (covers, hosts, links, subscriptions, on_the_way, reading) = blocks;
            let (reading_lists, authors, access, copied) = reading;
            let online = record.online || !access.block.subscribed.is_empty();
            let t = &state.inner.i18n;
            let origin = crate::catalog::request_origin(&state, headers);
            let policy = crate::player::policy_of(&state, &access.block);
            let page = render(&OpacRecord {
                t,
                resolver: state.resolver_link(t, &record.told),
                elsewhere: state.elsewhere_links(&record.told),
                told: record.told.at(origin.as_deref(), id, covers.first()),
                title: &record.title,
                work_id: record.work.0,
                work_fields: &record.work_fields,
                edition_fields: &record.edition_fields,
                id: id.0,
                deposit_url: deposit.as_ref().map(deposit_address),
                opens_on: opens_on.map(|day| shown(t, day)),
                licence: deposit.as_ref().and_then(|page| licence_shown(t, page)),
                files: deposit
                    .map(|page| digital_files(t, &page))
                    .unwrap_or_default(),
                // The same link for everyone: the hold page asks who is signed in.
                hold_url: (state.takes_holds() && !items.is_empty())
                    .then(|| format!("/conta/reservar/{}", id.0)),
                // The same link for everyone too: the form asks who is signed in.
                suggest_url: crate::visitor_suggestions::form_address(&state, id),
                elsewhere_url: (t.asks_elsewhere() && items.is_empty() && !online)
                    .then(|| crate::interlibrary::portal::address_of(id)),
                copy_url: copied.then(|| crate::copies::address_of(id)),
                // A list keeps public records only.
                list_url: (state.keeps_patron_lists() && record.public)
                    .then(|| format!("/conta/listas/adicionar?registro={}", id.0)),
                reading_lists,
                authors,
                report_url,
                items,
                online,
                access: access.block,
                more_works: family.as_ref().map_or(0, |(_, more)| *more),
                family: family.map(|(line, _)| line),
                covers,
                hosts: hosts.hosts,
                parts: hosts.parts,
                work_links: links.work,
                edition_links: links.instance,
                subscriptions,
                on_the_way,
            });
            let page = crate::player::under(policy, page);
            // A patron's own alert buttons are never kept by a cache, nor is what depends on
            // who reads.
            kept_for(page, sight, signed_in || access.depends_on_reader)
        }
        Ok(Ok(None)) => missing(&state, id, viewer, |kept| format!("/record/{kept}")).await,
        _ => unavailable(),
    }
}

/// Where the page of a deposit is.
fn deposit_address(page: &DepositPage) -> String {
    format!("/repository/{:032x}", page.id.0)
}

/// The Instances the record page of `id` shows: those of its family, and itself.
fn with_its_family(id: InstanceId, family: Option<&FamilyLine>) -> Vec<InstanceId> {
    (family.into_iter())
        .flat_map(|line| &line.works)
        .flat_map(|work| &work.instances)
        .map(|instance| InstanceId(instance.id))
        .chain([id])
        .collect()
}

/// The name and the address of the licence of a deposit.
fn licence_shown(t: &I18n, page: &DepositPage) -> Option<(String, Option<&'static str>)> {
    let licence = page.licence?;
    let name = crate::repository_staff::terms::name(t, licence);
    Some((name, licence.address()))
}

/// The covers of `id`, main cover first, or else its outside address; covers that cannot
/// be read leave the record without them, as the record stays readable (covers.md,
/// items 10 and 27).
pub(crate) fn record_covers(state: &AppState, id: InstanceId) -> Vec<CoverLink> {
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
    let port = &state.modules.repository()?.port;
    let deposit = port.for_instance(id).ok().flatten()?;
    port.page(deposit).ok()
}

/// The day the full text of `id` opens, while its record shows without it
/// (docs/specs/repository/academic-output.md, item 3).
fn opens_on(state: &AppState, id: InstanceId) -> Option<jiff::civil::Date> {
    let port = &state.modules.repository()?.port;
    port.opens_on(id).ok().flatten()
}

/// The rows of the "Digital files" block: the current public files of `page`, already in
/// order (stage 5, item 9).
fn digital_files(t: &I18n, page: &DepositPage) -> Vec<DigitalFile> {
    let current = || {
        page.files
            .iter()
            .filter_map(|(file, current)| Some((file, current.as_ref()?)))
    };
    let shelved: Vec<_> = current()
        .map(|(file, current)| {
            let version = current.version;
            let download = format!(
                "/repository/{:032x}/files/{:032x}/versions/{}",
                version.deposit.0, version.file.0, version.seq
            );
            crate::player::Shelved {
                id: file.id,
                label: &file.label,
                name: &current.name,
                media_type: &current.media_type,
                view: format!("{download}?view=1"),
                download,
            }
        })
        .collect();
    let mut views = crate::player::views(&shelved, &page.texts);
    current()
        .zip(&shelved)
        .map(|((file, current), shelved)| DigitalFile {
            label: file.label.clone(),
            role_key: match file.role {
                FileRole::Primary => "desk-primary",
                FileRole::Supplement => "desk-supplement",
                FileRole::Administrative => "desk-administrative",
                FileRole::Label => "desk-label",
            },
            format: file_format_badge(file_format(&current.media_type)),
            size: size_text(t, current.bytes),
            view: views.remove(&file.id),
            download_url: shelved.download.clone(),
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
/// change without this record's version. The cache holds public records only, so it is not
/// asked for a patron the rules do not hold for. `Err` when the catalog or the template
/// failed.
fn rendered_record(
    state: &AppState,
    id: InstanceId,
    sight: OpacSight,
) -> Result<Option<Shown>, ()> {
    let catalog = &*state.inner.opac.catalog;
    let cache = &state.inner.records;
    // The version is read before the record: if the record changes in between, the newer
    // body is kept under the older version and simply rendered again next time.
    let version = match sight {
        OpacSight::Public => match catalog.public_version(id).map_err(drop)? {
            Some(version) => Some(version),
            None => return Ok(None),
        },
        OpacSight::Exempt | OpacSight::Inside | OpacSight::InsideExempt => None,
    };
    let codes = catalog.codes().map_err(drop)?;
    let t = &state.inner.i18n;
    // The notes are read with the Items, since they change without the record's version.
    let notes = catalog.item_notes(id).map_err(drop)?;
    let addresses = catalog.item_addresses(id).map_err(drop)?;
    let walks = crate::next_shelf::offered(state);
    let today = crate::patrons::today(state);
    let lines = |items: &[ItemView]| -> Vec<ItemLine> {
        items
            .iter()
            .map(|item| {
                let note = notes.get(&item.id).and_then(|notes| notes.public.clone());
                let shelf = walks
                    .then(|| crate::next_shelf::address(id, item))
                    .flatten();
                ItemLine {
                    address: (addresses.get(&item.id))
                        .filter(|address| is_link_address(address))
                        .cloned(),
                    ..item_line(t, item, &codes, note, shelf)
                }
            })
            .collect()
    };
    let canvas = |head: FamilyHead| -> Result<Option<Canvas>, ()> {
        let listing = &*state.inner.staff_ports.listing;
        let family = opac::family(listing, head, id, sight).map_err(drop)?;
        Ok(family.map(|family| {
            (
                family_line(&family.row, &codes, t, today),
                family.more_works,
            )
        }))
    };
    let hidden_notes = t.portal().hidden_notes;
    let kept = version.and_then(|version| cache.get(id, t.language(), version, hidden_notes));
    if let Some(record) = kept {
        let mut items = opac::public_items(catalog, id).map_err(drop)?;
        for item in &mut items {
            item.stand_on(today);
        }
        let family = canvas(record.head)?;
        return Ok(Some((record, lines(&items), family)));
    }
    let Some(mut page) = opac::record(catalog, id, sight).map_err(drop)? else {
        return Ok(None);
    };
    for item in &mut page.items {
        item.stand_on(today);
    }
    let body = record_body(state, &page);
    let work_fields = body.as_work().render().map_err(drop)?;
    let edition_fields = body.as_edition().render().map_err(drop)?;
    let head = opac::head_of(&page.instance);
    let record = Arc::new(RenderedRecord {
        hidden_notes,
        title: page.instance.title.clone(),
        work: page.instance.work,
        work_fields,
        edition_fields,
        head,
        addresses: (page.instance.electronic_locations.iter())
            .filter(|location| matches!(location.kind, LocationKind::Resource))
            .cloned()
            .collect(),
        online: elzevir_app::description::has_online_access(&page.instance.electronic_locations),
        public: page.instance.is_public(),
        told: crate::found_by::Told::of(&page.instance),
    });
    if let Some(version) = version {
        cache.put(id, t.language(), version, Arc::clone(&record));
    }
    let family = canvas(head)?;
    Ok(Some((record, lines(&page.items), family)))
}

fn record_body<'a>(state: &'a AppState, page: &'a RecordPage) -> OpacRecordBody<'a> {
    let instance = &page.instance;
    let hidden = state.inner.i18n.portal().hidden_notes;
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
            .map(|contributor| ContributorText {
                icon: agent_icon(contributor.kind),
                name: &contributor.name,
                role: crate::concepts::role_of(
                    &state.inner.i18n,
                    contributor.role.as_deref(),
                    contributor.role_term.as_deref(),
                ),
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
        languages: instance
            .languages
            .iter()
            .map(|code| crate::concepts::language(&state.inner.i18n, code))
            .collect(),
        content_warnings: &instance.content_warnings,
        summaries: (instance.summary.iter().chain(&instance.other_summaries))
            .map(String::as_str)
            .collect(),
        audience: instance.audience.as_deref(),
        notes: notes(&instance.notes, |kind| {
            kind != NoteKind::Contents && !hidden.has(note_kind(kind))
        })
        .into_iter()
        .chain(
            (instance.typed_notes.iter())
                .filter(|note| note.kind.is_none_or(|kind| !hidden.has(kind)))
                .filter(|note| !note.kind.is_some_and(is_detail))
                .map(|note| note.text.as_str()),
        )
        .collect(),
        contents: notes(&instance.notes, |kind| {
            kind == NoteKind::Contents && !hidden.has(note_kind(kind))
        }),
        details: details(&state.inner.i18n, instance, hidden),
        related: related_links(state, &instance.electronic_locations),
    }
}

/// The types of note that show under "More details", each with its name, in their order
/// (docs/specs/opac/search-and-record.md, item 7b). The others are among the notes.
const DETAIL_NOTES: [&str; 7] = [
    "participants",
    "credits",
    "award",
    "binding",
    "suppl",
    "refcitation",
    "citeas",
];

fn is_detail(kind: &str) -> bool {
    DETAIL_NOTES.contains(&kind)
}

/// "More details": the edition, the physical description, the properties the record has of
/// the public list, and the notes that say what they are (item 7b).
fn details(t: &I18n, instance: &InstanceView, hidden: HiddenNotes) -> Vec<RecordDetail> {
    let written = [
        ("opac-record-edition", &instance.edition),
        ("opac-record-physical", &instance.physical),
    ];
    let written = written
        .into_iter()
        .filter_map(|(key, text)| Some((t.get(key), vec![text.clone()?])));
    let properties = instance.details.iter().map(|detail| {
        let label = elzevir_data::bibframe::property(detail.property).map_or_else(
            || detail.property.to_owned(),
            |property| t.ontology(property.name, property.label),
        );
        let values = (detail.values.iter())
            .filter_map(|value| crate::card_summary::value_text(t, value))
            .collect();
        (label, values)
    });
    let notes = DETAIL_NOTES.iter().filter_map(|kind| {
        let texts = (instance.typed_notes.iter())
            .filter(|note| note.kind == Some(*kind) && !hidden.has(kind))
            .map(|note| note.text.clone())
            .collect();
        Some((crate::card_summary::note_kind_label(t, kind)?, texts))
    });
    written
        .chain(properties)
        .chain(notes)
        .filter(|(_, values): &(String, Vec<String>)| !values.is_empty())
        .map(|(label, values)| RecordDetail { label, values })
        .collect()
}

/// The electronic locations of `locations` that are related resources, in order
/// (search-and-record.md, items 22 and 23).
fn related_links<'a>(state: &AppState, locations: &'a [ElectronicLocation]) -> Vec<OnlineLink<'a>> {
    let full_text = state.full_text();
    locations
        .iter()
        .filter_map(|location| {
            let LocationKind::Related { notes } = &location.kind else {
                return None;
            };
            Some(OnlineLink {
                address: &location.address,
                link: location.is_link(),
                through: (full_text.proxy.as_ref())
                    .and_then(|proxy| proxy.through(&location.address)),
                notes: notes.iter().map(String::as_str).collect(),
            })
        })
        .collect()
}

/// The name the library's choice gives to the notes of `kind`
/// (docs/specs/catalog/opac-visibility.md, item 30).
pub(crate) const fn note_kind(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::General => "general",
        NoteKind::Contents => "contents",
        NoteKind::Local => "local",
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
fn item_line(
    t: &I18n,
    item: &ItemView,
    codes: &CodeLists,
    note: Option<String>,
    shelf_page: Option<String>,
) -> ItemLine {
    let state = item.state();
    // The staff card's signal, except that a lost Item reads as lost, as its status
    // text does, even while on loan.
    let shelf = if item.status.lost == 0 {
        item.signal()
    } else {
        item.status.signal()
    };
    ItemLine {
        branch: branch_shown(t, item, codes),
        location: item.location.map(|id| codes.location(id).to_owned()),
        call_number: item.call_number.clone(),
        shelf: shelf_page,
        available: state.is_available(),
        status: if codes.is_read_here(&state) {
            t.get("item-status-read-here")
        } else {
            status_text(t, item)
        },
        icon: signal_icon(shelf),
        signal: crate::catalog::signal(shelf).0,
        note,
        address: None,
    }
}

/// The branch of a copy as the library chose to show it: where it is now, where it belongs, or
/// both when they differ (docs/specs/opac/branches.md, item 1).
///
/// Koha: `opac-detail.tt`, with `OpacLocationBranchToDisplay`.
fn branch_shown(t: &I18n, item: &ItemView, codes: &CodeLists) -> String {
    let (home, now) = (
        codes.branch(item.home_branch),
        codes.branch(item.holding_branch),
    );
    match t.portal().copies_show {
        ItemPlace::Home => home.to_owned(),
        ItemPlace::Both if home != now => {
            t.get_texts("opac-copy-branches", &[("now", now), ("home", home)])
        }
        ItemPlace::Holding | ItemPlace::Both => now.to_owned(),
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
        (Some(LoanedUntil::Day(due)), _) => {
            t.get_with("item-status-on-loan", "date", &shown(t, due))
        }
        (Some(LoanedUntil::Unread), _) => t.get("shelf-signal-on-loan"),
        (None, Movement::InTransit) => t.get("item-status-in-transit"),
        (None, Movement::OnHoldShelf) => t.get("item-status-on-hold"),
        (None, Movement::Shelved | Movement::InKit) => t.get(status_key(item.status_shown())),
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
    } else if status.not_for_loan == elzevir_app::order_line_items::ON_ORDER {
        // Made when its order line was saved, until it is received (orders.md, item 18).
        "item-status-on-order"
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

/// The answer for record `id`, which the OPAC does not show: that it was withdrawn, when it
/// was public and left the catalog, else that there is none (docs/specs/catalog/
/// record-bin.md, item 57). Nothing says what the record was. One merged into another leads
/// to `address` of the one that stayed (docs/specs/catalog/record-merge.md, item 39).
pub(crate) async fn missing(
    state: &AppState,
    id: InstanceId,
    viewer: Viewer,
    address: impl FnOnce(i64) -> String,
) -> Response {
    match why_missing(state, id, viewer).await {
        Some(opac::Missing::Merged(kept)) => merged(
            &address(kept.0),
            StatusCode::MOVED_PERMANENTLY.into_response(),
        ),
        Some(opac::Missing::Withdrawn) => {
            let page = OpacWithdrawn {
                t: &state.inner.i18n,
            };
            match page.render() {
                Ok(html) => gone(Html(html).into_response()),
                Err(_) => unavailable(),
            }
        }
        Some(opac::Missing::Unknown) => not_found(state),
        None => unavailable(),
    }
}

/// Why the OPAC has no page for `id`; `None` when the catalog cannot be read.
pub(crate) async fn why_missing(
    state: &AppState,
    id: InstanceId,
    viewer: Viewer,
) -> Option<opac::Missing> {
    let worker_state = state.clone();
    let read = move || {
        let sight = crate::opac_rules::sight_of(&worker_state, viewer);
        opac::missing(&*worker_state.inner.opac.catalog, id, sight)
    };
    tokio::task::spawn_blocking(read).await.ok()?.ok()
}

/// `answer` as 301 to `address`, of the record another was merged into. A browser keeps a
/// 301 for good, and the merge may be undone or the record be one that only some patrons
/// see, so nothing stores the answer.
pub(crate) fn merged(address: &str, mut answer: Response) -> Response {
    let Ok(address) = HeaderValue::from_str(address) else {
        return unavailable();
    };
    *answer.status_mut() = StatusCode::MOVED_PERMANENTLY;
    let headers = answer.headers_mut();
    headers.insert(header::LOCATION, address);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

/// `answer` as 410. A cache may keep a 410 by itself, and the record may come back, so it
/// asks again each time.
pub(crate) fn gone(mut answer: Response) -> Response {
    *answer.status_mut() = StatusCode::GONE;
    answer
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    answer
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
        let keys: BTreeSet<_> = statuses.into_iter().map(status_key).collect();
        assert_eq!(keys.len(), statuses.len());
        for key in keys {
            assert!(t.has(key), "{key}");
        }
    }
}
