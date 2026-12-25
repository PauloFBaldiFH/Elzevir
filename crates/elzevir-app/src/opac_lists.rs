// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists as readers see them in the OPAC (docs/specs/opac/lists.md, items 3, 5, 6, 12, 15,
//! 17 and 19): the library's published lists, and a patron's own and shared lists, only the
//! Instances the OPAC shows, in the list's sort or the one the reader chose, a page at a
//! time, and what "Save to a list" offers.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{ListAct, ListSort, ListStanding, WhoMayChange, may};

use elzevir_marc::Limits;
use jiff::civil::Date;

use crate::catalog::CatalogReader;
use crate::citation::{CitationFormat, Reference, abnt_read_on, cite, cite_all};
use crate::export::{RecordExportError, RecordSource, public_marc_record};
use crate::opac::{OpacError, ResultRow, with_availability};
use crate::opac_rules::OpacSight;
use crate::patron_lists::{ListSharee, PatronListLine, PatronLists, PatronListsError};
use crate::record_lists::{LibraryLists, LibraryListsError, ListEntry, ListId};
use crate::search::{SearchError, SearchIndex, SearchScope, Sort};

/// Entries on one OPAC page of a list (item 6; Koha: `OPACnumSearchResults`, 20).
pub const PAGE_SIZE: usize = 20;

