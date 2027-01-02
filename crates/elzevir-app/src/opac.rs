// SPDX-License-Identifier: GPL-3.0-or-later
//! The public catalog: a page of search results and the page of one record
//! (docs/specs/opac/search-and-record.md).
//!
//! What the OPAC reads goes through [`SearchIndex`] and [`CatalogReader`]; neither reaches
//! patrons or loans (vision B.5, LGPD).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, InstanceId, WorkId};

use crate::catalog::{CatalogReadError, CatalogReader, InstanceView, ItemView, RecentInstance};
use crate::field_search::FieldQuery;
use crate::listing::{self, CatalogListing, FamilyHead, FamilyRow, PublicationNumber};
use crate::opac_rules::OpacSight;
use crate::repository::{DigitalCollectionId, DiscoveryReader, RepositoryError};
use crate::search::{
    Facet, FacetCounts, Filter, SearchError, SearchHit, SearchIndex, SearchQuery, Sort, YearRange,
    file_format, number_without_label,
};

/// Results per page.
pub const PAGE_SIZE: usize = 20;

/// Longest query read, in characters; the rest is ignored (an explicit input limit).
pub const MAX_QUERY_CHARS: usize = 256;

/// Last page that can be asked for, so a crafted URL cannot make the index skip millions
/// of documents.
pub const MAX_PAGE: usize = 500;

/// Instances shown on the home page, as "last catalogued".
pub const RECENT_COUNT: usize = 12;

/// The OPAC's public address as `[opac] address` takes it, without a closing slash:
/// `http://` or `https://` with a host, without `?`, `#` or spaces, at most 512 bytes
/// (patron-account.md, item 28). `None` when `text` is not one.
#[must_use]
pub fn public_address(text: &str) -> Option<&str> {
    let address = text.trim();
    let valid = (address.starts_with("http://") || address.starts_with("https://"))
        && address.len() > "https://".len()
        && !address.contains(['?', '#', ' '])
        && address.len() <= 512;
    valid.then(|| address.trim_end_matches('/'))
}

/// The Instances catalogued last, for the home page, newest first; Instances hidden from
/// the OPAC are left out.
///
/// # Errors
///
/// When the catalog fails.
pub fn recent<C: CatalogReader + ?Sized>(catalog: &C) -> Result<Vec<RecentInstance>, OpacError> {
    Ok(catalog.recent_instances(RECENT_COUNT)?)
}

/// The scopes of the OPAC bar (docs/specs/repository/deposit.md, stage 5, item 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OpacScope {
    /// The whole public catalog, `escopo=acervo`.
    #[default]
    Catalog,
    /// Instances with a published deposit, `escopo=repositorios`.
    Repository,
}

impl OpacScope {
    /// The scope of an `escopo` value; an unknown value is the catalog (item 4).
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        if key == Self::Repository.key() {
            Self::Repository
        } else {
            Self::Catalog
        }
    }

    /// The value of `escopo`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Catalog => "acervo",
            Self::Repository => "repositorios",
        }
    }
}

/// What a visitor asked the OPAC search for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpacSearch<'a> {
    /// The words typed.
    pub text: &'a str,
    /// The scope chosen in the bar.
    pub scope: OpacScope,
    /// The digital collection kept, in the Repository scope only (item 6).
    pub collection: Option<DigitalCollectionId>,
    /// The page, from 1.
    pub page: usize,
    /// The advanced search's rows, filters, range and sort (docs/specs/catalog/
    /// advanced-search.md, item 35), in both scopes (docs/specs/repository/deposit.md,
    /// stage 5, item 22).
    pub refined: Refined<'a>,
    /// Who searches (docs/specs/catalog/opac-visibility.md, item 26).
    pub sight: OpacSight,
}

/// What an OPAC search asks beyond its words: the advanced search's rows joined, the
/// filters, the year range and the order (docs/specs/catalog/advanced-search.md,
/// items 35 and 36).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refined<'a> {
    /// The rows joined, when they are more than the search box; they replace the words.
    pub rows: Option<&'a FieldQuery>,
    /// The filters: the listing's facets ([`Facet::ALL`]) apply, and in the Repository
    /// scope also the repository's ([`Facet::REPOSITORY`]).
    pub filters: &'a [Filter],
    /// The years of publication kept.
    pub years: Option<YearRange>,
    /// The order asked for.
    pub sort: Option<Sort>,
    /// The order the library chose to start in, while none is asked for; it lists nothing
    /// by itself (docs/specs/catalog/advanced-search.md, item 10a).
    pub starts: Option<Sort>,
}

