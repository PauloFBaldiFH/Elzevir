// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a search, one by one (docs/specs/catalog/items-as-a-list.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::items_found::{ItemOrder, ItemsAsked, ItemsFoundReader, SHELF_ORDER_LIMIT};
use elzevir_app::search::DayRange;
use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
fn library(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes.branches.into_iter().map(|c| (CodeTable::Branch, c));
    let types = codes
        .item_types
        .into_iter()
        .map(|c| (CodeTable::ItemType, c));
    let names = branches
        .chain(types)
        .map(|(table, code)| NamedCode {
            table,
            name: code.clone(),
            code,
        })
        .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(names)))
        .unwrap()
        .wait()
        .unwrap();
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store
}

/// Seven Items in a branch of their own, as (barcode, accession number, call number,
/// acquisition date, price in cents).
type Copy = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<i64>,
);
const COPIES: [Copy; 7] = [
    (
        "L0",
        Some("10"),
        Some("869.35 A"),
        Some("2026-03-01"),
        Some(5_000),
    ),
    ("L1", Some("9"), Some("869.4 B"), Some("2025-01-31"), None),
    ("L2", Some("T-1"), Some("R 1"), Some("by gift"), Some(1_250)),
    ("L3", None, None, None, Some(0)),
    (
        "L4",
        Some("100"),
        Some("869.3 C"),
        Some("2025-12-31"),
        Some(990),
    ),
    ("L5", Some(" "), Some("900 X"), Some("2025-02-30"), None),
    (
        "L6",
        Some("2"),
        Some("100 Z"),
        Some("2024-06-15"),
        Some(12_000),
    ),
];

/// `L3` is lost, `L4` damaged and on loan, `L5` in transit and `L6` on the hold shelf.
fn copies(dir: &tempfile::TempDir) -> BranchId {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch("INSERT INTO branches (name) VALUES ('Branch East')")
        .unwrap();
    let branch = connection.last_insert_rowid();
    let ids: Vec<i64> = connection
        .prepare("SELECT id FROM items ORDER BY id LIMIT 7")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (id, (barcode, accession, call_number, acquired, price)) in ids.iter().zip(COPIES) {
        connection
            .execute(
                "UPDATE items SET home_branch = ?2, holding_branch = ?2, barcode = ?3,
                        inventory_number = ?4, call_number = ?5, acquired_on = ?6,
                        price_cents = ?7, lost = ?8, damaged = ?9, withdrawn = 0,
                        not_for_loan = 0, restricted = 0
                 WHERE id = ?1",
                rusqlite::params![
                    id,
                    branch,
                    barcode,
                    accession,
                    call_number,
                    acquired,
                    price,
                    i64::from(barcode == "L3"),
                    i64::from(barcode == "L4")
                ],
            )
            .unwrap();
    }
    connection
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adults', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 SELECT 5, 'F1', 'Fictional', home_branch, 1, '2026-01-01', '2027-01-01'
                 FROM items WHERE barcode = 'L4';
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, home_branch, '2026-12-01',
                        '2027-01-01T23:59:00-03:00[America/Sao_Paulo]', 0
                 FROM items WHERE barcode = 'L4';
             INSERT INTO transfers (item_id, from_branch, to_branch, sent_at, reason)
                 SELECT id, home_branch, home_branch, '2026-12-01', 'Manual'
                 FROM items WHERE barcode = 'L5';
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since)
                 SELECT 5, instance_id, id, home_branch, 0, '2026-12-01', '2026-12-01', 'W',
                        '2026-12-02'
                 FROM items WHERE barcode = 'L6';
             INSERT INTO item_sources (item_id, source)
                 SELECT id, CASE barcode WHEN 'L1' THEN 'gift' ELSE 'purchase' END
                 FROM items WHERE barcode IN ('L0', 'L1');",
        )
        .unwrap();
    BranchId(branch)
}

fn barcodes(store: &ElzevirStore, asked: &ItemsAsked) -> Vec<String> {
    let found = store.items_found(asked, 0, 100).unwrap();
    assert_eq!(found.total, found.items.len());
    assert_eq!(found.order, asked.order);
    found
        .items
        .into_iter()
        .map(|item| item.view.barcode.unwrap())
        .collect()
}

#[test]
fn the_items_come_in_each_order_with_the_ones_without_the_value_last() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = copies(&dir);
    let ordered = |order, descending| {
        let asked = ItemsAsked {
            branches: vec![branch],
            order,
            descending,
            ..ItemsAsked::default()
        };
        barcodes(&store, &asked).concat().replace('L', "")
    };
    assert_eq!(ordered(ItemOrder::Barcode, false), "0123456");
    assert_eq!(ordered(ItemOrder::Barcode, true), "6543210");
    // 2, 9, 10, 100, then what is not a number, then what has none.
    assert_eq!(ordered(ItemOrder::Accession, false), "6104235");
    assert_eq!(ordered(ItemOrder::Accession, true), "2401635");
    // 100, 869.3, 869.35, 869.4, 900, then what Dewey does not place, then no number.
    assert_eq!(ordered(ItemOrder::Shelf, false), "6401523");
    assert_eq!(ordered(ItemOrder::Shelf, true), "5104623");
    // Free text and a day that does not exist are no date.
    assert_eq!(ordered(ItemOrder::Acquired, false).get(..4), Some("6140"));
    assert_eq!(ordered(ItemOrder::Acquired, true).get(..4), Some("0416"));
    assert_eq!(ordered(ItemOrder::Price, false), "3420615");
    assert_eq!(ordered(ItemOrder::Price, true), "6024315");
}

