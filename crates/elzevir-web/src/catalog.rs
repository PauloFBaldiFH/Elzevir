// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff catalog listing: browse and search on one screen
//! (docs/specs/catalog/listing.md).

use elzevir_app::authorities::AuthorityReader;
use std::collections::BTreeMap;
use std::sync::Arc;

use elzevir_app::history::HistoryReader;
use elzevir_app::hub_series::looks_like_series;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use elzevir_app::advanced_search::Rows;
use elzevir_app::browse::{BrowseField, BrowseFrom, BrowsePage};
use elzevir_app::catalog::{CatalogReader, CodeLists, LoanedUntil, ShelfSignal, StatementReader};
use elzevir_app::covers::ShownCover;
use elzevir_app::editing::CatalogEditor;
use elzevir_app::export::{
    Addressed, ExportFailure, ExportOptions, RecordExportError, RecordFormat, RecordSource,
    TooLong, export_record,
};
use elzevir_app::field_search::FieldQuery;
use elzevir_app::items::ItemGridSource;
use elzevir_app::listing::{
    self, CatalogListing, FamilyCursor, FamilyHead, FamilyRow, InstanceRow, ItemPill, Match,
    OwnItems, Scan, ShownAgent, ShownSubject, SignalCount, WorkRow,
};
use elzevir_app::quality_rules::QualityRules;
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
use elzevir_app::repository::DiscoveryReader;
use elzevir_app::search::{
    DayRange, Facet, FacetCounts, Filter, SearchIndex, SearchQuery, SearchScope, Sort, YearRange,
};
use elzevir_app::search_place::placed;
use elzevir_app::staff::Permission;
use elzevir_app::suggestions::AuthoritySuggestions;
use elzevir_app::worklist::{self, SavedList, WorkList, WorkListQuery, WorkListReader};
use elzevir_domain::catalog::{AgentKind, BranchId, InstanceId};
use elzevir_domain::serial::cover_code::{CoverCode, Issn};
use elzevir_web_templates::{
    AuthorityLine, BatchChoices, BlockOffer, CompactMeta, Cord, FacetStrip, FamilyLine,
    HeadingsView, HubLine, I18n, InstanceLine, ListAdding, PhotoSubjects, PillLine, ResultWalk,
    ScanLine, SignalCountLine, SourceSlot, StaffCatalog, WorkLine, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::icons::{
    NO_CONTENT, agent_icon, content_badge, item_icon, material_badges, signal_icon, subject_icon,
};
use crate::incomplete::{Missing, PageMisses};
use crate::patron_card::{ZoomScreen, zoom};
use crate::staff::current_session;
use crate::{AppState, render};
use crate::{concepts, facets, saved_searches};

/// What the staff listing reads.
#[derive(Clone)]
pub struct StaffPorts {
    /// Families of the catalog.
    pub listing: Arc<dyn CatalogListing>,
    /// Stored records, for exporting one.
    pub records: Arc<dyn RecordSource + Send + Sync>,
    /// Edits from the screen (docs/specs/catalog/editing.md, items 16 to 24).
    pub editor: Arc<dyn CatalogEditor + Send + Sync>,
    /// Existing agents and subjects suggested while cataloguing.
    pub suggestions: Arc<dyn AuthoritySuggestions + Send + Sync>,
    /// The Items of an Instance as the grid edits them (docs/specs/catalog/items.md).
    pub items: Arc<dyn ItemGridSource>,
    /// The statements of any entity, for the forms of a Hub and an Item
    /// (docs/specs/catalog/complete-bibframe.md, step 6c).
    pub statements: Arc<dyn StatementReader + Send + Sync>,
    /// Who changed a Work or an Instance (docs/specs/catalog/history.md).
    pub history: Arc<dyn HistoryReader>,
    /// The agents and subjects the authorities column edits (docs/specs/catalog/authorities.md).
    pub authorities: Arc<dyn AuthorityReader>,
    /// The families of the work lists (docs/specs/catalog/facets.md, part c).
    pub work_lists: Arc<dyn WorkListReader>,
}

/// Query string of `/equipe/acervo`.
pub(crate) struct CatalogParams {
    q: String,
    /// The ISSN of the serial's cover read in the box, which is what is searched
    /// (docs/specs/catalog/barcode-scan.md, item 4.4).
    cover: Option<Issn>,
    /// Browsing: the family the page starts after.
    after: Option<String>,
    /// Browsing: the family the page starts at.
    at: Option<FamilyHead>,
    /// Searching: the hit the page starts from.
    from: Option<String>,
    /// The filters in force (facetas.md, item 4).
    filters: Vec<Filter>,
    /// The filters with the place as the branches it stands for
    /// (docs/specs/opac/branches.md, item 5), once [`Self::narrowed`] read them.
    placed: Vec<Filter>,
    /// The years of publication kept (advanced-search.md, item 3).
    years: Option<YearRange>,
    /// The acquisition range (advanced-search.md, item 47).
    acquired: Option<DayRange>,
    /// The expected property the records kept miss (quality-rules.md, item 19).
    incomplete: Option<Missing>,
    /// Those records, once the database said which.
    within: Option<Vec<InstanceId>>,
    /// The advanced rows (advanced-search.md, item 6).
    rows: Rows,
    /// The rows joined, unless they are the plain search box (advanced-search.md, item 11).
    advanced: Option<FieldQuery>,
    /// The order asked for (advanced-search.md, item 10).
    sort: Option<Sort>,
    /// The one the library chose to start in, while none is asked for (item 10a).
    starts: Option<Sort>,
    /// Whether the advanced search panel opens shown (advanced-search.md, item 13).
    advanced_open: bool,
    /// The work list asked for, which text and filters override (facetas.md, item 14).
    list: Option<WorkList>,
    /// The field row 1 browses and where its page starts (advanced-search.md, item 58).
    browse: Option<(BrowseField, BrowseFrom)>,
}

/// The order `kept` says a search starts in; `None` for the default
/// (docs/specs/catalog/advanced-search.md, item 10a).
pub(crate) fn starting_order(kept: &std::sync::atomic::AtomicU8) -> Option<Sort> {
    let place = kept.load(std::sync::atomic::Ordering::Relaxed);
    Sort::ALL
        .into_iter()
        .find(|order| *order as u8 == place)?
        .starting()
}

impl CatalogParams {
    /// Reads the parameters, the last of each name winning, and every filter; those of the
    /// deposits only when the institution has a `repository`. Without one they find
    /// nothing, as where there are no deposits: a filter merely dropped would make a batch
    /// wider than the search it came from (docs/specs/operations/modules.md, item 18).
    pub(crate) fn from_pairs(pairs: &[(String, String)], repository: bool) -> Self {
        let last = |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        let rows = Rows::from_pairs(pairs, true);
        let advanced = if rows.is_box() { None } else { rows.query() };
        let browse = elzevir_app::browse::browsed(&rows, pairs);
        let q = last("q").unwrap_or_default();
        let mut filters = facets::filters_of(pairs);
        let asked = filters.len();
        filters.retain(|filter| repository || !filter.facet.is_of_repository());
        Self {
            browse,
            cover: CoverCode::barcode(&q).map(|code| code.issn),
            q,
            after: last("after"),
            at: last("at").as_deref().and_then(FamilyHead::from_name),
            from: last("from"),
            within: (filters.len() < asked).then(Vec::new),
            placed: filters.clone(),
            filters,
            years: facets::years_of(pairs),
            acquired: facets::acquired_of(pairs),
            incomplete: last(crate::incomplete::PARAM)
                .as_deref()
                .and_then(Missing::parse),
            rows,
            advanced,
            sort: last(facets::SORT_PARAM)
                .as_deref()
                .and_then(Sort::from_name),
            starts: None,
            advanced_open: last("advanced").as_deref() == Some("1"),
            list: last(facets::LIST_PARAM)
                .as_deref()
                .and_then(WorkList::from_name),
        }
    }

    /// The words the box asks for: what was typed, or the ISSN of the cover that was read.
    fn words(&self) -> &str {
        self.cover.as_ref().map_or(&self.q, Issn::as_str)
    }

    /// What the index is asked: the box's text, or the rows joined when they are more
    /// than the box, with the filters and the range.
    pub(crate) fn asked(&self) -> SearchQuery<'_> {
        // Browsing lists the whole catalog's headings; the panel counts the whole catalog.
        if self.browse.is_some() {
            return SearchQuery::words("");
        }
        SearchQuery {
            text: if self.advanced.is_some() {
                ""
            } else {
                self.words()
            },
            rows: self.advanced.as_ref(),
            filters: &self.placed,
            years: self.years,
            sort: self.sort.or(self.starts),
            acquired: self.acquired,
            within: self.within.as_deref(),
        }
    }

    /// The same, listed in `order` while the address asks for none.
    pub(crate) fn starting_in(self, order: Option<Sort>) -> Self {
        Self {
            starts: order,
            ..self
        }
    }

    /// Whether only the records that miss a property are kept.
    pub(crate) const fn misses(&self) -> bool {
        self.incomplete.is_some()
    }

    /// The name of the saved list asked for, when it is one.
    pub(crate) fn saved_list(&self) -> Option<String> {
        self.list
            .filter(|list| matches!(list, WorkList::Saved(_)))
            .map(WorkList::name)
    }

    /// What the store reads for the work list asked for, when there is one.
    pub(crate) fn work_list(
        &self,
        state: &AppState,
        session: &crate::session::ActiveSession,
    ) -> Option<WorkListQuery> {
        let zone = &state.inner.config.time_zone;
        let (_, query) = list_query(self.list?, session.identity.id, zone)?;
        Some(query)
    }

    /// What the strip and the next page's link carry.
    pub(crate) fn listing(&self) -> facets::Asked<'_> {
        facets::Asked {
            path: facets::STAFF_LISTING,
            query: &self.rows.first.text,
            rows: &self.rows,
            filters: &self.filters,
            years: self.years,
            acquired: self.acquired,
            sort: self.sort,
            incomplete: self.incomplete.as_ref(),
        }
    }

    /// The parameters with the records the filter "To fill in" keeps, read from the
    /// database now (quality-rules.md, items 20 and 21). Blocking.
    pub(crate) fn narrowed(mut self, state: &AppState) -> Result<Self, ()> {
        if self
            .filters
            .iter()
            .any(|filter| filter.facet == Facet::Place)
        {
            let codes = state.inner.opac.catalog.codes().map_err(drop)?;
            let looks_at = state.inner.i18n.portal().place_looks_at;
            self.placed = placed(&self.filters, &codes, looks_at);
        }
        // Asked of what is not there, it already finds nothing.
        let nothing = self.within.is_some();
        let kept = crate::incomplete::kept(state, self.incomplete.as_ref()).map_err(drop)?;
        if kept.is_none() {
            self.incomplete = None;
        }
        if !nothing {
            self.within = kept.map(|kept| kept.instances);
        }
        Ok(self)
    }
}

