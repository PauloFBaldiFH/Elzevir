// SPDX-License-Identifier: GPL-3.0-or-later
//! The public catalog: a page of search results and the page of one record
//! (docs/specs/opac/search-and-record.md).
//!
//! What the OPAC reads goes through [`SearchIndex`] and [`CatalogReader`]; neither reaches
//! patrons or loans (vision B.5, LGPD).

use std::collections::BTreeMap;

use elzevir_domain::catalog::InstanceId;

use crate::catalog::{CatalogReadError, CatalogReader, InstanceView, ItemView, RecentInstance};
use crate::listing::{self, CatalogListing, FamilyHead, FamilyRow};
use crate::search::{SearchError, SearchHit, SearchIndex, SearchQuery, SearchScope};

/// Results per page.
pub const PAGE_SIZE: usize = 20;

/// Longest query read, in characters; the rest is ignored (an explicit input limit).
pub const MAX_QUERY_CHARS: usize = 256;

/// Last page that can be asked for, so a crafted URL cannot make the index skip millions
/// of documents.
pub const MAX_PAGE: usize = 500;

/// Instances shown on the home page, as "last catalogued".
pub const RECENT_COUNT: usize = 12;

/// The Instances catalogued last, for the home page, newest first; Instances hidden from
/// the OPAC are left out.
///
/// # Errors
///
/// When the catalog fails.
pub fn recent<C: CatalogReader + ?Sized>(catalog: &C) -> Result<Vec<RecentInstance>, OpacError> {
    Ok(catalog.recent_instances(RECENT_COUNT)?)
}

/// One result with its availability.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultRow {
    /// What the index stores about the Instance.
    pub hit: SearchHit,
    /// Items of the Instance.
    pub items: u32,
    /// Items available ([`crate::catalog::ItemState::is_available`]).
    pub available: u32,
}

/// One page of search results.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultsPage {
    /// The query as used (trimmed and cut to [`MAX_QUERY_CHARS`]).
    pub query: String,
    /// Matching Instances in all.
    pub total: usize,
    /// This page, from 1.
    pub page: usize,
    /// Whether a next page exists.
    pub has_next: bool,
    /// The results of this page, best first.
    pub rows: Vec<ResultRow>,
}

/// One record: the Instance with its Work, and its Items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordPage {
    /// The Instance and what it shows of its Work.
    pub instance: InstanceView,
    /// Its Items, in creation order.
    pub items: Vec<ItemView>,
}

/// The OPAC could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpacError {
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// The catalog failed.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

/// A page of results for `query`, with availability read for the whole page at once.
///
/// An empty query gives an empty page; a page past [`MAX_PAGE`] is read as the last one.
///
/// # Errors
///
/// When the index or the catalog fails.
pub fn search<I, C>(
    index: &I,
    catalog: &C,
    query: &str,
    page: usize,
) -> Result<ResultsPage, OpacError>
where
    I: SearchIndex + ?Sized,
    C: CatalogReader + ?Sized,
{
    let query: String = query.trim().chars().take(MAX_QUERY_CHARS).collect();
    let page = page.clamp(1, MAX_PAGE);
    if query.is_empty() {
        return Ok(ResultsPage {
            query,
            total: 0,
            page,
            has_next: false,
            rows: Vec::new(),
        });
    }
    let offset = (page - 1).saturating_mul(PAGE_SIZE);
    let results = index.search(
        &SearchQuery::words(&query),
        SearchScope::Public,
        offset,
        PAGE_SIZE,
    )?;
    let instances: Vec<InstanceId> = results.hits.iter().map(|hit| hit.instance).collect();
    let mut counts: BTreeMap<InstanceId, (u32, u32)> = BTreeMap::new();
    for (instance, state) in catalog.item_statuses(&instances)? {
        let (items, available) = counts.entry(instance).or_default();
        *items = items.saturating_add(1);
        if state.is_available() {
            *available = available.saturating_add(1);
        }
    }
    let rows = results
        .hits
        .into_iter()
        .map(|hit| {
            let (items, available) = counts.get(&hit.instance).copied().unwrap_or_default();
            ResultRow {
                hit,
                items,
                available,
            }
        })
        .collect();
    Ok(ResultsPage {
        query,
        total: results.total,
        page,
        has_next: offset.saturating_add(PAGE_SIZE) < results.total && page < MAX_PAGE,
        rows,
    })
}

/// The family a record belongs to: its Hub when it has one, else its Work.
#[must_use]
pub fn head_of(instance: &InstanceView) -> FamilyHead {
    instance
        .hub
        .map_or(FamilyHead::Work(instance.work), FamilyHead::Hub)
}

/// The family of Instance `id` as the OPAC canvas draws it
/// (docs/specs/opac/search-and-record.md, item 21): Instances hidden from the OPAC are
/// left out, and so is a Work left with none, since a reader reaches a Work only through
/// its Instances. `id` comes first in its Work, marked as found. Item pills carry no
/// barcode or inventory number. `None` when the family
/// does not exist or no longer holds `id` as a public Instance.
///
/// # Errors
///
/// When the catalog fails.
pub fn family<L: CatalogListing + ?Sized>(
    listing: &L,
    head: FamilyHead,
    id: InstanceId,
) -> Result<Option<FamilyRow>, OpacError> {
    let Some(mut family) = listing.families(&[head])?.into_iter().next() else {
        return Ok(None);
    };
    for work in &mut family.works {
        work.instances.retain(|instance| !instance.opac_hidden);
    }
    family.works.retain(|work| !work.instances.is_empty());
    let holds = family
        .works
        .iter()
        .flat_map(|work| work.instances.iter())
        .any(|instance| instance.id == id);
    if !holds {
        return Ok(None);
    }
    let mut row = listing::row(family, &[id]);
    // A reader sees where a copy is and whether it is out, never its barcode or its
    // inventory number, as on the record's copies (item 7).
    for pill in row
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
        .flat_map(|instance| instance.pills.iter_mut())
    {
        pill.barcode = None;
        pill.inventory_number = None;
    }
    Ok(Some(row))
}

/// The record of one Instance, or `None` if it does not exist.
///
/// # Errors
///
/// When the catalog fails.
pub fn record<C: CatalogReader + ?Sized>(
    catalog: &C,
    id: InstanceId,
) -> Result<Option<RecordPage>, OpacError> {
    // A hidden Instance is not in the public catalogue (ocultar-no-opac.md, item 3).
    let Some(instance) = catalog
        .instance(id)?
        .filter(|instance| !instance.opac_hidden)
    else {
        return Ok(None);
    };
    let items = catalog.items(id)?;
    Ok(Some(RecordPage { instance, items }))
}
