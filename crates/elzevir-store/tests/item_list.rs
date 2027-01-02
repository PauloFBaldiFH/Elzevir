// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a list changed one by one, every Item that passes written in one
//! transaction (docs/specs/catalog/item-batches.md, items 8 to 12).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_list::{
    ItemListChange, ItemResult, ListColumn, ListLoans, ListRefusal, ListSet, ListedOutcome,
};
use elzevir_app::item_status::ItemStatusChanged;
use elzevir_app::items::{ItemColumn, RowProblem};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, ItemId, Money, SublocationId};
use elzevir_marc::Limits;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

fn imported(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // The file's branches and item types must be named before its Items come in.
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code));
    let types = codes
        .item_types
        .into_iter()
        .map(|code| (CodeTable::ItemType, code));
    for (table, code) in branches.chain(types) {
        run(
            &store,
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                name: code.clone(),
                code,
            }]),
        )
        .unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store
}

/// A fixed moment, as the web gives one.
fn now() -> jiff::Zoned {
    "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn run(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

/// The outcomes of a list change that the store accepted.
fn changed(store: &ElzevirStore, items: &[ItemId], set: Vec<ListSet>) -> Vec<ListedOutcome> {
    let change = ItemListChange::new(items.to_vec(), set, now()).unwrap();
    let CatalogOutput::ItemListChanged(outcomes) =
        run(store, CatalogCommand::ChangeItemList(Box::new(change))).unwrap()
    else {
        panic!("not a list change");
    };
    outcomes
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

fn text(store: &ElzevirStore, sql: &str) -> Option<String> {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

/// A new branch with one shelving place of its own.
fn branch_with_place(store: &ElzevirStore) -> (BranchId, SublocationId) {
    let create = |list, name: &str| {
        let CatalogOutput::RegistryChanged(Some(entry)) = run(
            store,
            CatalogCommand::ChangeRegistry(RegistryChange::Create {
                list,
                name: name.to_owned(),
            }),
        )
        .unwrap() else {
            panic!("nothing created");
        };
        entry
    };
    let RegistryEntry::Branch(branch) = create(RegistryList::Branches, "Filial Leste") else {
        panic!("a branch");
    };
    let RegistryEntry::Sublocation(place) = create(RegistryList::Sublocations(branch), "Infantil")
    else {
        panic!("a shelving place");
    };
    (branch, place)
}

/// Two Items of one Instance and one Item of another, in id order.
fn three_items(store: &ElzevirStore) -> [(ItemId, i64); 3] {
    let pairs: Vec<(ItemId, i64)> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT id, instance_id FROM items
                 WHERE instance_id = (SELECT instance_id FROM items GROUP BY instance_id
                                      HAVING count(*) >= 2 ORDER BY instance_id LIMIT 1)
                 ORDER BY id LIMIT 2",
            )?;
            let mut pairs: Vec<(ItemId, i64)> = statement
                .query_map([], |row| Ok((ItemId(row.get(0)?), row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            let other = c.query_row(
                "SELECT id, instance_id FROM items WHERE instance_id <> ?1 ORDER BY id LIMIT 1",
                [pairs.first().unwrap().1],
                |row| Ok((ItemId(row.get(0)?), row.get(1)?)),
            )?;
            pairs.push(other);
            Ok::<_, rusqlite::Error>(pairs)
        })
        .unwrap();
    pairs.try_into().unwrap()
}

/// A value for each text, price and day of an Item.
fn every_text_and_price(day: jiff::civil::Date) -> Vec<ListSet> {
    vec![
        ListSet::CallNumber(Some(" 869.3 S586 ".to_owned())),
        ListSet::CopyNumber(Some("ex. 2".to_owned())),
        ListSet::InventoryNumber(Some("T-0042".to_owned())),
        ListSet::Price(Some(Money(1250))),
        ListSet::ReplacementPrice(Some(Money(4990))),
        ListSet::AcquiredOn(Some(day)),
        ListSet::CameFrom(Some("Livraria Fictícia".to_owned())),
        ListSet::ReplacementPriceOn(Some(day)),
    ]
}

#[test]
fn each_item_of_the_list_changes_and_each_instance_moves_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let [(first, shared), (second, _), (third, other)] = three_items(&store);
    let version = |instance: i64| {
        count(
            &store,
            &format!("SELECT row_version FROM instances WHERE id = {instance}"),
        )
    };
    let (shared_before, other_before) = (version(shared), version(other));
    let reindexed = count(
        &store,
        "SELECT count(*) FROM effect_outbox WHERE kind = 'catalog.reindex_instance'",
    );
    let day = jiff::civil::date(2026, 3, 9);
    let set = every_text_and_price(day);
    let outcomes = changed(&store, &[third, first, second], set.clone());
    assert_eq!(
        outcomes.iter().map(|o| o.item).collect::<Vec<_>>(),
        [third, first, second],
        "the list's order"
    );
    for outcome in &outcomes {
        let ItemResult::Changed { columns, .. } = &outcome.result else {
            panic!("not changed: {outcome:?}");
        };
        assert!(columns.contains(&ListColumn::AcquiredOn));
        assert!(!outcome.label.is_empty());
    }
    assert_eq!(outcomes[0].instance.map(|i| i.0), Some(other));
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM items WHERE id IN ({}, {}, {})
                 AND call_number = '869.3 S586' AND copy_number = 'ex. 2'
                 AND inventory_number = 'T-0042' AND price_cents = 1250
                 AND replacement_price_cents = 4990 AND acquired_on = '2026-03-09'
                 AND came_from = 'Livraria Fictícia' AND replacement_price_on = '2026-03-09'",
                first.0, second.0, third.0
            )
        ),
        3
    );
    // Two Items of one Instance move its version once (item 11).
    assert_eq!(version(shared), shared_before + 1);
    assert_eq!(version(other), other_before + 1);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM effect_outbox WHERE kind = 'catalog.reindex_instance'"
        ),
        reindexed + 2
    );
    // The audit names the command and both Instances (item 12).
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE a.kind = 'catalog.change_item_list' AND e.entity_kind = 3"
        ),
        2
    );
    // The same change again finds every value in place (edge case 6).
    let again = changed(&store, &[first, second, third], set);
    assert!(again.iter().all(|o| o.result == ItemResult::Unchanged));
    assert_eq!(version(shared), shared_before + 1);
    // "Clear" empties a field; a blank text clears it too.
    let cleared = changed(
        &store,
        &[first],
        vec![
            ListSet::CallNumber(None),
            ListSet::CopyNumber(Some("   ".to_owned())),
            ListSet::Price(None),
            ListSet::AcquiredOn(None),
            ListSet::CameFrom(None),
        ],
    );
    assert_eq!(
        cleared[0].result,
        ItemResult::Changed {
            columns: vec![
                ListColumn::CallNumber,
                ListColumn::CopyNumber,
                ListColumn::Price,
                ListColumn::AcquiredOn,
                ListColumn::CameFrom
            ],
            circulation: ItemStatusChanged::default(),
            returned: false,
        }
    );
    let row = format!(
        "SELECT coalesce(call_number, copy_number, price_cents, acquired_on) FROM items
         WHERE id = {}",
        first.0
    );
    assert_eq!(text(&store, &row), None);
}