/// What one request of the listing reads.
struct Read {
    page: Page,
    codes: CodeLists,
    counts: Option<FacetCounts>,
    /// The saved lists and searches; empty for rows alone.
    saved: Saved,
    params: CatalogParams,
    /// The corrected rows, when a search with words found nothing (advanced-search.md,
    /// item 60).
    suggestion: Option<Rows>,
    /// What a search that found nothing left out to find what the page shows (search.md,
    /// item 5d).
    fewer: Option<elzevir_web_templates::FewerWordsLine>,
}

impl Read {
    /// The words of the first page of a search by words alone, with no filter.
    fn searches_words(&self) -> Option<&str> {
        let params = &self.params;
        let alone = SearchQuery::words(params.words());
        // The order the library starts in asks nothing (advanced-search.md, item 10a).
        let asked = SearchQuery {
            sort: params.sort,
            ..params.asked()
        };
        (matches!(self.page, Page::Search(_, Scan::Text))
            && params.from.is_none()
            && asked == alone)
            .then(|| params.words())
    }
}

/// What the team saved, for the strip and the selection bar.
#[derive(Default)]
struct Saved {
    lists: Vec<SavedList>,
    searches: Vec<elzevir_app::saved_searches::SavedSearch>,
}

/// One page, as read.
enum Page {
    Browse(listing::ListingPage),
    /// A search, with what its text was taken for.
    Search(listing::SearchPage, Scan),
    /// A work list.
    List(worklist::ListPage, WorkList),
    /// A page of a field's headings (advanced-search.md, item 58).
    Headings(BrowsePage, BrowseField),
}

impl Page {
    /// The families of the page.
    fn rows(&self) -> &[FamilyRow] {
        match self {
            Self::Browse(page) => &page.rows,
            Self::Search(page, _) => &page.rows,
            Self::List(page, _) => &page.rows,
            Self::Headings(..) => &[],
        }
    }
}

/// Whether the library chose to lead from a result to the next.
fn result_walk(state: &AppState) -> ResultWalk {
    let chosen = &state.inner.browse_results;
    if chosen.load(std::sync::atomic::Ordering::Relaxed) {
        ResultWalk::Offered
    } else {
        ResultWalk::Hidden
    }
}

/// Whether the blocks offer what `permission` allows.
fn offer(session: &crate::session::ActiveSession, permission: Permission) -> BlockOffer {
    if session.identity.can(permission) {
        BlockOffer::Offered
    } else {
        BlockOffer::Hidden
    }
}

/// The main cover of each Instance of `page`, read for all at once. Without covers, or
/// when they cannot be read, the page shows the placeholders (covers.md, item 11).
fn main_covers(state: &AppState, page: &Page) -> BTreeMap<InstanceId, ShownCover> {
    let Some(covers) = &state.covers else {
        return BTreeMap::new();
    };
    covers
        .main_covers(&page_instances(page))
        .unwrap_or_default()
}

/// Every Instance of a page's rows.
fn page_instances(page: &Page) -> Vec<InstanceId> {
    page.rows()
        .iter()
        .flat_map(|row| row.works.iter())
        .flat_map(|work| work.instances.iter())
        .map(|instance| instance.id)
        .collect()
}

/// The deposit state of each Instance of a page that has a deposit, read when the canvas
/// draws digital files (docs/specs/repository/deposit.md, stage 5, item 16).
pub(crate) type DepositStates = BTreeMap<InstanceId, elzevir_app::repository::DepositState>;

