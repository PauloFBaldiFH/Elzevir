// SPDX-License-Identifier: GPL-3.0-or-later
//! The registries of branches, shelving places, collections and circulation policies
//! (docs/specs/catalog/complete-bibframe.md, items 23d and 23f).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::registries::{
    BranchContact, RegistryChange, RegistryEntry, RegistryList, RegistryRefusal,
};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

fn store(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn change(
    store: &ElzevirStore,
    change: RegistryChange,
) -> Result<Option<RegistryEntry>, RegistryRefusal> {
    match store
        .submit(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
            change,
        )))
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Catalog(CatalogOutput::RegistryChanged(entry))) => Ok(entry),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Registry(refusal)))) => {
            Err(refusal)
        }
        other => panic!("unexpected answer {other:?}"),
    }
}

fn create(list: RegistryList, name: &str) -> RegistryChange {
    RegistryChange::Create {
        list,
        name: name.to_owned(),
    }
}

#[test]
fn rows_are_created_renamed_and_deleted_with_unique_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let Some(RegistryEntry::Branch(central)) = change(
        &store,
        create(RegistryList::Branches, " Biblioteca Central "),
    )
    .unwrap() else {
        panic!("a branch");
    };
    let Some(RegistryEntry::Branch(east)) =
        change(&store, create(RegistryList::Branches, "Filial Leste")).unwrap()
    else {
        panic!("a branch");
    };
    assert_eq!(
        change(&store, create(RegistryList::Branches, "Biblioteca Central")),
        Err(RegistryRefusal::NameTaken)
    );
    // One name per branch: two branches may each have their "Infantil".
    let infantil = change(
        &store,
        create(RegistryList::Sublocations(central), "Infantil"),
    )
    .unwrap()
    .unwrap();
    change(&store, create(RegistryList::Sublocations(east), "Infantil")).unwrap();
    assert_eq!(
        change(
            &store,
            create(RegistryList::Sublocations(central), "Infantil")
        ),
        Err(RegistryRefusal::NameTaken)
    );
    change(
        &store,
        create(RegistryList::Sublocations(central), "Referência"),
    )
    .unwrap();
    assert_eq!(
        change(
            &store,
            RegistryChange::Rename {
                entry: infantil,
                name: "Referência".to_owned()
            }
        ),
        Err(RegistryRefusal::NameTaken)
    );
    change(
        &store,
        RegistryChange::Rename {
            entry: infantil,
            name: "Infantojuvenil".to_owned(),
        },
    )
    .unwrap();
    assert_eq!(
        change(
            &store,
            create(RegistryList::Sublocations(BranchId(99)), "X")
        ),
        Err(RegistryRefusal::Unknown)
    );
    let codes = store.codes().unwrap();
    assert_eq!(codes.branch(central), "Biblioteca Central");
    assert!(
        codes
            .locations
            .iter()
            .any(|place| place.branch == central && place.name == "Infantojuvenil")
    );
    // A branch with shelving places is in use; emptied, it goes.
    assert_eq!(
        change(&store, RegistryChange::Delete(RegistryEntry::Branch(east))),
        Err(RegistryRefusal::InUse)
    );
    let east_place = codes
        .locations
        .iter()
        .find(|place| place.branch == east)
        .unwrap()
        .id;
    change(
        &store,
        RegistryChange::Delete(RegistryEntry::Sublocation(east_place)),
    )
    .unwrap();
    change(&store, RegistryChange::Delete(RegistryEntry::Branch(east))).unwrap();
    assert_eq!(store.codes().unwrap().branches.len(), 1);
}

#[test]
fn a_branch_keeps_its_contact_data() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let Some(RegistryEntry::Branch(central)) =
        change(&store, create(RegistryList::Branches, "Biblioteca Central")).unwrap()
    else {
        panic!("a branch");
    };
    change(
        &store,
        RegistryChange::Contact {
            branch: central,
            contact: BranchContact {
                address: Some("Rua A, 1".to_owned()),
                ..BranchContact::default()
            },
            read: None,
        },
    )
    .unwrap();

    let codes = store.codes().unwrap();
    assert_eq!(
        codes.contacts,
        [(
            central,
            BranchContact {
                address: Some("Rua A, 1".to_owned()),
                ..BranchContact::default()
            }
        )]
    );
}

