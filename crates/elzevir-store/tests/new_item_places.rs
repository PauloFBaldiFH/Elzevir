// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the new Items of a branch start (docs/specs/catalog/items.md, items 44 to 47).
//! Koha's rule is `t/db_dependent/Koha/Items.t`, "location NOT passed to ->store" and its
//! pair with a location passed.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::items::{ItemFields, ItemGridSource, ItemRow, ItemsUpdate};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList, RegistryRefusal};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, SublocationId};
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
    let mut codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    // The export is of one branch; a second one, with no Items.
    codes.branches.insert("ZZ".to_owned());
    let branches = codes.branches.into_iter().map(|code| {
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            name: code.clone(),
            code,
        }])
    });
    let types = codes.item_types.into_iter().map(|code| {
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            name: code.clone(),
            code,
        }])
    });
    for command in branches.chain(types) {
        run(&store, command).unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store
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

fn change(
    store: &ElzevirStore,
    change: RegistryChange,
) -> Result<Option<RegistryEntry>, RegistryRefusal> {
    match run(store, CatalogCommand::ChangeRegistry(change)) {
        Ok(CatalogOutput::RegistryChanged(entry)) => Ok(entry),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Registry(refusal)))) => {
            Err(refusal)
        }
        other => panic!("unexpected answer {other:?}"),
    }
}

/// A shelving place of `branch` named `name`.
fn place(store: &ElzevirStore, branch: BranchId, name: &str) -> SublocationId {
    let list = RegistryList::Sublocations(branch);
    let name = name.to_owned();
    match change(store, RegistryChange::Create { list, name }) {
        Ok(Some(RegistryEntry::Sublocation(place))) => place,
        other => panic!("a shelving place, not {other:?}"),
    }
}

fn start_at(
    store: &ElzevirStore,
    branch: BranchId,
    place: Option<SublocationId>,
) -> Result<Option<RegistryEntry>, RegistryRefusal> {
    change(store, RegistryChange::NewItemPlace { branch, place })
}

fn chosen(store: &ElzevirStore) -> BTreeMap<BranchId, SublocationId> {
    store.codes().unwrap().new_item_places
}

/// An Instance and one of its Items.
fn first_item(store: &ElzevirStore) -> (InstanceId, ItemId, ItemFields) {
    let instance = InstanceId(1);
    let item = store.grid_items(instance).unwrap().remove(0);
    (instance, item.id, item.fields)
}

/// Saves `fields` as `item`, or as a new Item, and gives the location it was left with.
fn saved(
    store: &ElzevirStore,
    instance: InstanceId,
    item: Option<ItemId>,
    fields: ItemFields,
) -> Option<SublocationId> {
    let row_version = store.instance(instance).unwrap().unwrap().version;
    let update = ItemsUpdate {
        instance,
        row_version,
        rows: vec![ItemRow {
            id: item,
            fields,
            replacement_price: elzevir_app::items::ReplacementPrice::Kept,
        }],
        automatic: None,
    };
    let Ok(CatalogOutput::ItemsSaved { items, .. }) =
        run(store, CatalogCommand::SaveItems(Box::new(update)))
    else {
        panic!("a saved batch");
    };
    let grid = store.grid_items(instance).unwrap();
    let kept = grid.iter().find(|row| items == [row.id]).unwrap();
    kept.fields.location
}

fn without_place(fields: &ItemFields, home: BranchId) -> ItemFields {
    ItemFields {
        barcode: None,
        home_branch: home,
        location: None,
        collection: None,
        ..fields.clone()
    }
}