/// `line` with the main cover of each of its Instances, read for all at once: the OPAC
/// canvas draws them as the staff card does (search-and-record.md, item 21). Covers that
/// cannot be read leave the placeholders.
pub(crate) fn with_main_covers(state: &AppState, line: FamilyLine) -> FamilyLine {
    let Some(covers) = &state.covers else {
        return line;
    };
    let instances: Vec<InstanceId> = line
        .works
        .iter()
        .flat_map(|work| work.instances.iter())
        .map(|instance| InstanceId(instance.id))
        .collect();
    // Unreadable covers leave the placeholders, as on the staff page (covers.md, item 11).
    let found = covers.main_covers(&instances).unwrap_or_default();
    with_covers(line, &found)
}

/// Puts each Instance's main cover on its line (covers.md, item 11).
/// The notice "New → Digital deposit" lands with (deposit.md, stage 5, item 17).
fn new_notice(
    state: &AppState,
    can_catalogue: bool,
    pairs: &[(String, String)],
) -> Option<&'static str> {
    let asked = pairs
        .iter()
        .any(|(name, value)| name == "novo" && value == "deposito");
    (asked && can_catalogue && state.modules.repository_desk().is_some())
        .then_some("digital-card-new-notice")
}

/// What a page's lines carry besides their rows, read with them.
struct Decor {
    /// The day, for where each Item stands (course-reserves.md, item 23).
    today: Date,
    /// Each Instance's main cover (covers.md, item 11).
    covers: BTreeMap<InstanceId, ShownCover>,
    /// Each Instance's deposit, when the canvas draws digital files.
    deposits: Option<DepositStates>,
    /// Each Instance's hosts and part count (parts-and-host.md, items 19 and 20).
    hosts: crate::host_parts::PageHosts,
    /// How many subscriptions each Instance has (history-and-alerts.md, item 9).
    subscriptions: BTreeMap<InstanceId, usize>,
    /// How many order lines buy each Instance, for staff who see them (orders.md, item 24).
    orders: BTreeMap<InstanceId, usize>,
    /// What each record misses, for who may fill it (quality-rules.md, item 16).
    misses: PageMisses,
    /// What the library expects, for the strip's menu.
    rules: QualityRules,
    /// How many loans and holds each Instance has (listing.md, item 45m).
    used: BTreeMap<InstanceId, elzevir_app::record_use::RecordUse>,
    /// Whether the account may open the queue of a title (holds.md, item 59).
    opens_queue: bool,
    /// The Works with no Instance that the words found (moving.md, item 29).
    lone: Option<crate::lone_works::Found>,
}

impl Decor {
    /// A row as the listing draws it.
    fn line(&self, row: &FamilyRow, codes: &CodeLists, t: &I18n) -> FamilyLine {
        let line = with_covers(family_line(row, codes, t, self.today), &self.covers);
        let line = crate::host_parts::with_hosts(line, &self.hosts);
        let line = crate::serials::instance_subscriptions::with_counts(line, &self.subscriptions);
        let line = crate::record_order_lines::with_counts(line, &self.orders);
        let line = crate::incomplete::with_marks(line, &self.misses, t);
        let line = crate::record_use::with_counts(line, &self.used, self.opens_queue);
        with_deposits(line, self.deposits.as_ref())
    }
}

/// `line` with each Instance's "Digital files" card or offer, when the canvas draws them.
fn with_deposits(mut line: FamilyLine, deposits: Option<&DepositStates>) -> FamilyLine {
    let Some(deposits) = deposits else {
        return line;
    };
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        instance.digital = deposits.get(&InstanceId(instance.id)).map_or(
            elzevir_web_templates::DigitalFiles::Offer,
            |state| elzevir_web_templates::DigitalFiles::Deposit {
                state_key: crate::repository_staff::state_key(*state),
            },
        );
    }
    line
}

fn with_covers(mut line: FamilyLine, covers: &BTreeMap<InstanceId, ShownCover>) -> FamilyLine {
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        let shown = covers.get(&InstanceId(instance.id));
        instance.cover_image = shown.map(ShownCover::thumbnail_url);
        instance.cover_sketch = shown
            .and_then(ShownCover::sketch)
            .map(|sketch| sketch.as_str().to_owned());
    }
    line
}

/// The ports a page reads, borrowed.
struct Readers<'a> {
    /// The families to show, with the Items the account asked for (listing.md, item 23b).
    listing: &'a dyn CatalogListing,
    /// The families with every Item, for a code that was read.
    whole: &'a dyn CatalogListing,
    index: &'a dyn SearchIndex,
    catalog: &'a dyn CatalogReader,
    work_lists: &'a dyn WorkListReader,
    /// The repository, for the names of its digital collections (deposit.md, stage 5,
    /// item 22).
    repository: Option<&'a dyn DiscoveryReader>,
}

impl<'a> Readers<'a> {
    fn of(state: &'a AppState) -> Self {
        Self {
            listing: &*state.inner.staff_ports.listing,
            whole: &*state.inner.staff_ports.listing,
            index: &*state.inner.opac.index,
            catalog: &*state.inner.opac.catalog,
            work_lists: &*state.inner.staff_ports.work_lists,
            repository: state
                .modules
                .repository()
                .map(|access| &*access.port as &dyn DiscoveryReader),
        }
    }
}

/// The rows of one page: a work list, a stretch of the catalog or a search. Blocking.
fn read_rows(
    readers: &Readers<'_>,
    params: &CatalogParams,
    list: Option<(WorkList, WorkListQuery)>,
    plain: bool,
) -> Result<Page, ()> {
    let Readers {
        listing,
        whole,
        index,
        work_lists,
        ..
    } = *readers;
    let filters = &params.filters;
    if let Some((field, from)) = &params.browse {
        readers
            .index
            .browse(*field, from, SearchScope::Staff)
            .map(|page| Page::Headings(page, *field))
            .map_err(drop)
    } else if let Some((list, query)) = list.filter(|_| plain) {
        // A malformed offset is read as the first page.
        let from = params.from.as_deref().and_then(|from| from.parse().ok());
        worklist::page(work_lists, listing, query, from.unwrap_or(0))
            .map(|page| Page::List(page, list))
            .map_err(drop)
    } else if let Some(family) = params.at.filter(|_| plain) {
        listing::browse_at(listing, family)
            .map(Page::Browse)
            .map_err(drop)
    } else if plain {
        // A malformed cursor is read as the first page.
        let after = params.after.as_deref().and_then(FamilyCursor::from_token);
        listing::browse(listing, after.as_ref())
            .map(Page::Browse)
            .map_err(drop)
    } else if let Some(from) = &params.from {
        // A later page of a text search: the scan rule saw the first one.
        let from = from.parse::<usize>().unwrap_or(0);
        listing::search(index, listing, &params.asked(), from)
            .map(|page| Page::Search(page, Scan::Text))
            .map_err(drop)
    } else if !filters.is_empty()
        || params.years.is_some()
        || params.advanced.is_some()
        || params.within.is_some()
    {
        // A filtered or advanced search lists what passes; a code typed there is just text.
        listing::search(index, listing, &params.asked(), 0)
            .map(|page| Page::Search(page, Scan::Text))
            .map_err(drop)
    } else {
        // One field for everything (docs/specs/catalog/barcode-scan.md).
        let scan = listing::scan(listing, &params.q).map_err(drop)?;
        match &scan {
            // The Item in the reader's hand shows, whatever branch it is of.
            Scan::Known(owner) => listing::scanned_page(whole, &params.q, owner).map_err(drop),
            Scan::NewIsbn(_) | Scan::Text => {
                listing::search(index, listing, &params.asked(), 0).map_err(drop)
            }
        }
        .map(|page| Page::Search(page, scan))
    }
}

