// SPDX-License-Identifier: GPL-3.0-or-later
//! The batch change of a barcode list against Koha's, recorded on the oracle
//! (docs/specs/catalog/item-batches.md, item 39, part a1): the same fictional records,
//! exported by Koha with their Items, are imported here; each scenario's list is read and
//! its change applied, and the Items found, the Items changed and the values they end
//! with must be Koha's. The recording comes from `tools/koha-parity/item_batch.pl`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marcxml};
use elzevir_app::item_list::{ItemList, ItemListChange, ItemResult, ListKind, ListLine, ListSet};
use elzevir_app::items::ItemGridSource;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const RECORDING: &str = include_str!("data/koha-item-batch-oracle.tsv");

/// The scenario whose prices are written with fewer decimals than Koha stores them.
const PRICE_TEXT: &str = "price written otherwise";

/// One scenario of the recording.
#[derive(Default)]
struct Scenario {
    name: String,
    list: String,
    change: Vec<(String, Option<String>)>,
    /// Each list entry and the barcode of the Item Koha found for it.
    entries: Vec<(String, Option<String>)>,
    /// Each fictional Item: whether Koha counted it modified, and its columns after
    /// (homebranch, holdingbranch, itype, itemcallnumber, copynumber, stocknumber,
    /// price, replacementprice, dateaccessioned).
    items: Vec<(String, bool, Vec<Option<String>>)>,
    /// How many columns Koha counted as modified, over every Item.
    modified_fields: usize,
}

/// A recorded value: `\N` is NULL.
fn value(text: &str) -> Option<String> {
    (text != "\\N").then(|| text.to_owned())
}

/// The last scenario, which must be `name`.
fn last<'a>(scenarios: &'a mut [Scenario], name: &str) -> &'a mut Scenario {
    let scenario = scenarios.last_mut().unwrap();
    assert_eq!(scenario.name, name);
    scenario
}

/// The records as Koha exported them, and the scenarios in recording order.
fn recording() -> (String, Vec<Scenario>) {
    let mut records = String::from(r#"<collection xmlns="http://www.loc.gov/MARC21/slim">"#);
    let mut scenarios: Vec<Scenario> = Vec::new();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["marcxml", record] => records.push_str(record.trim()),
            ["scenario", name, list, change] => scenarios.push(Scenario {
                name: (*name).to_owned(),
                list: list.replace('|', "\n").replace("\\t", "\t"),
                change: change
                    .split(';')
                    .map(|pair| {
                        let (column, value) = pair.split_once('=').unwrap();
                        let value = Some(value.to_owned()).filter(|value| !value.is_empty());
                        (column.to_owned(), value)
                    })
                    .collect(),
                ..Scenario::default()
            }),
            ["entry", name, entry, found] => last(&mut scenarios, name).entries.push((
                (*entry).to_owned(),
                Some((*found).to_owned()).filter(|found| !found.is_empty()),
            )),
            ["item", name, barcode, modified, after @ ..] => {
                let after = after.iter().map(|text| value(text)).collect();
                last(&mut scenarios, name).items.push((
                    (*barcode).to_owned(),
                    *modified == "1",
                    after,
                ));
            }
            ["result", name, fields, errors] => {
                assert_eq!(*errors, "0", "Koha refused an Item in {name}");
                last(&mut scenarios, name).modified_fields = fields.parse().unwrap();
            }
            _ => panic!("unexpected line {line}"),
        }
    }
    records.push_str("</collection>");
    (records, scenarios)
}

/// A fixed moment, as the web gives one.
fn now() -> jiff::Zoned {
    "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn run(store: &ElzevirStore, command: CatalogCommand) -> CatalogOutput {
    let output = store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(output) = output else {
        panic!("unexpected output {output:?}");
    };
    output
}

/// A store holding Koha's fictional records, their codes named as Koha wrote them.
fn imported(dir: &tempfile::TempDir, records: &str) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = [
        (CodeTable::Branch, "FICA"),
        (CodeTable::Branch, "FICB"),
        (CodeTable::ItemType, "FICL"),
        (CodeTable::ItemType, "FICR"),
    ];
    for (table, code) in codes {
        run(
            &store,
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                name: code.to_owned(),
                code: code.to_owned(),
            }]),
        );
    }
    let report = import_marcxml(records.as_bytes(), &store, &ImportOptions::default()).unwrap();
    assert!(
        report.failures.is_empty() && report.item_failures.is_empty(),
        "{report:?}"
    );
    assert_eq!((report.imported, report.items), (4, 12));
    store
}

/// The id of the row of `table` named `name`.
fn named(store: &ElzevirStore, table: &str, name: &str) -> i64 {
    store
        .readers()
        .read(|c| {
            c.query_row(
                &format!("SELECT id FROM {table} WHERE name = ?1"),
                [name],
                |row| row.get(0),
            )
        })
        .unwrap()
}