impl Refined<'_> {
    /// Whether it asks anything beyond the words.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_none() && self.filters.is_empty() && self.years.is_none()
    }
}

/// A value of the "Digital collection" facet, named for display (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionValue {
    /// The collection.
    pub id: DigitalCollectionId,
    /// Its name, or `None` when the collection no longer exists.
    pub name: Option<String>,
    /// Families of the results that belong to it.
    pub families: usize,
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
    /// Items not lent that are there to be read (search-and-record.md, item 4a).
    pub read_here: u32,
    /// The branch each of those belongs to and the one it is at
    /// (docs/specs/opac/branches.md, item 1a).
    pub places: Vec<(BranchId, BranchId)>,
    /// The address that opens it online, when it has online access
    /// (docs/specs/opac/search-and-record.md, items 4 and 24).
    pub online: Option<String>,
    /// The format group of its published deposit's primary file
    /// ([`crate::search::file_format`]), when it has one (deposit.md, stage 5, item 7).
    pub digital: Option<&'static str>,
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
    /// The scope searched: the Repository scope falls back to the catalog when the
    /// institution has no repository.
    pub scope: OpacScope,
    /// The digital collection kept, if any.
    pub collection: Option<CollectionValue>,
    /// The "Digital collection" facet, in the Repository scope only.
    pub collections: Vec<CollectionValue>,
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
    /// The repository's metadata could not be read.
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

/// A page of results for `asked`, with availability read for the whole page at once.
///
/// In the Catalog scope an empty query gives an empty page. The Repository scope keeps
/// Instances with a published deposit, lists them all without words, confirms each hit
/// (and its chosen digital collections) in `repository` before showing it, and counts
/// the "Digital collection" facet. Both scopes read the advanced search of
/// `asked.refined` (item 22); only the Repository scope reads its digital collection and
/// file format filters. In both
/// scopes `repository` marks the results that have a published deposit
/// (docs/specs/repository/deposit.md, stage 5, items 5 to 7). Without `repository` it is
/// the Catalog scope. A page past [`MAX_PAGE`] is read as the last one.
///
/// # Errors
///
/// When the index, the catalog or the repository's metadata fails.
pub fn search<I, C>(
    index: &I,
    catalog: &C,
    repository: Option<&dyn DiscoveryReader>,
    asked: &OpacSearch<'_>,
) -> Result<ResultsPage, OpacError>
where
    I: SearchIndex + ?Sized,
    C: CatalogReader + ?Sized,
{
    let query: String = asked.text.trim().chars().take(MAX_QUERY_CHARS).collect();
    let page = asked.page.clamp(1, MAX_PAGE);
    let scoped = repository.filter(|_| asked.scope == OpacScope::Repository);
    let collection = asked.collection.filter(|_| scoped.is_some());
    let mut found = ResultsPage {
        query,
        total: 0,
        page,
        has_next: false,
        rows: Vec::new(),
        scope: if scoped.is_some() {
            OpacScope::Repository
        } else {
            OpacScope::Catalog
        },
        collection: None,
        collections: Vec::new(),
    };
    let refined = asked.refined;
    // An order alone lists the whole catalog in it, as the "See all" of a Showcase of new
    // titles asks (page-builder.md, item 33).
    if found.query.is_empty() && refined.is_empty() && refined.sort.is_none() && scoped.is_none() {
        return Ok(found);
    }
    let filters = if scoped.is_some() {
        repository_filters(refined.filters, collection)
    } else {
        // A deposit, collection or file format filter is the Repository scope's, never
        // the catalog's.
        refined
            .filters
            .iter()
            .filter(|filter| Facet::ALL.contains(&filter.facet) || filter.facet == Facet::Place)
            .cloned()
            .collect()
    };
    let words = SearchQuery {
        text: if refined.rows.is_some() {
            ""
        } else {
            &found.query
        },
        rows: refined.rows,
        filters: &filters,
        years: refined.years,
        sort: refined.sort.or(refined.starts),
        acquired: None,
        within: None,
    };
    let offset = (page - 1).saturating_mul(PAGE_SIZE);
    let results = index.search(&words, asked.sight.scope(), offset, PAGE_SIZE)?;
    let mut hits = results.hits;
    // The index may lag a withdrawal or a change of membership: SQLite decides (stage
    // 4b), and also gives the badge of each result in both scopes (stage 5, item 7).
    let instances: Vec<InstanceId> = hits.iter().map(|hit| hit.instance).collect();
    let live = match repository {
        Some(reader) => reader.published_deposits(&instances)?,
        None => BTreeMap::new(),
    };
    if let Some(reader) = scoped {
        // A deposit in any of the chosen collections passes (OR inside a facet).
        let chosen: Vec<DigitalCollectionId> = filters
            .iter()
            .filter(|filter| filter.facet == Facet::DigitalCollection)
            .filter_map(|filter| u128::from_str_radix(&filter.value, 16).ok())
            .map(DigitalCollectionId)
            .collect();
        hits.retain(|hit| {
            live.get(&hit.instance).is_some_and(|deposit| {
                chosen.is_empty()
                    || deposit
                        .collections
                        .iter()
                        .any(|(kept, _)| chosen.contains(kept))
            })
        });
        let counts = index.facets(&words, asked.sight.scope())?;
        (found.collections, found.collection) = named_collections(reader, &counts, collection)?;
    }
    found.rows = with_availability(catalog, hits, asked.sight)?;
    for row in &mut found.rows {
        row.digital = live.get(&row.hit.instance).map(|deposit| {
            deposit
                .primary_media_type
                .as_deref()
                .map_or("other", file_format)
        });
    }
    found.total = results.total;
    found.has_next = offset.saturating_add(PAGE_SIZE) < results.total && page < MAX_PAGE;
    Ok(found)
}