#[test]
fn a_refused_item_is_reported_and_the_others_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let (branch, place) = branch_with_place(&store);
    let [(first, _), (second, _), (third, _)] = three_items(&store);
    // The first Item already belongs to the new branch, so its shelving place fits.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE items SET home_branch = ?1 WHERE id = ?2",
            [branch.0, first.0],
        )
        .unwrap();
    let versions = count(
        &store,
        &format!(
            "SELECT sum(row_version) FROM items WHERE id IN ({}, {})",
            second.0, third.0
        ),
    );
    // An Item deleted after the report (item 10).
    let gone = ItemId(9_999_999);
    let outcomes = changed(
        &store,
        &[first, second, gone, third],
        vec![ListSet::Location(Some(place))],
    );
    assert_eq!(
        outcomes[0].result,
        ItemResult::Changed {
            columns: vec![ListColumn::Location],
            circulation: ItemStatusChanged::default(),
            returned: false,
        }
    );
    let not_in_branch = ItemResult::Refused {
        problems: vec![(ItemColumn::Location, RowProblem::NotInBranch)],
    };
    assert_eq!(outcomes[1].result, not_in_branch);
    assert_eq!(outcomes[2].result, ItemResult::Gone);
    assert_eq!(outcomes[2].instance, None);
    assert_eq!(outcomes[3].result, not_in_branch);
    assert_eq!(
        count(
            &store,
            &format!("SELECT sublocation_id FROM items WHERE id = {}", first.0)
        ),
        place.0
    );
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT sum(row_version) FROM items WHERE id IN ({}, {})",
                second.0, third.0
            ),
        ),
        versions
    );
    // An unknown branch refuses the Item with its field (edge case 5's rule).
    let unknown = changed(
        &store,
        &[first],
        vec![ListSet::HoldingBranch(BranchId(9_999))],
    );
    assert_eq!(
        unknown[0].result,
        ItemResult::Refused {
            problems: vec![(ItemColumn::HoldingBranch, RowProblem::UnknownBranch)]
        }
    );
}