#[test]
fn a_new_item_without_a_location_starts_at_its_home_branch_s_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let (instance, item, fields) = first_item(&store);
    let home = fields.home_branch;
    let other = store
        .codes()
        .unwrap()
        .branches
        .into_iter()
        .map(|branch| branch.id)
        .find(|id| *id != home)
        .unwrap();
    let new = |home| without_place(&fields, home);
    // Nothing chosen: as typed, empty.
    assert_eq!(saved(&store, instance, None, new(home)), None);

    let processing = place(&store, home, "Em processamento");
    let shelf = place(&store, home, "Estante de teste");
    start_at(&store, home, Some(processing)).unwrap();
    assert_eq!(chosen(&store), BTreeMap::from([(home, processing)]));
    assert_eq!(saved(&store, instance, None, new(home)), Some(processing));
    // A location given wins, and another branch's Items are not touched by the choice.
    let given = ItemFields {
        location: Some(shelf),
        ..new(home)
    };
    assert_eq!(saved(&store, instance, None, given), Some(shelf));
    assert_eq!(saved(&store, instance, None, new(other)), None);
    // It decides only when the Item is made: an edit may leave one without a location.
    assert_eq!(saved(&store, instance, Some(item), new(home)), None);

    start_at(&store, home, Some(shelf)).unwrap();
    assert_eq!(saved(&store, instance, None, new(home)), Some(shelf));
    start_at(&store, home, None).unwrap();
    assert_eq!(chosen(&store), BTreeMap::new());
    assert_eq!(saved(&store, instance, None, new(home)), None);
}

#[test]
fn the_place_is_one_of_the_branch_s_own_and_stays_while_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let codes = store.codes().unwrap();
    let (home, other) = (codes.branches[0].id, codes.branches[1].id);
    let processing = place(&store, home, "Em processamento");
    for (branch, wrong) in [
        (other, processing),
        (home, SublocationId(9_999)),
        (BranchId(9_999), processing),
    ] {
        assert_eq!(
            start_at(&store, branch, Some(wrong)),
            Err(RegistryRefusal::Unknown)
        );
    }
    assert_eq!(chosen(&store), BTreeMap::new());

    start_at(&store, home, Some(processing)).unwrap();
    let delete = RegistryChange::Delete(RegistryEntry::Sublocation(processing));
    assert_eq!(change(&store, delete.clone()), Err(RegistryRefusal::InUse));
    start_at(&store, home, None).unwrap();
    change(&store, delete).unwrap();
}

#[test]
fn koha_s_one_code_gives_every_branch_its_own_place_and_an_import_keeps_what_it_says() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let code = "PROC".to_owned();
    change(&store, RegistryChange::KohaNewItemPlace { code }).unwrap();
    let first = chosen(&store);
    let codes = store.codes().unwrap();
    assert_eq!(first.len(), codes.branches.len());
    for (branch, place) in &first {
        let row = codes.locations.iter().find(|row| row.id == *place).unwrap();
        assert_eq!((row.branch, row.name.as_str()), (*branch, "PROC"));
    }
    // Once more, as a rehearsal repeated: the same places, none made twice.
    let code = "PROC".to_owned();
    change(&store, RegistryChange::KohaNewItemPlace { code }).unwrap();
    assert_eq!(chosen(&store), first);
    assert_eq!(store.codes().unwrap().locations, codes.locations);

    let policy = run(
        &store,
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            code: "LIVRO".to_owned(),
            name: "Livro".to_owned(),
        }]),
    );
    policy.unwrap();
    import_marc21(
        item_without_place().as_slice(),
        &store,
        &ImportOptions::default(),
    )
    .unwrap();
    let kept: Option<i64> = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT sublocation_id FROM items WHERE barcode = 'FICT-900'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(kept, None);
}

/// A record with one Item, of branch `ZZ`, whose `952` names no location.
fn item_without_place() -> Vec<u8> {
    let fields = [
        ("001", "ficticio-900\u{1e}"),
        ("245", "10\u{1f}aObra ficticia\u{1e}"),
        (
            "952",
            "  \u{1f}aZZ\u{1f}bZZ\u{1f}pFICT-900\u{1f}yLIVRO\u{1e}",
        ),
    ];
    let mut directory = String::new();
    let mut body = String::new();
    for (tag, data) in fields {
        directory = format!("{directory}{tag}{:04}{:05}", data.len(), body.len());
        body.push_str(data);
    }
    let base = 24 + directory.len() + 1;
    let total = base + body.len() + 1;
    format!("{total:05}nam a22{base:05} a 4500{directory}\u{1e}{body}\u{1d}").into_bytes()
}