/// The record that `typed` alone leads to: the only one `found`, when `typed` is an ISBN or an
/// ISSN and the record has that number (docs/specs/opac/search-and-record.md, item 1a). The
/// record is read to be sure: `1999-2003` may be an ISSN, and a word of a note may be too.
///
/// # Errors
///
/// When the catalog fails.
pub fn record_of_number<C: CatalogReader + ?Sized>(
    catalog: &C,
    found: &ResultsPage,
    typed: &str,
) -> Result<Option<InstanceId>, OpacError> {
    let ([row], 1, 1) = (found.rows.as_slice(), found.total, found.page) else {
        return Ok(None);
    };
    let Some(number) = PublicationNumber::read(number_without_label(typed).unwrap_or(typed)) else {
        return Ok(None);
    };
    let record = row.hit.instance;
    let has_it = catalog.instance(record)?.is_some_and(|instance| {
        instance
            .identifiers
            .iter()
            .any(|(kind, value)| number.is(*kind, value))
    });
    Ok(has_it.then_some(record))
}

/// The filters of the Repository scope: published deposits, with the listing's and the
/// repository's filters of `refined` and the `collection` kept; a deposit filter asked for
/// is read as published (deposit.md, stage 5, items 20 and 22).
fn repository_filters(refined: &[Filter], collection: Option<DigitalCollectionId>) -> Vec<Filter> {
    let mut filters = vec![Filter {
        facet: Facet::Deposit,
        value: "published".to_owned(),
    }];
    filters.extend(
        refined
            .iter()
            .filter(|filter| {
                Facet::ALL.contains(&filter.facet) || Facet::REPOSITORY.contains(&filter.facet)
            })
            .cloned(),
    );
    let kept = collection.map(|id| Filter {
        facet: Facet::DigitalCollection,
        value: format!("{:032x}", id.0),
    });
    filters.extend(kept.filter(|kept| !filters.contains(kept)));
    filters
}

/// The collection facet's values with their names, and the chosen one.
type NamedCollections = (Vec<CollectionValue>, Option<CollectionValue>);

/// The "Digital collection" values of `counts`, named from SQLite, and the chosen one;
/// a value whose collection no longer exists is left out of the facet.
fn named_collections(
    reader: &dyn DiscoveryReader,
    counts: &FacetCounts,
    chosen: Option<DigitalCollectionId>,
) -> Result<NamedCollections, OpacError> {
    let values: Vec<(DigitalCollectionId, usize)> = counts
        .facets
        .iter()
        .filter(|(facet, _)| *facet == Facet::DigitalCollection)
        .flat_map(|(_, values)| values)
        .filter_map(|value| {
            let id = u128::from_str_radix(&value.value, 16).ok()?;
            Some((DigitalCollectionId(id), value.families))
        })
        .collect();
    let mut ids: Vec<DigitalCollectionId> = values.iter().map(|(id, _)| *id).collect();
    ids.extend(chosen);
    let mut names = reader.collection_names(&ids)?;
    let chosen = chosen.map(|id| CollectionValue {
        id,
        name: names.get(&id).cloned(),
        families: values
            .iter()
            .find(|(value, _)| *value == id)
            .map_or(0, |(_, families)| *families),
    });
    let facet = values
        .into_iter()
        .filter_map(|(id, families)| {
            Some(CollectionValue {
                id,
                name: Some(names.remove(&id)?),
                families,
            })
        })
        .collect();
    Ok((facet, chosen))
}

