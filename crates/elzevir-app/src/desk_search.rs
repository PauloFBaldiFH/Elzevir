// SPDX-License-Identifier: GPL-3.0-or-later
//! From the barcode box to the catalog: the Items to offer for a text that is no Item's
//! barcode (docs/specs/circulation/desk-search.md).

use crate::catalog::{CatalogReader, ItemView};
use crate::listing::ListingError;
use crate::opac::MAX_QUERY_CHARS;
use crate::search::{SearchIndex, SearchQuery, SearchScope};

/// How many records are read, best first (Koha: `simple_search_compat($query, 0, 10)`).
pub const RECORDS: usize = 10;

/// How many Items the list shows at most.
pub const MAX_ITEMS: usize = 100;

/// An Item to offer, with the names of its record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundItem {
    /// The record's title.
    pub title: String,
    /// The record's first contributor.
    pub author: Option<String>,
    /// Its barcode, which the checkout reads.
    pub barcode: String,
    /// The Item.
    pub item: ItemView,
}

/// What the catalog has for the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskSearch {
    /// How many records match in all.
    pub records: usize,
    /// How many of them were read.
    pub read: usize,
    /// How many Items with a barcode the records read have.
    pub total: usize,
    /// The Items offered, at most [`MAX_ITEMS`].
    pub items: Vec<FoundItem>,
}

impl DeskSearch {
    /// Whether the catalog has more than the list shows.
    #[must_use]
    pub fn cut(&self) -> bool {
        self.records > self.read || self.total > self.items.len()
    }
}

/// The Items of the first records matching `text`, or `None` when there is no word to
/// look for (items 3 and 4).
///
/// Koha: `circ/circulation.pl`, the search of `itemBarcodeFallbackSearch`.
///
/// # Errors
///
/// When the index or the catalog fails.
pub fn find<I, C>(index: &I, catalog: &C, text: &str) -> Result<Option<DeskSearch>, ListingError>
where
    I: SearchIndex + ?Sized,
    C: CatalogReader + ?Sized,
{
    let text: String = text.trim().chars().take(MAX_QUERY_CHARS).collect();
    if text.is_empty() {
        return Ok(None);
    }
    let results = index.search(&SearchQuery::words(&text), SearchScope::Staff, 0, RECORDS)?;
    let read = results.hits.len();
    let mut found = Vec::with_capacity(read);
    for hit in results.hits {
        let items = catalog.items(hit.instance)?;
        found.push((hit.title, hit.main_contributor, items));
    }
    let (total, items) = offered(found);
    Ok(Some(DeskSearch {
        records: results.total,
        read,
        total,
        items,
    }))
}

/// The Items with a barcode of each record, in the order of the records and then of the
/// barcodes: how many there are, and the first [`MAX_ITEMS`].
fn offered(records: Vec<(String, Option<String>, Vec<ItemView>)>) -> (usize, Vec<FoundItem>) {
    let mut total = 0;
    let mut offered = Vec::new();
    for (title, author, items) in records {
        let mut coded: Vec<(String, ItemView)> = items
            .into_iter()
            .filter_map(|item| item.barcode.clone().map(|barcode| (barcode, item)))
            .collect();
        coded.sort_by(|(one, _), (other, _)| one.cmp(other));
        total += coded.len();
        let room = MAX_ITEMS - offered.len();
        offered.extend(
            coded
                .into_iter()
                .take(room)
                .map(|(barcode, item)| FoundItem {
                    title: title.clone(),
                    author: author.clone(),
                    barcode,
                    item,
                }),
        );
    }
    (total, offered)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};

    use super::*;
    use crate::catalog::{ItemStatus, Movement};

    fn item(id: i64, barcode: Option<&str>) -> ItemView {
        ItemView {
            id: ItemId(id),
            barcode: barcode.map(str::to_owned),
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            status: ItemStatus::default(),
            due: None,
            movement: Movement::Shelved,
            acquired_on: None,
            source: None,
            opac_hidden: false,
            courses: Vec::new(),
            taken: Vec::new(),
        }
    }

    #[test]
    fn items_come_by_record_and_then_by_barcode_and_one_without_barcode_is_left_out() {
        let (total, items) = offered(vec![
            (
                "First".to_owned(),
                None,
                vec![item(1, Some("B2")), item(2, None), item(3, Some("B1"))],
            ),
            ("Second".to_owned(), None, vec![item(4, Some("A1"))]),
        ]);
        let codes: Vec<&str> = items.iter().map(|found| found.barcode.as_str()).collect();
        assert_eq!((total, codes), (3, vec!["B1", "B2", "A1"]));
    }

    #[test]
    fn a_record_with_many_items_is_cut_and_the_total_is_kept() {
        let many: Vec<ItemView> = (0..150)
            .map(|id| item(id, Some(&format!("P{id:03}"))))
            .collect();
        let (total, items) = offered(vec![
            ("Periodical".to_owned(), None, many),
            ("Other".to_owned(), None, vec![item(900, Some("Z1"))]),
        ]);
        assert_eq!((total, items.len()), (151, MAX_ITEMS));
        let found = DeskSearch {
            records: 2,
            read: 2,
            total,
            items,
        };
        assert!(found.cut());
    }
}