#[test]
fn what_items_use_stays_and_its_edge_code_goes_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let codes =
        elzevir_app::export::item_codes(STAFF_EXPORT, elzevir_marc::Limits::default()).unwrap();
    let named = |table, code: String| elzevir_app::codes::NamedCode {
        table,
        name: code.clone(),
        code,
    };
    let new: Vec<_> = codes
        .branches
        .into_iter()
        .map(|code| named(elzevir_app::codes::CodeTable::Branch, code))
        .chain(
            codes
                .item_types
                .into_iter()
                .map(|code| named(elzevir_app::codes::CodeTable::ItemType, code)),
        )
        .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(new)))
        .unwrap()
        .wait()
        .unwrap();
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let codes = store.codes().unwrap();
    let used = codes.policies[0].id;
    assert_eq!(
        change(&store, RegistryChange::Delete(RegistryEntry::Policy(used))),
        Err(RegistryRefusal::InUse)
    );
    let Some(RegistryEntry::Policy(spare)) =
        change(&store, create(RegistryList::Policies, "Sem uso")).unwrap()
    else {
        panic!("a policy");
    };
    change(&store, RegistryChange::Delete(RegistryEntry::Policy(spare))).unwrap();
    let place = codes.locations[0].id;
    assert_eq!(
        change(
            &store,
            RegistryChange::Delete(RegistryEntry::Sublocation(place))
        ),
        Err(RegistryRefusal::InUse)
    );
    // A policy named from a Koha code no Item uses: deleting it drops the code too.
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            named(elzevir_app::codes::CodeTable::ItemType, "UNUSED".to_owned()),
        ])))
        .unwrap()
        .wait()
        .unwrap();
    let codes = store.codes().unwrap();
    let unused = codes
        .policies
        .iter()
        .find(|policy| policy.name == "UNUSED")
        .unwrap()
        .id;
    change(
        &store,
        RegistryChange::Delete(RegistryEntry::Policy(unused)),
    )
    .unwrap();
    assert!(
        !store
            .codes()
            .unwrap()
            .edge
            .iter()
            .any(|entry| entry.code == "UNUSED")
    );
}

/// Every table and column that names a row of `parent` and would be left naming nothing.
fn that_name(connection: &rusqlite::Connection, parent: &str) -> Vec<(String, String)> {
    let mut statement = connection
        .prepare(
            r#"SELECT m.name, f."from"
               FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f
               WHERE m.type = 'table' AND f."table" = ?1 AND f.on_delete = 'NO ACTION'
               ORDER BY 1, 2"#,
        )
        .unwrap();
    statement
        .query_map([parent], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Writes a row of `table` that names `id` in `column`, with any value in the other columns
/// that need one.
fn name_it(connection: &rusqlite::Connection, table: &str, column: &str, id: i64) {
    let mut statement = connection
        .prepare(
            r#"SELECT name, type FROM pragma_table_info(?1)
               WHERE name = ?2 OR pk > 0 OR ("notnull" = 1 AND dflt_value IS NULL)"#,
        )
        .unwrap();
    let columns: Vec<(String, String)> = statement
        .query_map([table, column], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let names: Vec<_> = columns.iter().map(|(name, _)| name.as_str()).collect();
    let values: Vec<_> = columns
        .iter()
        .map(|(name, kind)| match kind.as_str() {
            _ if name == column => id.to_string(),
            "TEXT" => "'x'".to_owned(),
            "BLOB" => "x'00'".to_owned(),
            _ => "9001".to_owned(),
        })
        .collect();
    let insert = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        names.join(", "),
        values.join(", ")
    );
    connection
        .execute(&insert, [])
        .unwrap_or_else(|error| panic!("{insert}: {error}"));
}

/// B9 of the code audit: what the count of uses left out made the screen answer that the system
/// was busy. Every table that names a row answers "in use", also the ones created after this
/// test.
#[test]
fn what_any_record_names_is_in_use_and_never_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let central = branch(&store, "Biblioteca Central");
    let made = |list| change(&store, create(list, "Infantil")).unwrap().unwrap();
    let aside = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    aside
        .execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    aside
        .set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
            false,
        )
        .unwrap();
    let mut seen = 0;
    for (parent, entry, id) in [
        ("sublocations", made(RegistryList::Sublocations(central))),
        ("collections", made(RegistryList::Collections(central))),
        ("circulation_policies", made(RegistryList::Policies)),
        ("branches", made(RegistryList::Branches)),
    ]
    .map(|(parent, entry)| {
        let id = match entry {
            RegistryEntry::Branch(id) => id.0,
            RegistryEntry::Sublocation(id) => id.0,
            RegistryEntry::Collection(id) => id.0,
            RegistryEntry::Policy(id) => id.0,
        };
        (parent, entry, id)
    }) {
        let mut naming = that_name(&aside, parent);
        if parent == "branches" {
            // These two keep the branch by its number, with no foreign key.
            naming.extend(
                ["account_lines", "patron_discharges"]
                    .map(|table| (table.to_owned(), "branch_id".to_owned())),
            );
        }
        for (table, column) in naming {
            name_it(&aside, &table, &column, id);
            assert_eq!(
                change(&store, RegistryChange::Delete(entry)),
                Err(RegistryRefusal::InUse),
                "{table}.{column}"
            );
            aside
                .execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [id])
                .unwrap();
            seen += 1;
        }
        change(&store, RegistryChange::Delete(entry))
            .unwrap_or_else(|refusal| panic!("nothing names it in {parent}: {refusal:?}"));
    }
    assert!(seen > 50, "{seen} columns name a registry");
}

fn branch(store: &ElzevirStore, name: &str) -> BranchId {
    let Some(RegistryEntry::Branch(branch)) =
        change(store, create(RegistryList::Branches, name)).unwrap()
    else {
        panic!("a branch");
    };
    branch
}