/// The hits with their Items counted and their online access, each read for all of them
/// at once.
pub(crate) fn with_availability<C: CatalogReader + ?Sized>(
    catalog: &C,
    hits: Vec<SearchHit>,
    sight: OpacSight,
) -> Result<Vec<ResultRow>, OpacError> {
    let instances: Vec<InstanceId> = hits.iter().map(|hit| hit.instance).collect();
    let mut online = catalog.online_access(&instances)?;
    let codes = catalog.codes()?;
    let mut counts: BTreeMap<InstanceId, (u32, u32, u32)> = BTreeMap::new();
    let mut places: BTreeMap<InstanceId, Vec<(BranchId, BranchId)>> = BTreeMap::new();
    for copy in catalog.item_statuses(&instances, sight)? {
        let (items, available, read_here) = counts.entry(copy.instance).or_default();
        *items = items.saturating_add(1);
        if copy.state.is_available() {
            *available = available.saturating_add(1);
            let there = places.entry(copy.instance).or_default();
            there.push((copy.home, copy.holding));
        } else if codes.is_read_here(&copy.state) {
            *read_here = read_here.saturating_add(1);
        }
    }
    Ok(hits
        .into_iter()
        .map(|hit| {
            let (items, available, read_here) =
                counts.get(&hit.instance).copied().unwrap_or_default();
            ResultRow {
                online: online.remove(&hit.instance),
                places: places.remove(&hit.instance).unwrap_or_default(),
                hit,
                items,
                available,
                read_here,
                digital: None,
            }
        })
        .collect())
}

/// The family a record belongs to: its Hub when it has one, else its Work.
#[must_use]
pub fn head_of(instance: &InstanceView) -> FamilyHead {
    instance
        .hub
        .map_or(FamilyHead::Work(instance.work), FamilyHead::Hub)
}

/// Works the OPAC canvas draws at most (search-and-record.md, item 21): a uniform title
/// can gather hundreds of Works, and a page of hundreds of blocks is slow to send and to
/// read.
pub const CANVAS_WORKS: usize = 12;

/// A family as the OPAC canvas draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasFamily {
    /// The Works drawn, the record's own among them.
    pub row: FamilyRow,
    /// Public Works of the family left out of the canvas.
    pub more_works: usize,
}