/// Reads one page of the listing and, unless only rows are asked for, a code was scanned
/// or the page is a work list, the facets of what it shows (facetas.md, items 11 and 17).
/// `list` is the work list asked for, as the store reads it. Blocking.
fn read_page(
    readers: &Readers<'_>,
    mut params: CatalogParams,
    list: Option<(WorkList, WorkListQuery)>,
    rows_only: bool,
) -> Result<Read, ()> {
    let Readers {
        index,
        catalog,
        work_lists,
        repository,
        ..
    } = *readers;
    let mut codes = catalog.codes().map_err(drop)?;
    let plain = params.asked().is_plain();
    // A work list has no facets; a scanned code's are dropped below. The counts already
    // use every core, so they run after the rows instead of on a thread of their own
    // (docs/performance/2026-12-otimizacao.md, step 1).
    let faceted = !(rows_only || plain && list.is_some());
    let mut page = read_rows(readers, &params, list, plain)?;
    // With all its words it finds nothing: without some of them it may.
    let mut fewer = None;
    if matches!(&page, Page::Search(found, Scan::Text) if found.total == 0)
        && let Some(found) = elzevir_app::fewer_words::fewer_words(
            index,
            &params.rows,
            params.asked(),
            SearchScope::Staff,
        )
        .map_err(drop)?
    {
        params.q.clone_from(&found.rows.first.text);
        params.rows = found.rows.clone();
        fewer = Some(crate::browse_view::fewer_line(found));
        page = read_rows(readers, &params, None, false)?;
    }
    let asked = params.asked();
    let counts = faceted
        .then(|| index.facets(&asked, SearchScope::Staff))
        .transpose()
        .map_err(drop)?;
    // A scanned code's page is that family alone.
    let counts = counts.filter(|_| !matches!(&page, Page::Search(_, Scan::Known(_))));
    codes.digital_collections =
        facets::digital_collection_names(repository, counts.as_ref(), &params.filters)
            .map_err(drop)?;
    let suggestion = match &page {
        Page::Search(found, Scan::Text) if found.total == 0 && !rows_only => {
            elzevir_app::spelling::suggestion(
                index,
                &params.rows,
                params.asked(),
                SearchScope::Staff,
            )
            .map_err(drop)?
        }
        _ => None,
    };
    let saved = if rows_only {
        Saved::default()
    } else {
        Saved {
            lists: work_lists.saved_lists().map_err(drop)?,
            searches: work_lists.saved_searches().map_err(drop)?,
        }
    };
    Ok(Read {
        page,
        codes,
        counts,
        saved,
        params,
        suggestion,
        fewer,
    })
}

/// The strip over a page: a work list's menu, or the facets of a search or browse page
/// when they were counted.
fn facet_strip(
    page: &Page,
    counts: Option<FacetCounts>,
    params: &CatalogParams,
    rows_only: bool,
    t: &I18n,
    codes: &CodeLists,
) -> Option<FacetStrip> {
    match (page, counts) {
        (Page::List(list, _), _) if !rows_only => Some(facets::list_strip(list.rows.is_empty())),
        (_, Some(counts)) => Some(facets::strip(
            params.listing(),
            counts,
            params.advanced_open,
            t,
            codes,
        )),
        _ => None,
    }
}

/// `GET /equipe/acervo?q=&after=&from=&f=&year_from=&year_to=`: the listing, or a search when `q` or a filter
/// is given, with the facets strip. An HTMX request for the next page gets only the rows.
pub(crate) async fn catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let params = CatalogParams::from_pairs(&pairs, state.has_repository())
        .starting_in(starting_order(&state.inner.staff_search_order));
    let Some(list) = params.list.map_or(Some(None), |list| {
        list_query(list, session.identity.id, &state.inner.config.time_zone).map(Some)
    }) else {
        return (StatusCode::SERVICE_UNAVAILABLE, "clock unavailable").into_response();
    };
    let rows_only = rows_only(&headers);
    let can_catalogue = session.identity.can(Permission::Cataloguing);
    let Some((
        Read {
            page,
            codes,
            counts,
            saved,
            params,
            suggestion,
            fewer,
        },
        mut decor,
    )) = read_with_covers(
        &state,
        params,
        list,
        rows_only,
        can_catalogue,
        crate::record_order_lines::sees_lines(&state, &session),
        crate::own_items::branch(&state, &session).await,
    )
    .await
    else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    decor.opens_queue = crate::staff_bar::waits_holds(&state, &session);
    let t = &state.inner.i18n;
    let strip = facet_strip(&page, counts, &params, rows_only, t, &codes);
    let strip = strip.map(|mut strip| {
        crate::incomplete::with_menu(&mut strip, &decor.rules, params.listing(), t);
        strip
    });
    let notice_key = new_notice(&state, can_catalogue, &pairs);
    let can_circulate = state.loans.is_some() && session.identity.can(Permission::OperateDesk);
    let (mut strip, batch) =
        with_saved(strip, &page, &saved.lists, &codes, can_catalogue, rows_only);
    let csrf = (can_catalogue && !rows_only).then_some(session.csrf.as_str());
    saved_searches::with_searches(&mut strip, &saved.searches, &pairs, &params.listing(), csrf);
    crate::last_fields::keep_and_offer(&state, &session, (&headers, &pairs), &params, &mut strip)
        .await;
    if let Some(strip) = &mut strip {
        link_whole_listing(strip, &state, &session, &params);
        strip.own_items = crate::own_items::switch(&state, &session, &uri, &codes);
    }
    let zoom = zoom(&headers, &session, ZoomScreen::Catalog);
    let shown = shown(&page, &params, &decor, &codes, t, can_catalogue);
    let title_holding = crate::title_holds::offered(&state, &session).await;
    let page = StaffCatalog {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        can_catalogue,
        block_deleting: offer(&session, Permission::DeleteRecords),
        block_merging: offer(&session, Permission::MergeRecords),
        browse_results: result_walk(&state),
        can_circulate,
        lend_served: crate::service::lend_served(&session).filter(|_| can_circulate),
        can_subscribe: state.subscriptions.is_some()
            && session.identity.can(Permission::CreateSubscriptions),
        title_holding,
        booking: adding(crate::bookings::manages(&state, &session)),
        copying: adding(crate::copies::handles(&state, &session)),
        list_adding: adding(crate::library_lists::keeps_library_lists(&state, &session)),
        reading_lists: adding(crate::courses::keeps(&state, &session)),
        photo_subjects: if crate::capture_station::suggests_subjects(&state, &session) {
            PhotoSubjects::Offered
        } else {
            PhotoSubjects::Hidden
        },
        query: shown.query,
        total: shown.total,
        scan: shown.scan,
        rows: shown.rows,
        next_url: shown.next_url,
        strip,
        batch,
        zoom,
        authority_sources: asked_servers(&state, session.identity.id),
        notice_key,
        headings: shown.headings,
        suggestion: suggestion
            .map(|fixed| crate::browse_view::suggestion(&fixed, params.listing())),
        fewer,
        lone: decor.lone.map(|found| crate::lone_works::line(t, found)),
    };
    respond(&page, rows_only)
}