#[test]
fn a_change_that_breaks_its_rules_is_refused_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let [(first, _), ..] = three_items(&store);
    let before = count(&store, "SELECT sum(row_version) FROM items");
    // Built by hand, as a request from elsewhere could be: the store checks it again.
    let refused = |change: ItemListChange| match run(
        &store,
        CatalogCommand::ChangeItemList(Box::new(change)),
    ) {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ItemList(r)))) => r,
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(
        refused(ItemListChange {
            desk: None,
            items: vec![first],
            set: Vec::new(),
            loans: ListLoans::Kept,
            at: None,
        }),
        ListRefusal::NothingToChange
    );
    assert_eq!(
        refused(ItemListChange {
            desk: None,
            items: vec![first],
            set: vec![ListSet::Price(None), ListSet::Price(Some(Money(1)))],
            loans: ListLoans::Kept,
            at: None,
        }),
        ListRefusal::FieldTwice(ListColumn::Price)
    );
    assert_eq!(
        refused(ItemListChange {
            desk: None,
            items: (1..=1_001).map(ItemId).collect(),
            set: vec![ListSet::Price(None)],
            loans: ListLoans::Kept,
            at: None,
        }),
        ListRefusal::TooMany {
            count: 1_001,
            max: 1_000
        }
    );
    // A status with no moment comes only from a command made by hand.
    assert_eq!(
        refused(ItemListChange {
            desk: None,
            items: vec![first],
            set: vec![ListSet::Lost(1)],
            loans: ListLoans::Kept,
            at: None,
        }),
        ListRefusal::BadNumber(ListColumn::Lost)
    );
    // So does marking loans returned with no moment.
    assert_eq!(
        refused(ItemListChange {
            desk: None,
            items: vec![first],
            set: Vec::new(),
            loans: ListLoans::MarkedReturned,
            at: None,
        }),
        ListRefusal::NoMoment
    );
    assert_eq!(count(&store, "SELECT sum(row_version) FROM items"), before);
}

#[test]
fn a_list_finds_its_items_by_barcode_in_any_case_or_by_number() {
    use elzevir_app::item_list::{ItemList, ListKind, ListLine};
    use elzevir_app::items::ItemGridSource;
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let [(first, _), (second, _), _] = three_items(&store);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE items SET barcode = 'ABC001' WHERE id = ?1",
        [first.0],
    )
    .unwrap();
    db.execute(
        "UPDATE items SET barcode = 'abc002' WHERE id = ?1",
        [second.0],
    )
    .unwrap();
    // Edge cases 1 and 2.
    let list = ItemList::read(ListKind::Barcodes, "abc001 ABC002 abc002 NOPE abc001").unwrap();
    let lines = store.listed_items(&list).unwrap();
    let found = |line: &ListLine| match line {
        ListLine::Found { item, .. } => Some(item.item),
        ListLine::NotFound(_) => None,
    };
    assert_eq!(
        lines.iter().map(found).collect::<Vec<_>>(),
        [Some(first), Some(second), Some(second), None]
    );
    let ListLine::Found { entry, item } = &lines[0] else {
        panic!("found");
    };
    assert_eq!(entry, "abc001");
    assert_eq!(item.barcode.as_deref(), Some("ABC001"));
    assert!(!item.title.is_empty());
    assert_eq!(lines[3], ListLine::NotFound("NOPE".to_owned()));
    let numbers = format!("{}\n9999999\nx\n", first.0);
    let list = ItemList::read(ListKind::ItemNumbers, &numbers).unwrap();
    let lines = store.listed_items(&list).unwrap();
    assert_eq!(
        lines.iter().map(found).collect::<Vec<_>>(),
        [Some(first), None, None]
    );
}