#[test]
fn a_filter_of_the_item_chooses_the_items_and_not_all_of_their_titles() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = copies(&dir);
    let with = |change: fn(&mut ItemsAsked)| {
        let mut asked = ItemsAsked {
            branches: vec![branch],
            ..ItemsAsked::default()
        };
        change(&mut asked);
        barcodes(&store, &asked).join(" ")
    };
    assert_eq!(with(|asked| asked.available = true), "L0 L1 L2");
    assert_eq!(with(|asked| asked.statuses = vec!["on_loan"]), "L4");
    assert_eq!(with(|asked| asked.statuses = vec!["damaged"]), "L4");
    assert_eq!(
        with(|asked| asked.statuses = vec!["in_transit", "on_hold_shelf", "lost"]),
        "L3 L5 L6"
    );
    assert_eq!(with(|asked| asked.statuses = vec!["withdrawn"]), "");
    assert_eq!(
        with(|asked| asked.acquired = DayRange::parse(Some("2025-01-31"), Some("2025-12-31"))),
        "L1 L4"
    );
    assert_eq!(
        with(|asked| asked.acquired = DayRange::parse(None, Some("2025-01-31"))),
        "L1 L6"
    );
    assert_eq!(with(|asked| asked.sources = vec![ItemSource::Gift]), "L1");
    assert_eq!(
        with(|asked| asked.sources = vec![ItemSource::Purchase, ItemSource::Gift]),
        "L0 L1"
    );
    assert_eq!(with(|asked| asked.instances = Some(Vec::new())), "");
    let picked = |ids: Vec<ItemId>| {
        let asked = ItemsAsked {
            items: Some(ids),
            ..ItemsAsked::default()
        };
        barcodes(&store, &asked).join(" ")
    };
    let asked = ItemsAsked {
        branches: vec![branch],
        ..ItemsAsked::default()
    };
    let items = store.items_found(&asked, 0, 100).unwrap().items;
    assert_eq!(picked(vec![items[5].view.id, items[2].view.id]), "L2 L5");
    assert_eq!(picked(Vec::new()), "");
    // Outside the branch the same titles have other copies, which the filter leaves out.
    let all = store.items_found(&ItemsAsked::default(), 0, 1).unwrap();
    assert!(all.total > COPIES.len());
    assert_eq!(all.items.len(), 1);
}

#[test]
fn a_page_says_how_many_items_there_are_and_a_title_has_its_items_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = copies(&dir);
    let asked = ItemsAsked {
        branches: vec![branch],
        order: ItemOrder::Shelf,
        ..ItemsAsked::default()
    };
    let page = store.items_found(&asked, 2, 2).unwrap();
    assert_eq!(page.total, 7);
    let shown: Vec<_> = page
        .items
        .iter()
        .map(|item| (item.view.barcode.as_deref().unwrap(), item.price))
        .collect();
    assert_eq!(shown, [("L0", Some(Money(5_000))), ("L1", None)]);
    assert!(store.items_found(&asked, 7, 2).unwrap().items.is_empty());

    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (instance, copies): (i64, i64) = connection
        .query_row(
            "SELECT instance_id, (SELECT count(*) FROM items AS other
                                  WHERE other.instance_id = items.instance_id)
             FROM items WHERE barcode = 'L0'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let asked = ItemsAsked {
        instances: Some(vec![InstanceId(instance)]),
        order: ItemOrder::Title,
        ..ItemsAsked::default()
    };
    let found = store.items_found(&asked, 0, 100).unwrap();
    assert_eq!(i64::try_from(found.total).unwrap(), copies);
    assert!(!found.items[0].title.is_empty());
}

#[test]
fn a_list_too_long_for_the_order_of_the_shelf_says_the_order_it_came_in() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             SELECT items.instance_id, 'M' || n.i, items.home_branch, items.holding_branch,
                    items.policy_id
             FROM n, (SELECT * FROM items ORDER BY id LIMIT 1) AS items",
            [i64::try_from(SHELF_ORDER_LIMIT).unwrap()],
        )
        .unwrap();
    let asked = ItemsAsked {
        order: ItemOrder::Shelf,
        ..ItemsAsked::default()
    };
    let found = store.items_found(&asked, 0, 5).unwrap();
    assert!(found.total > SHELF_ORDER_LIMIT);
    assert_eq!(found.order, ItemOrder::Barcode);
}

#[test]
fn a_list_is_read_in_parts_that_neither_repeat_nor_skip_an_item() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = copies(&dir);
    let asked = ItemsAsked {
        branches: vec![branch],
        ..ItemsAsked::default()
    };
    let whole = store.items_after(&asked, ItemId(0), 100).unwrap();
    assert_eq!((whole.left, whole.items.len()), (7, 7));
    assert!(whole.items.is_sorted());

    let first = store.items_after(&asked, ItemId(0), 3).unwrap();
    assert_eq!((first.left, first.items.as_slice()), (7, &whole.items[..3]));
    // An Item read before leaves the list, and the next part starts where it did.
    let gone = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    gone.execute(
        "UPDATE items SET home_branch = (SELECT min(id) FROM branches) WHERE id = ?1",
        [whole.items[0].0],
    )
    .unwrap();
    let next = store.items_after(&asked, whole.items[2], 3).unwrap();
    assert_eq!((next.left, next.items.as_slice()), (4, &whole.items[3..6]));
    let last = store.items_after(&asked, whole.items[6], 3).unwrap();
    assert_eq!((last.left, last.items.len()), (0, 0));
}