/// Offers adding to lists only to who keeps them.
const fn adding(keeps: bool) -> ListAdding {
    if keeps {
        ListAdding::Offered
    } else {
        ListAdding::Hidden
    }
}

/// What the listing shows of the page read.
fn shown<'a>(
    page: &'a Page,
    params: &'a CatalogParams,
    decor: &Decor,
    codes: &CodeLists,
    t: &I18n,
    can_catalogue: bool,
) -> Shown<'a> {
    let lines = |rows: &[FamilyRow]| -> Vec<FamilyLine> {
        rows.iter().map(|row| decor.line(row, codes, t)).collect()
    };
    match page {
        Page::Browse(page) => Shown {
            query: "",
            total: None,
            scan: None,
            rows: lines(&page.rows),
            next_url: page
                .next
                .as_ref()
                .map(|next| format!("/equipe/acervo?after={}", url_encode(&next.token()))),
            headings: None,
        },
        Page::Search(page, scan) => Shown {
            // An advanced search's box shows row 1's text.
            query: if params.advanced.is_some() {
                &params.rows.first.text
            } else if params.cover.is_some() {
                // The box keeps the code that was read, not the ISSN it was searched by.
                params.q.trim()
            } else {
                &page.query
            },
            total: Some(page.total),
            scan: scan_line(scan, can_catalogue),
            rows: opened(lines(&page.rows)),
            next_url: page
                .next
                .map(|from| format!("{}&from={from}", params.listing().url())),
            headings: None,
        },
        Page::List(page, list) => Shown {
            query: "",
            total: None,
            scan: None,
            rows: lines(&page.rows),
            next_url: page
                .next
                .map(|from| format!("{}&from={from}", facets::list_url(*list))),
            headings: None,
        },
        Page::Headings(page, field) => Shown {
            query: &params.rows.first.text,
            total: None,
            scan: None,
            rows: Vec::new(),
            next_url: None,
            headings: Some(crate::browse_view::view(page, *field, params.listing())),
        },
    }
}

/// What a listing page shows of what it read.
struct Shown<'a> {
    query: &'a str,
    total: Option<usize>,
    scan: Option<ScanLine>,
    rows: Vec<FamilyLine>,
    next_url: Option<String>,
    headings: Option<HeadingsView>,
}

/// The addresses that take the whole listing elsewhere: to its Items, and to a batch of
/// changes for whoever catalogs.
fn link_whole_listing(
    strip: &mut FacetStrip,
    state: &AppState,
    session: &crate::session::ActiveSession,
    params: &CatalogParams,
) {
    if strip.families.is_some() && crate::items_found::lists_items(state, session) {
        let items = facets::Asked {
            path: facets::STAFF_ITEMS,
            ..params.listing()
        };
        strip.items_url = Some(items.url());
    }
    if session.identity.can(Permission::Cataloguing) {
        strip.batch_url = crate::record_batches::whole(state, session, params);
    }
}

/// The page, and the main cover of each of its Instances, read off the async runtime.
async fn read_with_covers(
    state: &AppState,
    params: CatalogParams,
    list: Option<(WorkList, WorkListQuery)>,
    rows_only: bool,
    catalogues: bool,
    sees_lines: bool,
    own: Option<BranchId>,
) -> Option<(Read, Decor)> {
    let reading = state.clone();
    let slot = state.search_slot().await;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let params = params.narrowed(&reading).ok()?;
        let mut readers = Readers::of(&reading);
        let own = own.map(|branch| OwnItems {
            listing: readers.whole,
            branch,
        });
        if let Some(own) = &own {
            readers.listing = own;
        }
        let read = read_page(&readers, params, list, rows_only).ok()?;
        let covers = main_covers(&reading, &read.page);
        let instances = page_instances(&read.page);
        let deposits = crate::repository_staff::deposit_states(&reading, catalogues, &instances);
        let hosts = crate::host_parts::page_hosts(&reading, &instances);
        let subscriptions =
            crate::serials::instance_subscriptions::page_counts(&reading, &instances);
        let orders = crate::record_order_lines::page_counts(&reading, sees_lines, &instances);
        let misses = crate::incomplete::page_misses(&reading, catalogues, &instances);
        let used = crate::record_use::page_counts(&reading, &instances);
        let lone = read
            .searches_words()
            .filter(|_| !rows_only)
            .and_then(|text| crate::lone_works::found(&reading, text));
        Some((
            read,
            Decor {
                today: crate::patrons::today(&reading),
                covers,
                deposits,
                hosts,
                subscriptions,
                orders,
                misses,
                rules: if rows_only {
                    QualityRules::default()
                } else {
                    crate::incomplete::in_force(&reading)
                },
                used,
                opens_queue: false,
                lone,
            },
        ))
    })
    .await
    .ok()
    .flatten()
}

/// The authority servers a form row searches (editing.md, item 51).
fn asked_servers(state: &AppState, staff: elzevir_app::staff::StaffId) -> Vec<SourceSlot> {
    state
        .authority_sources
        .as_ref()
        .map(|sources| sources(staff).authority_sources())
        .unwrap_or_default()
        .into_iter()
        .map(|server| SourceSlot {
            server: server.id.0,
            name: server.name,
        })
        .collect()
}

/// The search form swaps the whole list and picks it from a full page; the next-page loader
/// asks for the rows alone.
fn respond(page: &StaffCatalog<'_>, rows_only: bool) -> Response {
    if rows_only {
        match page.as_rows().render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response(),
        }
    } else {
        render(page)
    }
}

/// The strip with the saved lists' menu, and the batch actions of a cataloguer on a full
/// page (docs/specs/catalog/batch.md, items 16, 18 and 20).
fn with_saved(
    strip: Option<FacetStrip>,
    page: &Page,
    saved: &[SavedList],
    codes: &CodeLists,
    can_catalogue: bool,
    rows_only: bool,
) -> (Option<FacetStrip>, Option<BatchChoices>) {
    let shown = match page {
        Page::List(_, list) => Some(*list),
        _ => None,
    };
    let strip = strip.map(|mut strip| {
        facets::with_saved(&mut strip, saved, shown, can_catalogue);
        strip
    });
    // The saved list shown, if it still exists.
    let shown_saved = saved
        .iter()
        .find(|list| shown == Some(WorkList::Saved(list.id)))
        .map(|list| list.id);
    // The batch actions are only built on a full page: the next rows do not carry them.
    let batch =
        (can_catalogue && !rows_only).then(|| crate::batch::choices(codes, saved, shown_saved));
    (strip, batch)
}