/// The family of Instance `id` as the OPAC canvas draws it
/// (docs/specs/opac/search-and-record.md, item 21): Instances hidden from the OPAC are
/// left out, with the Items a rule hides, and so is a Work left with none, since a reader
/// reaches a Work only through its Instances. At most [`CANVAS_WORKS`] Works are kept, in listing order around the
/// record's own. `id` comes first in its Work, marked as found. Item pills carry no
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
    sight: OpacSight,
) -> Result<Option<CanvasFamily>, OpacError> {
    let (family, more_works) = match head {
        FamilyHead::Work(_) => match listing.families(&[head])?.into_iter().next() {
            Some(family) => (family, 0),
            None => return Ok(None),
        },
        // Only the chosen Works are read: a Hub can gather hundreds.
        FamilyHead::Hub(hub) => {
            let public: Vec<(WorkId, Vec<InstanceId>)> = listing
                .members_seen(hub, sight)?
                .into_iter()
                .filter(|(_, instances)| !instances.is_empty())
                .collect();
            let Some(own) = public
                .iter()
                .position(|(_, instances)| instances.contains(&id))
            else {
                return Ok(None);
            };
            let chosen: Vec<WorkId> = public
                .get(canvas_window(own, public.len()))
                .unwrap_or_default()
                .iter()
                .map(|(work, _)| *work)
                .collect();
            let Some(family) = listing.family_with(head, &chosen)? else {
                return Ok(None);
            };
            (family, public.len().saturating_sub(chosen.len()))
        }
    };
    let mut family = family;
    for work in &mut family.works {
        work.instances.retain(|instance| instance.is_seen(sight));
        for instance in &mut work.instances {
            // Who contributed to one edition is on the staff canvas only (authorities.md,
            // item 93).
            instance.agents.clear();
            instance.places.clear();
        }
        for instance in &mut work.instances {
            instance
                .items
                .retain(|item| sight.sees_item(item.opac_hidden));
        }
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
    Ok(Some(CanvasFamily { row, more_works }))
}

/// The positions of the Works the canvas draws when the record's own is at `own` among
/// `all`: [`CANVAS_WORKS`] of them in listing order, the record's own about the middle, or
/// as near it as the ends of the family allow.
fn canvas_window(own: usize, all: usize) -> std::ops::Range<usize> {
    let end = own
        .saturating_add(CANVAS_WORKS / 2)
        .max(CANVAS_WORKS)
        .min(all);
    end.saturating_sub(CANVAS_WORKS)..end
}

/// The record of one Instance with the Items `sight` sees, or `None` if it does not
/// exist or is hidden from who looks.
///
/// # Errors
///
/// When the catalog fails.
pub fn record<C: CatalogReader + ?Sized>(
    catalog: &C,
    id: InstanceId,
    sight: OpacSight,
) -> Result<Option<RecordPage>, OpacError> {
    // A hidden Instance is not in the public catalogue, nor is a hidden Item of a public
    // one (docs/specs/catalog/opac-visibility.md, items 6 and 11).
    let Some(instance) = catalog
        .instance(id)?
        .filter(|instance| instance.is_seen(sight))
    else {
        return Ok(None);
    };
    let mut items = catalog.items(id)?;
    items.retain(|item| sight.sees_item(item.opac_hidden));
    Ok(Some(RecordPage { instance, items }))
}

/// The Items of a public Instance that the public sees (docs/specs/catalog/opac-visibility.md,
/// item 11).
///
/// # Errors
///
/// When the catalog fails.
pub fn public_items<C: CatalogReader + ?Sized>(
    catalog: &C,
    id: InstanceId,
) -> Result<Vec<ItemView>, OpacError> {
    let mut items = catalog.items(id)?;
    items.retain(|item| !item.opac_hidden);
    Ok(items)
}

/// The record that the number `id` leads to: the one of that number, or the one it was
/// merged into (docs/specs/catalog/record-merge.md, item 42).
///
/// # Errors
///
/// When the catalog fails.
pub fn standing_record<C: CatalogReader + ?Sized>(
    catalog: &C,
    id: InstanceId,
    sight: OpacSight,
) -> Result<Option<RecordPage>, OpacError> {
    record(catalog, catalog.standing(id)?, sight)
}

/// Why the OPAC has no page for a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// No record had it, or the one it leads to is hidden from the OPAC.
    Unknown,
    /// The record was public and left the catalog (docs/specs/catalog/record-bin.md, item
    /// 57).
    Withdrawn,
    /// The record was merged into this one, which the OPAC shows.
    Merged(InstanceId),
}

/// What the address of `id`, which [`record`] does not find, answers (record-merge.md, item
/// 39). A merge leads to what became of the record that stayed.
///
/// # Errors
///
/// When the catalog fails.
pub fn missing<C: CatalogReader + ?Sized>(
    catalog: &C,
    id: InstanceId,
    sight: OpacSight,
) -> Result<Missing, CatalogReadError> {
    let stands = catalog.standing(id)?;
    Ok(match catalog.instance(stands)? {
        Some(kept) if !kept.is_seen(sight) || stands == id => Missing::Unknown,
        Some(_) => Missing::Merged(stands),
        None if catalog.withdrawn(stands)? => Missing::Withdrawn,
        None => Missing::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::{CANVAS_WORKS, canvas_window};

    #[test]
    fn a_small_family_is_drawn_whole() {
        assert_eq!(canvas_window(0, 1), 0..1);
        assert_eq!(canvas_window(4, CANVAS_WORKS), 0..CANVAS_WORKS);
    }

    #[test]
    fn a_large_family_is_drawn_around_the_record() {
        assert_eq!(canvas_window(0, 100), 0..12);
        assert_eq!(canvas_window(50, 100), 44..56);
        assert_eq!(canvas_window(99, 100), 88..100);
        for own in 0..100 {
            let window = canvas_window(own, 100);
            assert!(window.contains(&own) && window.len() == CANVAS_WORKS);
        }
    }
}