#[test]
fn the_free_barcodes_of_several_copies_pass_over_the_taken_ones() {
    use elzevir_app::item_copies::{CopiesFormat, CopiesRefusal, FreeBarcodesError, free_barcodes};
    use elzevir_domain::barcode::{AutoBarcode, BarcodeRunRefusal};
    let incremental = || CopiesFormat {
        format: AutoBarcode::Incremental,
        today: jiff::civil::date(2026, 12, 14),
        prefix: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let [(first, _), (second, _), (third, _)] = three_items(&store);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    for (item, barcode) in [(first, "ABC0101"), (second, "abc0103"), (third, "AB_0100")] {
        db.execute(
            "UPDATE items SET barcode = ?2 WHERE id = ?1",
            rusqlite::params![item.0, barcode],
        )
        .unwrap();
    }
    // Docs/specs/catalog/item-batches.md, edge case 13: a barcode taken in another case is
    // taken too, and `_` in the head is no wildcard (`AB_0100` does not take `ABC0100`).
    let run = free_barcodes(&store, "ABC0099", 4, &incremental()).unwrap();
    assert_eq!(run.barcodes, ["ABC0099", "ABC0100", "ABC0102", "ABC0104"]);
    assert_eq!(run.skipped, 2);
    let run = free_barcodes(&store, "AB_0100", 1, &incremental()).unwrap();
    assert_eq!(run.barcodes, ["AB_0101"]);
    assert_eq!(run.skipped, 1);
    // Edge case 14.
    assert_eq!(
        free_barcodes(&store, "ABC", 2, &incremental()),
        Err(FreeBarcodesError::Refused(CopiesRefusal::Run(
            BarcodeRunRefusal::NoNumber
        )))
    );
}

/// An account of the staff interface with `permissions`.
fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> i64 {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: "synthetic-hash".to_owned(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id.0
}

/// The library's choice of the fields a limited account changes, joined by commas.
fn choose_fields(store: &ElzevirStore, names: &str) {
    let choice = ChoiceKey::LimitedItemFields;
    let row_version = store.rows().unwrap().version(choice);
    store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::OptionSet(OptionSet::from_text(names).unwrap()),
                row_version,
                reason: None,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn an_account_with_some_fields_changes_those_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let [(first, _), (second, _), _] = three_items(&store);
    let [limited, desk, cataloguer, nobody] = [
        ("estagio", vec![Permission::ChangeItemFields]),
        (
            "balcao",
            vec![
                Permission::ChangeItemFields,
                Permission::CirculationBackOffice,
            ],
        ),
        ("catalogo", vec![Permission::Cataloguing]),
        ("consulta", vec![]),
    ]
    .map(|(login, permissions)| account(&store, login, &permissions));
    let change = |actor: i64, set: Vec<ListSet>| {
        let change = ItemListChange::new(vec![first, second], set, now()).unwrap();
        let command = CatalogCommand::ChangeItemList(Box::new(change));
        store
            .submit_as(actor, WriteCommand::Catalog(command))
            .unwrap()
            .wait()
    };
    let note = |text: &str| ListSet::CallNumber(Some(text.to_owned()));
    let place = ListSet::CopyNumber(Some("7".to_owned()));
    let not_for_account = |column| {
        CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ItemList(
            ListRefusal::NotForAccount(column),
        )))
    };

    // Nothing chosen: every field, as in Koha.
    change(limited, vec![note("A 1"), place.clone()]).unwrap();

    choose_fields(&store, "copy_number,lost");
    change(limited, vec![ListSet::CopyNumber(None)]).unwrap();
    // One field too many refuses the whole change.
    let refused = change(limited, vec![place.clone(), note("B 2")]).unwrap_err();
    assert_eq!(refused, not_for_account(ListColumn::CallNumber));
    let kept = "SELECT count(*) FROM items WHERE call_number = 'A 1' AND copy_number IS NULL";
    assert_eq!(count(&store, kept), 2);
    // A status also needs the back office of circulation, chosen or not.
    let status = change(limited, vec![ListSet::Lost(1)]).unwrap_err();
    assert!(
        matches!(
            status,
            CommandFailed::Rejected(WriteRefusal::NotPermitted(_))
        ),
        "{status:?}"
    );
    change(desk, vec![ListSet::Lost(1)]).unwrap();
    assert_eq!(
        change(desk, vec![ListSet::Damaged(1)]).unwrap_err(),
        not_for_account(ListColumn::Damaged)
    );
    // Who catalogs is not limited, and who has neither permission changes nothing.
    change(cataloguer, vec![note("B 2")]).unwrap();
    assert!(matches!(
        change(nobody, vec![place]).unwrap_err(),
        CommandFailed::Rejected(WriteRefusal::NotPermitted(_))
    ));
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM items WHERE call_number = 'B 2'"
        ),
        2
    );
}