/// Whether the request is the next-page loader's, which asks for the rows alone: the
/// search form swaps the whole list and targets `#families`.
fn rows_only(headers: &HeaderMap) -> bool {
    headers.contains_key("hx-request")
        && headers
            .get("hx-target")
            .is_none_or(|target| target != "families")
}

/// What the store reads for `list`, asked by `staff`; `None` only if the clock is out of
/// the calendar's range.
fn list_query(
    list: WorkList,
    staff: elzevir_app::staff::StaffId,
    time_zone: &jiff::tz::TimeZone,
) -> Option<(WorkList, WorkListQuery)> {
    let query = match list {
        WorkList::Recent => WorkListQuery::TouchedBy(staff),
        WorkList::ImportedToday => WorkListQuery::ImportedSince(today_began(time_zone)?),
        WorkList::Saved(saved) => WorkListQuery::Saved(saved),
    };
    Some((list, query))
}

/// When today began in the library's time zone (facetas.md, item 16); `None` only if
/// the clock is out of the calendar's range.
fn today_began(time_zone: &jiff::tz::TimeZone) -> Option<jiff::Timestamp> {
    jiff::Timestamp::now()
        .to_zoned(time_zone.clone())
        .start_of_day()
        .ok()
        .map(|start| start.timestamp())
}

/// What the page's script does with a scanned code (bipe.md, items 7 and 8): the grid of
/// a known code's Instance, or a new family for an unknown ISBN, for cataloguers.
fn scan_line(scan: &Scan, can_catalogue: bool) -> Option<ScanLine> {
    match scan {
        Scan::Known(owner) => Some(ScanLine {
            kind: "known",
            instance: Some(owner.instance.0),
            item: owner.item.map(|item| item.0),
            isbn: None,
        }),
        Scan::NewIsbn(isbn) if can_catalogue => Some(ScanLine {
            kind: "new-isbn",
            instance: None,
            item: None,
            isbn: Some(isbn.clone()),
        }),
        Scan::NewIsbn(_) | Scan::Text => None,
    }
}

/// A search opens the first family it found an Instance in (listagem.md, item 32).
fn opened(mut rows: Vec<FamilyLine>) -> Vec<FamilyLine> {
    if let Some(first) = rows.iter_mut().find(|row| {
        row.works
            .iter()
            .any(|work| work.instances.iter().any(|instance| instance.found))
    }) {
        first.open = true;
    }
    rows
}

/// Query string of the one-record export.
#[derive(Deserialize)]
pub(crate) struct ExportParams {
    format: Option<String>,
}

/// `GET /equipe/acervo/instancia/{id}/marc?format=marc21|marcxml`: one record as an
/// attachment (docs/specs/catalog/listing.md, items 33 to 36).
pub(crate) async fn export_marc(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ExportParams>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(format) = RecordFormat::of(params.format.as_deref()) else {
        return (StatusCode::BAD_REQUEST, "unknown format").into_response();
    };
    let records = addressed_records(&state, &headers);
    let written = tokio::task::spawn_blocking(move || {
        export_record(
            &records,
            InstanceId(id),
            format,
            &ExportOptions::default().limits,
        )
    })
    .await;
    match written {
        Ok(Ok(Some(bytes))) => (
            [
                (header::CONTENT_TYPE, format.content_type().to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!(
                        "attachment; filename=\"elzevir-{id}{}\"",
                        format.file_suffix()
                    ),
                ),
            ],
            bytes,
        )
            .into_response(),
        Ok(Ok(None)) => (StatusCode::NOT_FOUND, "no such record").into_response(),
        Ok(Err(RecordExportError::Failure(failure))) => not_exported(&state, &failure),
        Ok(Err(RecordExportError::Read(_))) | Err(_) => {
            (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
        }
    }
}

/// Why a record has no file in the format asked for, and the format that has no
/// limit of length (docs/specs/catalog/listing.md, item 36).
fn not_exported(state: &AppState, failure: &ExportFailure) -> Response {
    let t = &state.inner.i18n;
    let (fact, next) = match failure.too_long() {
        Some(TooLong::Field { tag, len }) => (
            t.get_texts(
                "export-refused-field",
                &[("field", &tag), ("size", &len.to_string())],
            ),
            "export-refused-use-xml",
        ),
        Some(TooLong::Record { len }) => (
            t.get_with("export-refused-record", "size", &len.to_string()),
            "export-refused-use-xml",
        ),
        None => (t.get("export-refused-damaged"), "export-refused-save-again"),
    };
    crate::active_branch::refusal_page(
        state,
        StatusCode::UNPROCESSABLE_ENTITY,
        t.get("export-refused-title"),
        fact,
        vec![t.get(next)],
        "/equipe/acervo",
    )
}

/// `GET /equipe/acervo/instancia/{id}/bibframe?format=turtle|rdfxml`: one record, its Work,
/// Instance and Items, as BIBFRAME (bibframe-completo.md, item 28b).
pub(crate) async fn export_bibframe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ExportParams>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let (format, content_type, extension) = match params.format.as_deref() {
        None | Some("turtle") => (RdfFormat::Turtle, "text/turtle; charset=utf-8", "ttl"),
        Some("rdfxml") => (
            RdfFormat::RdfXml,
            "application/rdf+xml; charset=utf-8",
            "rdf",
        ),
        Some(_) => return (StatusCode::BAD_REQUEST, "unknown format").into_response(),
    };
    let Some(base) = iri_base(&state, &headers) else {
        return (StatusCode::BAD_REQUEST, "no host to name the IRIs after").into_response();
    };
    let records = Arc::clone(&state.inner.staff_ports.records);
    let written =
        tokio::task::spawn_blocking(move || export_rdf(&*records, InstanceId(id), format, &base))
            .await;
    match written {
        Ok(Ok(Some(text))) => (
            [
                (header::CONTENT_TYPE, content_type.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"elzevir-{id}.{extension}\""),
                ),
            ],
            text,
        )
            .into_response(),
        Ok(Ok(None)) => (StatusCode::NOT_FOUND, "no such record").into_response(),
        Ok(Err(_)) | Err(_) => {
            (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
        }
    }
}

/// The configured base of the BIBFRAME IRIs, else the requested host's `/bibframe`, with
/// the requested host as the server's address for the covers' images (covers.md, item 13).
/// A host with characters no host name has is refused, so it never reaches an IRI.
pub(crate) fn iri_base(state: &AppState, headers: &HeaderMap) -> Option<IriBase> {
    let origin = request_origin(state, headers);
    let base = match (&state.inner.config.iri_base, &origin) {
        (Some(base), _) => IriBase::new(base),
        (None, Some(origin)) => IriBase::new(&format!("{origin}/bibframe")),
        (None, None) => return None,
    };
    Some(match origin {
        Some(origin) => base.with_server(&origin),
        None => base,
    })
}

/// The staff's records with the address a deposit's `856` is written with: the configured
/// public address, else the requested host (docs/specs/repository/deposit.md, item 26);
/// with the imports' preserved cells only for a session that may catalogue
/// (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 8).
pub(crate) fn addressed_records(
    state: &AppState,
    headers: &HeaderMap,
) -> Addressed<Arc<dyn RecordSource + Send + Sync>> {
    let address = state
        .inner
        .config
        .public_address
        .clone()
        .or_else(|| request_origin(state, headers));
    let records = Addressed::new(Arc::clone(&state.inner.staff_ports.records), address);
    // Preserved import cells are for cataloguers, as the "Import origin" panel is.
    let cataloguer = current_session(state, headers)
        .is_some_and(|session| session.identity.can(Permission::Cataloguing));
    if cataloguer {
        records
    } else {
        records.without_preserved()
    }
}