fn set_prefix(
    store: &ElzevirStore,
    branch: BranchId,
    prefix: &str,
) -> Result<Option<RegistryEntry>, RegistryRefusal> {
    change(
        store,
        RegistryChange::BarcodePrefix {
            branch,
            prefix: Some(prefix.to_owned()),
        },
    )
}

fn prefixes(store: &ElzevirStore) -> Vec<(BranchId, String)> {
    store
        .codes()
        .unwrap()
        .barcode_prefixes
        .into_iter()
        .map(|(branch, prefix)| (branch, prefix.as_str().to_owned()))
        .collect()
}

#[test]
fn a_branch_barcode_prefix_is_unique_case_ignored_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let north = branch(&store, "Biblioteca Norte");
    let central = branch(&store, "Biblioteca Central");
    set_prefix(&store, central, " CENTRO ").unwrap();
    assert_eq!(
        set_prefix(&store, north, "centro"),
        Err(RegistryRefusal::PrefixTaken)
    );
    assert_eq!(
        set_prefix(&store, north, "NOR-TE"),
        Err(RegistryRefusal::BadPrefix)
    );
    assert_eq!(
        set_prefix(&store, BranchId(999), "LESTE"),
        Err(RegistryRefusal::Unknown)
    );
    set_prefix(&store, north, "NORTE").unwrap();
    // Branch name order, whatever order the prefixes came in.
    assert_eq!(
        prefixes(&store),
        [(central, "CENTRO".to_owned()), (north, "NORTE".to_owned())]
    );
    // A branch may change its own prefix, to the same one in another case too.
    set_prefix(&store, north, "Norte").unwrap();
    change(
        &store,
        RegistryChange::BarcodePrefix {
            branch: central,
            prefix: Some("  ".to_owned()),
        },
    )
    .unwrap();
    assert_eq!(prefixes(&store), [(north, "Norte".to_owned())]);
    // The freed prefix can go to another branch, and a deleted branch frees its own.
    set_prefix(&store, north, "CENTRO").unwrap();
    change(&store, RegistryChange::Delete(RegistryEntry::Branch(north))).unwrap();
    assert_eq!(prefixes(&store), []);
    set_prefix(&store, central, "centro").unwrap();
    assert_eq!(prefixes(&store), [(central, "centro".to_owned())]);
}

#[test]
fn a_koha_branch_code_becomes_the_prefix_when_it_fits_and_is_free() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let typed = branch(&store, "Anexo");
    set_prefix(&store, typed, "FFL").unwrap();
    let named = |code: &str, name: &str| elzevir_app::codes::NamedCode {
        table: elzevir_app::codes::CodeTable::Branch,
        code: code.to_owned(),
        name: name.to_owned(),
    };
    let name_codes = |codes: Vec<elzevir_app::codes::NamedCode>| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(codes)))
            .unwrap()
            .wait()
            .unwrap();
    };
    name_codes(vec![
        named("CPL", "Centerville"),
        named("cpl", "Centerville Annex"),
        named("FFL", "Fairfield"),
        named("MAIN-1", "Main"),
        named("ABCDEFGHIJK", "Long"),
    ]);
    let id = |name: &str| {
        store
            .codes()
            .unwrap()
            .branches
            .iter()
            .find(|branch| branch.name == name)
            .unwrap()
            .id
    };
    // `cpl` differs from `CPL` only in case and `FFL` is the typed prefix of another
    // branch; a dash or eleven characters are no prefix.
    assert_eq!(
        prefixes(&store),
        [
            (typed, "FFL".to_owned()),
            (id("Centerville"), "CPL".to_owned())
        ]
    );
    // The library's own prefix stays when the switch runs again.
    set_prefix(&store, id("Centerville"), "CENTRO").unwrap();
    name_codes(vec![named("CPL", "Centerville Library")]);
    assert_eq!(
        prefixes(&store),
        [
            (typed, "FFL".to_owned()),
            (id("Centerville Library"), "CENTRO".to_owned())
        ]
    );
}

#[test]
fn migration_181_gives_koha_branches_their_code_as_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let named = |code: &str| elzevir_app::codes::NamedCode {
        table: elzevir_app::codes::CodeTable::Branch,
        code: code.to_owned(),
        name: format!("Branch {code}"),
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            named("MPL"),
            named("mpl"),
            named("MAIN LIB"),
        ])))
        .unwrap()
        .wait()
        .unwrap();
    let local = branch(&store, "Local");
    drop(store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "DROP TRIGGER koha_active_hold_ended;
             DROP TABLE branch_barcode_prefixes; PRAGMA user_version = 180;",
        )
        .unwrap();
    drop(connection);
    let store = self::store(&dir);
    let prefixed = prefixes(&store);
    assert_eq!(prefixed.len(), 1, "{prefixed:?}");
    assert_eq!(prefixed[0].1, "MPL");
    assert!(prefixed.iter().all(|(branch, _)| *branch != local));
}
