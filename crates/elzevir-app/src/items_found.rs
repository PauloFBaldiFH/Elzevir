// SPDX-License-Identifier: GPL-3.0-or-later

//! The Items of a search, one by one (docs/specs/catalog/items-as-a-list.md): the words
//! and the filters of the titles find the Instances, and the filters that name something
//! of the Item then choose among their Items.
//!
//! Koha: `catalogue/itemsearch.pl`, a page of its own with its own fields.

use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, ItemId, Money, SublocationId};

use crate::catalog::{CatalogReadError, ItemView};
use crate::item_list::{ListKind, ListRefusal, MAX_LIST, listed};
use crate::listing::FamilyHead;
use crate::search::{
    AVAILABLE, DayRange, Facet, ITEM_STATUSES, SearchError, SearchIndex, SearchQuery, SearchScope,
};
use crate::search_place::side;

/// How many Items are put in the order of the shelf at once (item 8). The order is worked
/// out from each call number, so a longer list has to be narrowed first.
pub const SHELF_ORDER_LIMIT: usize = 20_000;

/// The order of the list (item 7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemOrder {
    /// By barcode.
    #[default]
    Barcode,
    /// By accession number, whole numbers by their value.
    Accession,
    /// As the books stand on the shelf.
    Shelf,
    /// By title, without its initial article.
    Title,
    /// By acquisition date.
    Acquired,
    /// By price.
    Price,
}

impl ItemOrder {
    /// Every order, as the page offers them.
    pub const ALL: [Self; 6] = [
        Self::Barcode,
        Self::Accession,
        Self::Shelf,
        Self::Title,
        Self::Acquired,
        Self::Price,
    ];

    /// The stable name, used in addresses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Barcode => "barcode",
            Self::Accession => "accession",
            Self::Shelf => "shelf",
            Self::Title => "title",
            Self::Acquired => "acquired",
            Self::Price => "price",
        }
    }

    /// The order called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|order| order.name() == name)
    }
}

/// What the store is asked for: values of one field are alternatives, and every field
/// that has some must hold (item 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemsAsked {
    /// The Instances the search found; `None` when nothing was searched for.
    pub instances: Option<Vec<InstanceId>>,
    /// The Items picked one by one; `None` when none was (item 10).
    pub items: Option<Vec<ItemId>>,
    /// Home branches.
    pub branches: Vec<BranchId>,
    /// The branches they are at now.
    pub branches_now: Vec<BranchId>,
    /// Where the search looks: the branches they belong to, then the ones they are at, either
    /// being enough (docs/specs/opac/branches.md, item 8); `None` for everywhere.
    pub place: Option<(Vec<BranchId>, Vec<BranchId>)>,
    /// Shelving places.
    pub locations: Vec<SublocationId>,
    /// Collections.
    pub collections: Vec<CollectionId>,
    /// Only what can be lent now.
    pub available: bool,
    /// Statuses, as [`ItemView::statuses`] names them.
    pub statuses: Vec<&'static str>,
    /// How the library came to have them.
    pub sources: Vec<ItemSource>,
    /// Acquisition days.
    pub acquired: Option<DayRange>,
    /// The order.
    pub order: ItemOrder,
    /// Whether the order runs backwards. Items without the value come last either way.
    pub descending: bool,
}