/// Koha's change as the list change sets it: a column and a value, or a blank.
fn sets(store: &ElzevirStore, change: &[(String, Option<String>)]) -> Vec<ListSet> {
    let amount = |value: &Option<String>| {
        value.as_deref().map(|text| {
            let (whole, cents) = text.split_once('.').unwrap_or((text, ""));
            Money(
                whole.parse::<i64>().unwrap() * 100
                    + format!("{cents:0<2}").parse::<i64>().unwrap(),
            )
        })
    };
    change
        .iter()
        .map(|(column, value)| match column.as_str() {
            "homebranch" => ListSet::HomeBranch(BranchId(named(
                store,
                "branches",
                value.as_deref().unwrap(),
            ))),
            "holdingbranch" => ListSet::HoldingBranch(BranchId(named(
                store,
                "branches",
                value.as_deref().unwrap(),
            ))),
            "itype" => ListSet::Policy(PolicyId(named(
                store,
                "circulation_policies",
                value.as_deref().unwrap(),
            ))),
            "itemcallnumber" => ListSet::CallNumber(value.clone()),
            "copynumber" => ListSet::CopyNumber(value.clone()),
            "stocknumber" => ListSet::InventoryNumber(value.clone()),
            "price" => ListSet::Price(amount(value)),
            "replacementprice" => ListSet::ReplacementPrice(amount(value)),
            "dateaccessioned" => {
                ListSet::AcquiredOn(value.as_deref().map(|date| date.parse().unwrap()))
            }
            other => panic!("unexpected column {other}"),
        })
        .collect()
}

/// An Item's columns as the recording prints them.
fn stored(store: &ElzevirStore, barcode: &str) -> Vec<Option<String>> {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT home.name, holding.name, policy.name, items.call_number,
                        items.copy_number, items.inventory_number,
                        CASE WHEN items.price_cents IS NOT NULL
                             THEN printf('%d.%02d', items.price_cents / 100,
                                         items.price_cents % 100) END,
                        CASE WHEN items.replacement_price_cents IS NOT NULL
                             THEN printf('%d.%02d', items.replacement_price_cents / 100,
                                         items.replacement_price_cents % 100) END,
                        items.acquired_on
                 FROM items
                 JOIN branches AS home ON home.id = items.home_branch
                 JOIN branches AS holding ON holding.id = items.holding_branch
                 JOIN circulation_policies AS policy ON policy.id = items.policy_id
                 WHERE items.barcode = ?1",
                [barcode],
                |row| (0..9).map(|i| row.get::<_, Option<String>>(i)).collect(),
            )
        })
        .unwrap()
}

#[test]
fn a_barcode_list_changes_the_items_koha_changes() {
    let (records, scenarios) = recording();
    assert_eq!(scenarios.len(), 4);
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir, &records);
    for scenario in &scenarios {
        let name = &scenario.name;
        // The list finds the Items Koha finds, in its order (items 2 and 5).
        let list = ItemList::read(ListKind::Barcodes, &scenario.list).unwrap();
        let lines = store.listed_items(&list).unwrap();
        let found: Vec<(String, Option<String>)> = lines
            .iter()
            .map(|line| match line {
                ListLine::Found { entry, item } => (entry.clone(), item.barcode.clone()),
                ListLine::NotFound(entry) => (entry.clone(), None),
            })
            .collect();
        assert_eq!(found, scenario.entries, "{name}: the list");
        let items: Vec<ItemId> = lines
            .iter()
            .filter_map(|line| match line {
                ListLine::Found { item, .. } => Some(item.item),
                ListLine::NotFound(_) => None,
            })
            .collect();

        let change = ItemListChange::new(items, sets(&store, &scenario.change), now()).unwrap();
        let CatalogOutput::ItemListChanged(outcomes) =
            run(&store, CatalogCommand::ChangeItemList(Box::new(change)))
        else {
            panic!("{name}: not a list change");
        };
        let mut columns_changed = 0;
        for (barcode, modified, after) in &scenario.items {
            // Every value ends as Koha's, listed or not.
            assert_eq!(&stored(&store, barcode), after, "{name}: {barcode}");
            let outcome = outcomes.iter().find(|outcome| outcome.label == *barcode);
            let changed = match outcome.map(|outcome| &outcome.result) {
                Some(ItemResult::Changed { columns, .. }) => {
                    columns_changed += columns.len();
                    true
                }
                Some(ItemResult::Unchanged) | None => false,
                Some(other) => panic!("{name}: {barcode} {other:?}"),
            };
            // Choice (item-batches.md, section 5): Koha compares the text of a price, so
            // "45.9" over a stored 45.90 counts as modified; the Elzevir compares amounts.
            let koha = *modified && !(name == PRICE_TEXT && barcode == "FICT-Q01");
            assert_eq!(changed, koha, "{name}: {barcode} modified");
        }
        // The same deviation in the count: Koha counts both prices of Q01 and the price of
        // Q02, whose amounts stay as they were.
        let deviation = usize::from(name == PRICE_TEXT) * 3;
        assert_eq!(
            columns_changed + deviation,
            scenario.modified_fields,
            "{name}: modified columns"
        );
    }
}