/// `https://` (or `http://` without secure cookies nor the server's own HTTPS) and the requested host. A host with
/// characters no host name has is refused, so it never reaches an address.
pub(crate) fn request_origin(state: &AppState, headers: &HeaderMap) -> Option<String> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
    let scheme = if state.inner.config.secure_cookies || crate::access::encrypted(headers) {
        "https"
    } else {
        "http"
    };
    valid.then(|| format!("{scheme}://{host}"))
}

/// The other title, forms, audience, coverage and summary of the family's first Work.
fn compact_meta(row: &FamilyRow) -> CompactMeta {
    row.works
        .first()
        .map_or_else(CompactMeta::default, |work| CompactMeta {
            other_title: work.other_titles.first().cloned(),
            genres: (!work.genres.is_empty()).then(|| work.genres.join(" / ")),
            audience: work.audience.clone(),
            coverage: (!work.coverage.is_empty()).then(|| work.coverage.join(" / ")),
            summary: work.summary.clone(),
        })
}

/// What an authority's cord says (cord-list.md, item 15).
struct CordRole {
    /// The kind of link, which the OPAC shows.
    label_key: &'static str,
    /// The role the record gives it.
    role: Option<String>,
    /// Whether a role is expected of it: a contribution that is not the main entry.
    contribution: bool,
}

/// The relator terms of a contributor, as one label; `None` when none was given.
fn joined(t: &I18n, roles: &[String]) -> Option<String> {
    let names = roles.iter().map(|role| concepts::relator(t, role));
    (!roles.is_empty()).then(|| names.collect::<Vec<_>>().join(", "))
}

/// The cord to the block of `line` in `column`, added there when it has none yet.
fn cord_to(
    column: &mut Vec<AuthorityLine>,
    fields: Option<String>,
    line: AuthorityLine,
    says: CordRole,
) -> Cord {
    let known = column
        .iter()
        .find(|a| a.subject == line.subject && a.name == line.name && a.fields == fields)
        .map(|known| known.key);
    let key = known.unwrap_or_else(|| {
        let key = column.len();
        column.push(AuthorityLine {
            key,
            fields,
            ..line
        });
        key
    });
    Cord {
        node: format!("a{key}"),
        label_key: says.label_key,
        lacks_role: says.contribution && says.role.is_none(),
        role: says.role,
    }
}

fn agent_line(name: &str, kind: AgentKind) -> AuthorityLine {
    AuthorityLine {
        key: 0,
        name: name.to_owned(),
        fields: None,
        pill_key: "staff-badge-agent",
        subject: false,
        icon: agent_icon(kind),
    }
}

/// A contributor that is not the main entry: where its block edits it, the block, and what
/// its cord says.
fn contributor(agent: &ShownAgent, t: &I18n) -> (Option<String>, AuthorityLine, CordRole) {
    (
        Some(format!("/equipe/acervo/autoridade/{}/campos", agent.id.0)),
        agent_line(&agent.heading, agent.kind),
        CordRole {
            label_key: "staff-cord-contributor",
            role: joined(t, &agent.roles),
            contribution: true,
        },
    )
}

/// The cords from the contributors of one edition and from its places of publication
/// (authorities.md, items 93 and 101).
fn edition_cords(instance: &InstanceRow, column: &mut Vec<AuthorityLine>, t: &I18n) -> Vec<Cord> {
    let agents = instance.agents.iter().map(|agent| contributor(agent, t));
    let places = instance.places.iter().map(|place| {
        let (fields, line) = subject_line(place);
        let says = CordRole {
            label_key: "link-role-place",
            role: None,
            contribution: false,
        };
        (fields, line, says)
    });
    agents
        .chain(places)
        .map(|(fields, line, says)| cord_to(column, fields, line, says))
        .collect()
}

/// A subject: where its block edits it, and the block.
fn subject_line(subject: &ShownSubject) -> (Option<String>, AuthorityLine) {
    let line = AuthorityLine {
        key: 0,
        name: subject.heading.clone(),
        fields: None,
        pill_key: "staff-badge-subject",
        subject: true,
        icon: subject_icon(subject.kind),
    };
    let fields = format!("/equipe/acervo/assunto/{}/campos", subject.id.0);
    (Some(fields), line)
}

/// The cords from a Work's authorities: its main entry, other contributors and subjects,
/// each given its block in `column` once, whichever Works name it (listing.md, item 45j).
fn authority_cords(work: &WorkRow, column: &mut Vec<AuthorityLine>, t: &I18n) -> Vec<Cord> {
    let mut cords = Vec::new();
    let mut add = |fields: Option<String>, line: AuthorityLine, says: CordRole| {
        cords.push(cord_to(column, fields, line, says));
    };
    if let Some((kind, name)) = &work.main_contributor {
        let fields = work
            .main_agent
            .map(|agent| format!("/equipe/acervo/autoridade/{}/campos", agent.0));
        let says = CordRole {
            label_key: if work.main_entry {
                "staff-cord-written-by"
            } else {
                "staff-cord-contributor"
            },
            role: joined(t, &work.main_roles),
            contribution: !work.main_entry,
        };
        add(fields, agent_line(name, *kind), says);
    }
    for agent in &work.other_agents {
        let (fields, line, says) = contributor(agent, t);
        add(fields, line, says);
    }
    for subject in &work.subjects {
        let (fields, line) = subject_line(subject);
        let says = CordRole {
            label_key: "staff-cord-about",
            role: crate::record_form::subject_names(subject.kind).map(|(_, key)| t.get(key)),
            contribution: false,
        };
        add(fields, line, says);
    }
    cords
}

pub(crate) fn family_line(row: &FamilyRow, codes: &CodeLists, t: &I18n, today: Date) -> FamilyLine {
    let hub = match (row.cursor.head, &row.hub_title) {
        (FamilyHead::Hub(id), Some(title)) => Some(HubLine {
            id: id.0,
            title: title.clone(),
            series_warning: looks_like_series(
                row.works
                    .iter()
                    .map(|work| (work.title.as_str(), work.languages.as_slice())),
            ),
        }),
        _ => None,
    };
    let mut authorities: Vec<AuthorityLine> = Vec::new();
    let works = row
        .works
        .iter()
        .map(|work| {
            let mut cords = Vec::new();
            if let (FamilyHead::Hub(id), Some(_)) = (row.cursor.head, &row.hub_title) {
                cords.push(Cord {
                    node: format!("h{}", id.0),
                    label_key: "staff-cord-work",
                    role: None,
                    lacks_role: false,
                });
            }
            cords.extend(authority_cords(work, &mut authorities, t));
            let mut line = work_line(work, cords, codes, (t, today));
            for (shown, instance) in line.instances.iter_mut().zip(&work.instances) {
                shown.cords = edition_cords(instance, &mut authorities, t);
            }
            line
        })
        .collect();
    let instances = || row.works.iter().flat_map(|work| work.instances.iter());
    let first_work = row.works.first();
    FamilyLine {
        head: match row.cursor.head {
            FamilyHead::Hub(id) => format!("h{}", id.0),
            FamilyHead::Work(id) => format!("w{}", id.0),
        },
        title: hub.as_ref().map_or_else(
            || {
                first_work
                    .map(|work| work.title.clone())
                    .unwrap_or_default()
            },
            |hub| hub.title.clone(),
        ),
        icon: instances()
            .find_map(|instance| instance.material.content)
            .map_or(NO_CONTENT, |kind| content_badge(kind).icon),
        call_number: shelf_call_number(row),
        meta: compact_meta(row),
        instances: instances().count(),
        open: false,
        authorities,
        hub,
        works,
    }
}