impl ItemsAsked {
    /// What `query` says about the Items themselves, still without its Instances.
    #[must_use]
    pub fn of(query: &SearchQuery<'_>, order: ItemOrder, descending: bool) -> Self {
        let numbers = |facet: Facet| -> Vec<i64> {
            values(query, facet)
                .filter_map(|value| value.parse().ok())
                .collect()
        };
        Self {
            instances: None,
            items: None,
            branches: numbers(Facet::Branch).into_iter().map(BranchId).collect(),
            branches_now: numbers(Facet::BranchNow)
                .into_iter()
                .map(BranchId)
                .collect(),
            place: place_of(query),
            locations: numbers(Facet::Location)
                .into_iter()
                .map(SublocationId)
                .collect(),
            collections: numbers(Facet::Collection)
                .into_iter()
                .map(CollectionId)
                .collect(),
            available: values(query, Facet::Availability).any(|value| value == AVAILABLE),
            statuses: ITEM_STATUSES
                .into_iter()
                .filter(|status| values(query, Facet::ItemStatus).any(|value| value == *status))
                .collect(),
            sources: ItemSource::ALL
                .into_iter()
                .filter(|s| values(query, Facet::ItemSource).any(|value| value == s.as_str()))
                .collect(),
            acquired: query.acquired,
            order,
            descending,
        }
    }
}

/// The branches where `query` looks; two empty lists when they are of no branch on record.
fn place_of(query: &SearchQuery<'_>) -> Option<(Vec<BranchId>, Vec<BranchId>)> {
    let mut sides = None;
    for value in values(query, Facet::Place) {
        let (home, now): &mut (Vec<BranchId>, Vec<BranchId>) = sides.get_or_insert_default();
        let Some((side, branch)) = side(value) else {
            continue;
        };
        if let Ok(branch) = branch.parse() {
            let kept = if side.home() { home } else { now };
            kept.push(BranchId(branch));
        }
    }
    sides
}

fn values<'a>(query: &SearchQuery<'a>, facet: Facet) -> impl Iterator<Item = &'a str> {
    query
        .filters
        .iter()
        .filter(move |filter| filter.facet == facet)
        .map(|filter| filter.value.as_str())
}

/// One Item of the list. It never says who has the Item (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundItem {
    /// The Item, with its status now.
    pub view: ItemView,
    /// The title of its Instance.
    pub title: String,
    /// The family of its Instance in the listing.
    pub family: FamilyHead,
    /// What was paid for it.
    pub price: Option<Money>,
    /// What it costs to replace.
    pub replacement_price: Option<Money>,
}

/// A page of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemsFound {
    /// How many Items there are in all.
    pub total: usize,
    /// The order they came in: [`ItemOrder::Barcode`] when the shelf order was asked for
    /// and there are more than [`SHELF_ORDER_LIMIT`].
    pub order: ItemOrder,
    /// The Items of the page.
    pub items: Vec<FoundItem>,
}

/// A part of a list too long to be read at once, by the numbers of its Items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemsPart {
    /// How many Items the list still had, with the ones of this part.
    pub left: usize,
    /// The Items of this part, in the order of their numbers.
    pub items: Vec<ItemId>,
}

/// Reads the Items of a list.
pub trait ItemsFoundReader: Send + Sync {
    /// The Items `asked` for, skipping `offset` and returning at most `limit`.
    ///
    /// # Errors
    ///
    /// When the catalog cannot be read.
    fn items_found(
        &self,
        asked: &ItemsAsked,
        offset: usize,
        limit: usize,
    ) -> Result<ItemsFound, CatalogReadError>;

    /// The Items `asked` for whose numbers come after `after`, at most `limit`, in the order
    /// of their numbers: what is added or deleted between two parts repeats and skips
    /// nothing else.
    ///
    /// # Errors
    ///
    /// When the catalog cannot be read.
    fn items_after(
        &self,
        asked: &ItemsAsked,
        after: ItemId,
        limit: usize,
    ) -> Result<ItemsPart, CatalogReadError>;
}

/// Why a list could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ItemsFoundError {
    /// The index failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// The catalog failed.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

/// The Items of what `query` finds.
///
/// # Errors
///
/// When the index or the catalog cannot be read.
pub fn items_of(
    index: &dyn SearchIndex,
    items: &dyn ItemsFoundReader,
    query: &SearchQuery<'_>,
    (order, descending): (ItemOrder, bool),
    (offset, limit): (usize, usize),
) -> Result<ItemsFound, ItemsFoundError> {
    let asked = asked_of(index, query, order, descending)?;
    Ok(items.items_found(&asked, offset, limit)?)
}

