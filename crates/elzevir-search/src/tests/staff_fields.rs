// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff's own fields of the index: the Items' statuses, origins and acquisition days.

use super::*;

#[test]
fn item_statuses_and_acquisition_days_are_the_staffs_alone() {
    // docs/specs/catalog/advanced-search.md, items 45 to 48 and 45a.
    let index = indexed(vec![
        SearchDocument {
            item_statuses: vec!["on_loan", "damaged"],
            item_sources: vec!["purchase", "gift"],
            acquired: vec![20_250_324],
            ..document(1, 1, None, &["por"], &["1"])
        },
        SearchDocument {
            item_statuses: vec!["damaged"],
            item_sources: vec!["gift"],
            acquired: vec![20_190_101, 20_260_115],
            ..document(2, 2, None, &["por"], &["1"])
        },
        document(3, 3, None, &["por"], &["1"]),
    ]);
    let all = SearchQuery::words("");
    let counts = index.facets(&all, SearchScope::Staff).unwrap();
    assert_eq!(
        values(&counts, Facet::ItemStatus),
        [("damaged".to_owned(), 2), ("on_loan".to_owned(), 1)]
    );
    assert_eq!(
        values(&counts, Facet::ItemSource),
        [("gift".to_owned(), 2), ("purchase".to_owned(), 1)]
    );
    let public = index.facets(&all, SearchScope::Public).unwrap();
    assert!(
        public
            .facets
            .iter()
            .all(|(facet, _)| !Facet::STAFF.contains(facet))
    );
    let found = |asked: &SearchQuery<'_>, scope| -> Vec<i64> {
        let mut found: Vec<i64> = index
            .search(asked, scope, 0, 10)
            .unwrap()
            .hits
            .iter()
            .map(|hit| hit.instance.0)
            .collect();
        found.sort_unstable();
        found
    };
    let damaged = Filter::parse([("item_status", "damaged"), ("item_status", "lost")]);
    let filtered = SearchQuery {
        filters: &damaged,
        ..all
    };
    assert_eq!(found(&filtered, SearchScope::Staff), [1, 2]);
    // The OPAC ignores the filter: every Instance.
    assert_eq!(found(&filtered, SearchScope::Public), [1, 2, 3]);
    let range = |from: Option<&str>, to: Option<&str>| SearchQuery {
        acquired: DayRange::parse(from, to),
        ..all
    };
    let staff = |asked: &SearchQuery<'_>| found(asked, SearchScope::Staff);
    assert_eq!(staff(&range(Some("2025-03-24"), Some("2025-03-24"))), [1]);
    // Ends swapped, either end alone, and a day between two of one Instance's Items.
    assert_eq!(
        staff(&range(Some("2026-12-31"), Some("2025-01-01"))),
        [1, 2]
    );
    assert_eq!(staff(&range(Some("2025-04-01"), None)), [2]);
    assert_eq!(staff(&range(None, Some("2019-01-01"))), [2]);
    assert!(staff(&range(Some("2020-01-01"), Some("2025-01-01"))).is_empty());
    assert_eq!(
        found(&range(Some("2025-03-24"), None), SearchScope::Public),
        [1, 2, 3]
    );
}