/// Why a list could not be read.
#[derive(Debug, thiserror::Error)]
pub enum OpacListError {
    /// The lists could not be read.
    #[error(transparent)]
    Lists(#[from] LibraryListsError),
    /// The patron's lists could not be read.
    #[error(transparent)]
    PatronLists(#[from] PatronListsError),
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
pub(crate) const fn index_order(sort: ListSort) -> Option<Sort> {
    match sort {
        ListSort::Title => Some(Sort::Title),
        ListSort::Author => Some(Sort::Author),
        ListSort::PublicationDate => Some(Sort::DateAsc),
        ListSort::CallNumber => Some(Sort::CallNumber),
        ListSort::DateAdded => None,
    }
}

/// The Instances of `entries`, in their order.
fn instances(entries: &[ListEntry]) -> Vec<InstanceId> {
    entries.iter().map(|entry| entry.instance).collect()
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
        let shown = index.among(&instances(&list.entries), SearchScope::Public, None, 0, 0)?;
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
    let asked = instances(&list.entries);
    let shown = Shelf {
        id: list.id,
        name: list.name,
        own_sort: list.sort,
        instances: &asked,
    };
    Ok(Some(page_of(index, catalog, shown, sort, page)?))
}

/// How many titles the page of the most used ones shows at most.
const MOST_POPULAR: usize = 50;

/// The first titles of `instances` that the OPAC shows, in their order, with their
/// availability (docs/specs/opac/showcases-of-use.md, item 6).
///
/// # Errors
///
/// When the index or the catalog cannot be read.
pub fn popular_rows<C: CatalogReader + ?Sized>(
    index: &dyn SearchIndex,
    catalog: &C,
    instances: &[InstanceId],
) -> Result<Vec<ResultRow>, OpacListError> {
    let found = index.among(instances, SearchScope::Public, None, 0, MOST_POPULAR)?;
    Ok(with_availability(catalog, found.hits, OpacSight::Public)?)
}

/// A list to show a page of: its number, name, own sort and Instances, the one added last
/// first.
struct Shelf<'a> {
    id: ListId,
    name: String,
    own_sort: ListSort,
    instances: &'a [InstanceId],
}

/// Page `page` (from 1) of `shelf` in `sort`, or in its own sort, with only the Instances
/// the OPAC shows (items 3, 5 and 6).
fn page_of<C: CatalogReader + ?Sized>(
    index: &dyn SearchIndex,
    catalog: &C,
    shelf: Shelf<'_>,
    sort: Option<ListSort>,
    page: usize,
) -> Result<ListPage, OpacListError> {
    let page = page.max(1);
    let shown = sort.unwrap_or(shelf.own_sort);
    let offset = (page - 1).saturating_mul(PAGE_SIZE);
    let found = index.among(
        shelf.instances,
        SearchScope::Public,
        index_order(shown),
        offset,
        PAGE_SIZE,
    )?;
    Ok(ListPage {
        id: shelf.id,
        name: shelf.name,
        own_sort: shelf.own_sort,
        sort: shown,
        total: found.total,
        page,
        has_next: offset.saturating_add(PAGE_SIZE) < found.total,
        rows: with_availability(catalog, found.hits, OpacSight::Public)?,
    })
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
    let asked = instances(&list.entries);
    let found = index.among(
        &asked,
        SearchScope::Public,
        index_order(list.sort),
        0,
        asked.len(),
    )?;
    let mut cited = Vec::with_capacity(found.hits.len());
    for hit in found.hits {
        match public_marc_record(records, hit.instance, limits) {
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

/// The ABNT references of a list's titles (item 7a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListReferences {
    /// The list's name.
    pub name: String,
    /// The references, in alphabetical order (NBR 6023, 9.1).
    pub references: Vec<Reference>,
    /// How many titles the reader sees whose record could not be written.
    pub left_out: usize,
}

/// The references of list `id`, those of its titles that the OPAC shows, as read on
/// `accessed`: a published list for anyone, or, when `patron` is given, one they own or
/// share. `None` for a list the reader may not see. `deposit` gives the address of an
/// Instance's published deposit, if any.
///
/// # Errors
///
/// When the lists, the index or the catalog cannot be read.
pub fn list_references<S: RecordSource + ?Sized>(
    lists: ReaderLists<'_>,
    index: &dyn SearchIndex,
    records: &S,
    id: ListId,
    limits: &Limits,
    (deposit, accessed): (impl Fn(InstanceId) -> Option<String>, Date),
) -> Result<Option<ListReferences>, OpacListError> {
    let found = match lists {
        ReaderLists::Published(lists) => lists
            .library_list(id)?
            .filter(|list| list.published)
            .map(|list| (list.name, list.entries)),
        ReaderLists::Patron(lists, patron) => lists
            .patron_list(patron, id)?
            .map(|list| (list.name, list.entries)),
    };
    let Some((name, entries)) = found else {
        return Ok(None);
    };
    let asked = instances(&entries);
    let shown = index.among(&asked, SearchScope::Public, None, 0, asked.len())?;
    let mut references = Vec::with_capacity(shown.hits.len());
    let mut left_out = 0;
    for hit in shown.hits {
        match public_marc_record(records, hit.instance, limits) {
            Ok(Some(record)) => references.push(abnt_read_on(
                &record,
                deposit(hit.instance).as_deref(),
                accessed,
            )),
            Ok(None) | Err(RecordExportError::Failure(_)) => left_out += 1,
            Err(RecordExportError::Read(error)) => return Err(OpacError::Catalog(error).into()),
        }
    }
    references.sort_by_cached_key(Reference::filing_key);
    Ok(Some(ListReferences {
        name,
        references,
        left_out,
    }))
}

/// Whose lists a reader asks for.
#[derive(Clone, Copy)]
pub enum ReaderLists<'a> {
    /// The library's published lists, for anyone.
    Published(&'a dyn LibraryLists),
    /// The lists a patron owns or shares.
    Patron(&'a dyn PatronLists, PatronId),
}

/// One line of a patron's "My lists" (item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnListLine {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// Whether the patron owns it or it is shared with them.
    pub standing: ListStanding,
    /// The owner's given name, for a list shared with the patron.
    pub owner_name: Option<String>,
    /// How many of its titles the OPAC shows (item 5).
    pub titles: usize,
}

/// The lists `patron` owns, then those shared with them, each with the titles the OPAC
/// shows (item 15).
///
/// # Errors
///
/// When the lists or the index cannot be read.
pub fn own_lists(
    lists: &dyn PatronLists,
    index: &dyn SearchIndex,
    patron: PatronId,
) -> Result<Vec<OwnListLine>, OpacListError> {
    let mut own = Vec::new();
    for line in lists.patron_lists(patron)? {
        // A list deleted or left between the two reads is left out.
        let Some(list) = lists.patron_list(patron, line.id)? else {
            continue;
        };
        let shown = index.among(&instances(&list.entries), SearchScope::Public, None, 0, 0)?;
        own.push(OwnListLine {
            id: line.id,
            name: line.name,
            standing: line.standing,
            owner_name: line.owner_name,
            titles: shown.total,
        });
    }
    Ok(own)
}

/// One page of a patron's list, with how they stand to it.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnListPage {
    /// The page.
    pub page: ListPage,
    /// Whether the patron owns it or it is shared with them.
    pub standing: ListStanding,
    /// Who may add and remove titles.
    pub who_may_change: WhoMayChange,
    /// The owner's given name, for a list shared with the patron.
    pub owner_name: Option<String>,
    /// The patrons it is shared with, for its owner (item 24).
    pub sharees: Vec<ListSharee>,
}

/// Page `page` (from 1) of list `id` in `sort`, or in its own sort, as `patron` sees it;
/// `None` when they neither own nor share it (item 17).
///
/// # Errors
///
/// When the lists, the index or the catalog cannot be read.
pub fn own_list<C: CatalogReader + ?Sized>(
    lists: &dyn PatronLists,
    index: &dyn SearchIndex,
    catalog: &C,
    (patron, id): (PatronId, ListId),
    sort: Option<ListSort>,
    page: usize,
) -> Result<Option<OwnListPage>, OpacListError> {
    let Some(list) = lists.patron_list(patron, id)? else {
        return Ok(None);
    };
    let asked = instances(&list.entries);
    let shelf = Shelf {
        id: list.id,
        name: list.name,
        own_sort: list.sort,
        instances: &asked,
    };
    Ok(Some(OwnListPage {
        page: page_of(index, catalog, shelf, sort, page)?,
        standing: list.standing,
        who_may_change: list.who_may_change,
        owner_name: list.owner_name,
        sharees: list.sharees,
    }))
}

/// The most records one "Save to a list" takes (item 19).
pub const MAX_ADDING: usize = 100;

/// What "Save to a list" offers: the records asked and the lists the patron may add to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdding {
    /// The records asked, each with its title.
    pub records: Vec<(InstanceId, String)>,
    /// The lists the patron owns, then those shared with them that let them add titles
    /// (item 18).
    pub lists: Vec<PatronListLine>,
}

/// What "Save to a list" offers `patron` for `instances` (at most [`MAX_ADDING`], without
/// repeats); `None` when one of them is unknown or hidden from the OPAC (item 19).
///
/// # Errors
///
/// When the lists or the index cannot be read.
pub fn list_adding(
    lists: &dyn PatronLists,
    index: &dyn SearchIndex,
    patron: PatronId,
    instances: &[InstanceId],
) -> Result<Option<ListAdding>, OpacListError> {
    let found = index.among(instances, SearchScope::Public, None, 0, instances.len())?;
    if found.total != instances.len() {
        return Ok(None);
    }
    let records = instances
        .iter()
        .filter_map(|&instance| {
            let hit = found.hits.iter().find(|hit| hit.instance == instance)?;
            Some((instance, hit.title.clone()))
        })
        .collect();
    let lists = lists
        .patron_lists(patron)?
        .into_iter()
        .filter(|line| may(line.standing, line.who_may_change, ListAct::ChangeEntries))
        .collect();
    Ok(Some(ListAdding { records, lists }))
}