/// The next part of the Items of what `query` finds, after the Item `after`.
///
/// # Errors
///
/// When the index or the catalog cannot be read.
pub fn part_of(
    index: &dyn SearchIndex,
    items: &dyn ItemsFoundReader,
    query: &SearchQuery<'_>,
    after: ItemId,
    limit: usize,
) -> Result<ItemsPart, ItemsFoundError> {
    let asked = asked_of(index, query, ItemOrder::default(), false)?;
    Ok(items.items_after(&asked, after, limit)?)
}

/// What the store is asked for, with the Instances the index finds.
fn asked_of(
    index: &dyn SearchIndex,
    query: &SearchQuery<'_>,
    order: ItemOrder,
    descending: bool,
) -> Result<ItemsAsked, SearchError> {
    let mut asked = ItemsAsked::of(query, order, descending);
    if !query.is_plain() {
        asked.instances = Some(index.matching(query, SearchScope::Staff)?);
    }
    Ok(asked)
}

/// `found` as the box of the item batches: barcodes, or numbers when an Item has no
/// barcode that reads back as itself (item 11).
///
/// # Errors
///
/// [`ListRefusal::TooMany`] when there are more Items than a batch takes, which
/// `found` then does not hold whole.
pub fn batch_of(found: &ItemsFound) -> Result<(ListKind, String), ListRefusal> {
    if found.total > MAX_LIST {
        return Err(ListRefusal::TooMany {
            count: found.total,
            max: MAX_LIST,
        });
    }
    let views: Vec<&ItemView> = found.items.iter().map(|item| &item.view).collect();
    Ok(listed(&views))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Filter;

    fn filters(pairs: &[(&str, &str)]) -> Vec<Filter> {
        Filter::parse(pairs.iter().copied())
    }

    #[test]
    fn the_filters_of_the_item_are_read_and_the_ones_of_the_title_are_left_to_the_index() {
        let filters = filters(&[
            ("language", "por"),
            ("branch", "2"),
            ("branch", "3"),
            ("location", "7"),
            ("collection", "x"),
            ("availability", "available"),
            ("item_status", "damaged"),
            ("item_status", "stolen"),
            ("item_source", "gift"),
            ("item_source", "found"),
        ]);
        let query = SearchQuery {
            filters: &filters,
            acquired: DayRange::parse(Some("2026-01-01"), None),
            ..SearchQuery::words("")
        };
        assert_eq!(
            ItemsAsked::of(&query, ItemOrder::Price, true),
            ItemsAsked {
                branches_now: Vec::new(),
                place: None,
                instances: None,
                items: None,
                branches: vec![BranchId(2), BranchId(3)],
                locations: vec![SublocationId(7)],
                collections: Vec::new(),
                available: true,
                statuses: vec!["damaged"],
                sources: vec![ItemSource::Gift],
                acquired: Some(DayRange {
                    from: Some(20_260_101),
                    to: None,
                }),
                order: ItemOrder::Price,
                descending: true,
            }
        );
    }

    #[test]
    fn more_items_than_a_batch_takes_are_refused_with_both_numbers() {
        let found = |total| ItemsFound {
            total,
            order: ItemOrder::Barcode,
            items: Vec::new(),
        };
        assert_eq!(
            batch_of(&found(MAX_LIST + 1)),
            Err(ListRefusal::TooMany {
                count: MAX_LIST + 1,
                max: MAX_LIST,
            })
        );
        assert_eq!(batch_of(&found(0)), Ok((ListKind::Barcodes, String::new())));
    }

    #[test]
    fn every_order_is_found_by_its_name() {
        for order in ItemOrder::ALL {
            assert_eq!(ItemOrder::from_name(order.name()), Some(order));
        }
        assert_eq!(ItemOrder::from_name("patron"), None);
    }
}
