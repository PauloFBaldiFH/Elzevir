// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's lists as readers see them in the OPAC (docs/specs/opac/lists.md, items 3,
//! 5, 6 and 12): only published lists, only the Instances the OPAC shows, in the list's
//! sort or the one the reader chose, a page at a time.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::ListSort;

use elzevir_marc::Limits;

use crate::catalog::CatalogReader;
use crate::citation::{CitationFormat, cite, cite_all};
use crate::export::{RecordExportError, RecordSource, marc_record};
use crate::opac::{OpacError, ResultRow, with_availability};
use crate::record_lists::{LibraryList, LibraryLists, LibraryListsError, ListId};
use crate::search::{SearchError, SearchIndex, SearchScope, Sort};

/// Entries on one OPAC page of a list (item 6; Koha: `OPACnumSearchResults`, 20).
pub const PAGE_SIZE: usize = 20;

/// Why a list could not be read.
#[derive(Debug, thiserror::Error)]
pub enum OpacListError {
    /// The lists could not be read.
    #[error(transparent)]
    Lists(#[from] LibraryListsError),
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// The catalog failed.
    #[error(transparent)]
    Catalog(#[from] OpacError),
}

/// A published list on the OPAC's page of lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedList {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// How many of its titles the OPAC shows (item 5).
    pub titles: usize,
}

/// One page of a published list.
#[derive(Debug, Clone, PartialEq)]
pub struct ListPage {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// The list's own sort.
    pub own_sort: ListSort,
    /// The sort shown: the reader's, or the list's own.
    pub sort: ListSort,
    /// How many of its titles the OPAC shows.
    pub total: usize,
    /// This page, from 1.
    pub page: usize,
    /// Whether a next page exists.
    pub has_next: bool,
    /// The rows of this page, with their availability.
    pub rows: Vec<ResultRow>,
}

/// The index order of `sort`; `None` keeps the order the entries were added in, the
/// newest first. Dates go from the oldest, as Koha's list sorts do; only "date added" is
/// newest first (item 3).
const fn index_order(sort: ListSort) -> Option<Sort> {
    match sort {
        ListSort::Title => Some(Sort::Title),
        ListSort::Author => Some(Sort::Author),
        ListSort::PublicationDate => Some(Sort::DateAsc),
        ListSort::CallNumber => Some(Sort::CallNumber),
        ListSort::DateAdded => None,
    }
}

/// The list's Instances, the one added last first.
fn instances(list: &LibraryList) -> Vec<InstanceId> {
    list.entries.iter().map(|entry| entry.instance).collect()
}

/// The published library lists, by name, each with the titles the OPAC shows (item 12).
///
/// # Errors
///
/// When the lists or the index cannot be read.
pub fn published_lists(
    lists: &dyn LibraryLists,
    index: &dyn SearchIndex,
) -> Result<Vec<PublishedList>, OpacListError> {
    let mut published = Vec::new();
    for line in lists.library_lists()? {
        if !line.published {
            continue;
        }
        // A list deleted between the two reads is left out.
        let Some(list) = lists.library_list(line.id)? else {
            continue;
        };
        let shown = index.among(&instances(&list), SearchScope::Public, None, 0, 0)?;
        published.push(PublishedList {
            id: list.id,
            name: list.name,
            titles: shown.total,
        });
    }
    Ok(published)
}

/// Page `page` (from 1) of published list `id` in `sort`, or in its own sort; `None` when
/// there is no such published list (item 12).
///
/// # Errors
///
/// When the lists, the index or the catalog cannot be read.
pub fn published_list<C: CatalogReader + ?Sized>(
    lists: &dyn LibraryLists,
    index: &dyn SearchIndex,
    catalog: &C,
    id: ListId,
    sort: Option<ListSort>,
    page: usize,
) -> Result<Option<ListPage>, OpacListError> {
    let Some(list) = lists.library_list(id)?.filter(|list| list.published) else {
        return Ok(None);
    };
    let page = page.max(1);
    let shown = sort.unwrap_or(list.sort);
    let offset = (page - 1).saturating_mul(PAGE_SIZE);
    let found = index.among(
        &instances(&list),
        SearchScope::Public,
        index_order(shown),
        offset,
        PAGE_SIZE,
    )?;
    Ok(Some(ListPage {
        id: list.id,
        name: list.name,
        own_sort: list.sort,
        sort: shown,
        total: found.total,
        page,
        has_next: offset.saturating_add(PAGE_SIZE) < found.total,
        rows: with_availability(catalog, found.hits)?,
    }))
}

/// Whether the OPAC has a published list, for the "Lists" link of its bar (item 12).
///
/// # Errors
///
/// When the lists cannot be read.
pub fn any_published(lists: &dyn LibraryLists) -> Result<bool, LibraryListsError> {
    Ok(lists.library_lists()?.iter().any(|line| line.published))
}

/// Every entry of published list `id` the OPAC shows, in the list's own sort, as one file
/// of `format`, each record with the address `deposit` gives its published deposit;
/// `None` when there is no such published list (item 7). A record that cannot be written
/// is left out, as in the batch export.
///
/// # Errors
///
/// When the lists, the index or the catalog cannot be read.
pub fn list_file<S: RecordSource + ?Sized>(
    lists: &dyn LibraryLists,
    index: &dyn SearchIndex,
    records: &S,
    (id, format): (ListId, CitationFormat),
    limits: &Limits,
    deposit: impl Fn(InstanceId) -> Option<String>,
) -> Result<Option<String>, OpacListError> {
    let Some(list) = lists.library_list(id)?.filter(|list| list.published) else {
        return Ok(None);
    };
    let asked = instances(&list);
    let found = index.among(
        &asked,
        SearchScope::Public,
        index_order(list.sort),
        0,
        asked.len(),
    )?;
    let mut cited = Vec::with_capacity(found.hits.len());
    for hit in found.hits {
        match marc_record(records, hit.instance, limits) {
            Ok(Some(record)) => cited.push(cite(
                &record,
                hit.instance,
                deposit(hit.instance).as_deref(),
                format,
            )),
            // Gone since the index read it, or not writable: left out (batch.md, item 8).
            Ok(None) | Err(RecordExportError::Failure(_)) => {}
            Err(RecordExportError::Read(error)) => return Err(OpacError::Catalog(error).into()),
        }
    }
    Ok(Some(cite_all(&cited, format)))
}