/// The whole call number of the family's first Item that has one, as on the shelf; the
/// first Work's classification when no Item has one (listing.md, item 27).
fn shelf_call_number(row: &FamilyRow) -> Option<String> {
    row.works
        .iter()
        .flat_map(|work| work.instances.iter())
        .flat_map(|instance| instance.pills.iter())
        .find_map(|pill| pill.call_number.clone())
        .or_else(|| {
            row.works
                .first()
                .and_then(|work| work.classification.clone())
        })
}

fn work_line(
    work: &WorkRow,
    cords: Vec<Cord>,
    codes: &CodeLists,
    (t, today): (&I18n, Date),
) -> WorkLine {
    WorkLine {
        cords,
        id: work.id.0,
        title: work.title.clone(),
        contributor: work.main_contributor.as_ref().map(|(_, name)| name.clone()),
        classification: work.classification.clone(),
        languages: work.languages.clone(),
        subjects: work
            .subjects
            .iter()
            .take(listing::SUBJECTS_PER_WORK)
            .map(|subject| subject.heading.clone())
            .collect(),
        more_subjects: work.more_subjects,
        instances: work
            .instances
            .iter()
            .map(|instance| instance_line(instance, codes, t, today))
            .collect(),
        missing: None,
    }
}

/// The publication as ISBD writes it: `place : publisher, date`.
pub(crate) fn imprint(
    place: Option<&str>,
    publisher: Option<&str>,
    date: Option<&str>,
) -> Option<String> {
    let mut text = String::new();
    for (part, separator) in [(place, ""), (publisher, " : "), (date, ", ")] {
        if let Some(part) = part {
            if !text.is_empty() {
                text.push_str(separator);
            }
            text.push_str(part);
        }
    }
    (!text.is_empty()).then_some(text)
}

fn instance_line(instance: &InstanceRow, codes: &CodeLists, t: &I18n, today: Date) -> InstanceLine {
    let imprint = imprint(
        instance.place.as_deref(),
        instance.publisher.as_deref(),
        instance.date.as_deref(),
    );
    InstanceLine {
        id: instance.id.0,
        cords: Vec::new(),
        title: instance.title.clone(),
        edition: instance.edition.clone(),
        imprint,
        extent: instance.extent.clone(),
        responsibility: instance.responsibility.clone(),
        series: instance.series.clone(),
        isbn: instance.isbn.clone(),
        material: material_badges(instance.material),
        icon: item_icon(instance.material),
        found: instance.matched == Match::Found,
        // Neighbouring editions get different colours; the cover itself is a placeholder
        // until real covers arrive (UI spec §6.4).
        cover_image: None,
        cover_sketch: None,
        items: instance.items,
        elsewhere: instance.elsewhere,
        serial: instance.material.content == Some(elzevir_app::material::ContentKind::Serial),
        signals: instance
            .signals
            .iter()
            .map(|counted| signal_count(*counted, t))
            .collect(),
        pills: instance
            .pills
            .iter()
            .map(|pill| pill_line(pill, codes, t, today))
            .collect(),
        more_items: instance.more_items,
        digital: elzevir_web_templates::DigitalFiles::Hidden,
        hosts: Vec::new(),
        parts: 0,
        subscriptions: 0,
        orders: 0,
        missing: None,
        items_missing: None,
        missing_in_all: None,
        loans: 0,
        holds: 0,
        queue_href: None,
    }
}

/// One Item in a line, with names in place of codes (exemplares.md, item 29).
pub(crate) fn pill_line(pill: &ItemPill, codes: &CodeLists, t: &I18n, today: Date) -> PillLine {
    let parts = [
        Some(codes.branch(pill.home_branch)),
        pill.location_on(today).map(|id| codes.location(id)),
        pill.call_number.as_deref(),
        pill.inventory_number.as_deref(),
    ];
    let (signal_class, signal_key) = signal(pill.signal);
    PillLine {
        text: parts.into_iter().flatten().collect::<Vec<_>>().join(" | "),
        signal_class,
        signal_key,
        signal_icon: signal_icon(pill.signal),
        barcode: pill.barcode.clone(),
        item: pill.id.0,
        lendable: pill.signal == ShelfSignal::Available && pill.barcode.is_some(),
        due: pill.due.map(|until| match until {
            LoanedUntil::Day(day) => crate::patrons::shown(t, day),
            LoanedUntil::Unread => t.get("loans-due-unread"),
        }),
        refused: Vec::new(),
    }
}

/// One signal of an Instance's summary, as words and icon (listing.md, item 23a).
fn signal_count(counted: SignalCount, t: &I18n) -> SignalCountLine {
    let (signal_class, _) = signal(counted.signal);
    SignalCountLine {
        signal_class,
        signal_icon: signal_icon(counted.signal),
        text: t.get_numbers(
            count_key(counted.signal),
            &[("count", u64::try_from(counted.count).unwrap_or(u64::MAX))],
        ),
    }
}

/// The message key that counts Items of a signal.
pub(crate) const fn count_key(signal: ShelfSignal) -> &'static str {
    match signal {
        ShelfSignal::Available => "shelf-count-available",
        ShelfSignal::OnLoan => "shelf-count-on-loan",
        ShelfSignal::OnHold => "shelf-count-on-hold",
        ShelfSignal::InTransit => "shelf-count-in-transit",
        ShelfSignal::NotForLoan => "shelf-count-not-for-loan",
        ShelfSignal::OutOfCirculation => "shelf-count-out-of-circulation",
        ShelfSignal::Withdrawn => "shelf-count-withdrawn",
    }
}

/// The CSS class and message key of a signal.
pub(crate) const fn signal(signal: ShelfSignal) -> (&'static str, &'static str) {
    match signal {
        ShelfSignal::Available => ("signal-available", "shelf-signal-available"),
        ShelfSignal::OnLoan => ("signal-on-loan", "shelf-signal-on-loan"),
        ShelfSignal::OnHold => ("signal-on-hold", "shelf-signal-on-hold"),
        ShelfSignal::InTransit => ("signal-in-transit", "shelf-signal-in-transit"),
        ShelfSignal::NotForLoan => ("signal-not-for-loan", "shelf-signal-not-for-loan"),
        ShelfSignal::OutOfCirculation => (
            "signal-out-of-circulation",
            "shelf-signal-out-of-circulation",
        ),
        ShelfSignal::Withdrawn => ("signal-withdrawn", "shelf-signal-withdrawn"),
    }
}
