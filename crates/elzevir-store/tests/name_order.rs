// SPDX-License-Identifier: GPL-3.0-or-later
//! Names in order and names repeated, without regard to accents and letter case
//! (docs/specs/interface/names.md), with fictional names.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronQuery, PatronRefusal,
    ReadingHistory,
};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList, RegistryRefusal};
use elzevir_app::self_service::{StationCommand, StationEntry, StationRefusal};
use elzevir_app::staff::StaffId;
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

/// As they are typed, and as somebody looks for them.
const TYPED: [&str; 8] = [
    "Zanetti", "Óliver", "da Costa", "Élcio", "Ávila", "Moura", "Barros", "Alves",
];
const READ: [&str; 8] = [
    "Alves", "Ávila", "Barros", "da Costa", "Élcio", "Moura", "Óliver", "Zanetti",
];

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

type Answer = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn registry(store: &ElzevirStore, change: RegistryChange) -> Answer {
    let command = CatalogCommand::ChangeRegistry(change);
    store.submit(WriteCommand::Catalog(command)).unwrap().wait()
}

fn create(store: &ElzevirStore, list: RegistryList, name: &str) -> RegistryEntry {
    let name = name.to_owned();
    match registry(store, RegistryChange::Create { list, name }) {
        Ok(WriteOutput::Catalog(CatalogOutput::RegistryChanged(Some(entry)))) => entry,
        other => panic!("{other:?}"),
    }
}

fn category(store: &ElzevirStore, change: CategoryChange) -> Answer {
    let command = PatronCommand::ChangeCategory(change);
    store.submit(WriteCommand::Patrons(command)).unwrap().wait()
}

fn new_category(store: &ElzevirStore, name: &str) -> Answer {
    category(
        store,
        CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        },
    )
}

/// Turns the self-service stations on, which come off, with an account that keeps them.
fn open_stations(store: &ElzevirStore, dir: &tempfile::TempDir) {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'chefe', '');
             INSERT INTO staff_permissions (staff_id, permission)
             VALUES (1, 'staff_interface'), (1, 'self_check_terminals');",
        )
        .unwrap();
    let states = store.modules().unwrap();
    let state = states
        .iter()
        .find(|state| state.module == Module::SelfService)
        .unwrap();
    let command = ModuleCommand::Switch {
        module: Module::SelfService,
        on: true,
        row_version: state.row_version,
    };
    store.change_module(StaffId(0), command).unwrap();
}

fn station(store: &ElzevirStore, branch: BranchId, name: &str) -> Answer {
    let entry = StationEntry {
        name: name.to_owned(),
        ..StationEntry::new(branch)
    };
    let command = WriteCommand::SelfService(StationCommand::Add(entry));
    store.submit_as(1, command).unwrap().wait()
}

fn patron(store: &ElzevirStore, surname: &str, branch: BranchId, category: PatronCategoryId) {
    let fields = PatronFields {
        cardnumber: format!("C-{surname}"),
        surname: surname.to_owned(),
        first_name: Some("Teste".to_owned()),
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch,
        category,
        enrolled: date(2026, 1, 31),
        expires: Some(date(2027, 1, 31)),
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    let command = PatronCommand::Add(Box::new(fields));
    store
        .submit(WriteCommand::Patrons(command))
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn the_lists_and_the_boxes_to_choose_from_have_one_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for name in TYPED {
        create(&store, RegistryList::Branches, name);
        create(&store, RegistryList::Policies, name);
        new_category(&store, name).unwrap();
    }
    let codes = store.codes().unwrap();
    let branch = codes.branches.first().unwrap().id;
    for name in TYPED {
        create(&store, RegistryList::Sublocations(branch), name);
        create(&store, RegistryList::Collections(branch), name);
    }
    let codes = store.codes().unwrap();
    let names: Vec<_> = codes.branches.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, READ);
    let names: Vec<_> = codes.policies.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, READ);
    let places = codes.locations.iter();
    assert_eq!(
        places.map(|one| one.name.as_str()).collect::<Vec<_>>(),
        READ
    );
    let collections = codes.collections.iter();
    assert_eq!(
        collections.map(|one| one.name.as_str()).collect::<Vec<_>>(),
        READ
    );
    let categories = PatronDesk::categories(&store).unwrap();
    assert_eq!(
        categories.iter().map(|one| &one.name).collect::<Vec<_>>(),
        READ
    );

    let category = categories.first().unwrap().id;
    for surname in TYPED {
        patron(&store, surname, branch, category);
    }
    // By the start of a word, and by what is inside one.
    for typed in ["teste", "est"] {
        let query = PatronQuery::parse(typed).unwrap();
        let found = store.search(StaffId(1), &query).unwrap();
        let surnames: Vec<_> = found.iter().map(|one| one.surname.as_str()).collect();
        assert_eq!(surnames, READ, "{typed}");
    }
}

fn is_taken(answer: &Answer) -> bool {
    match answer {
        Ok(_) => false,
        Err(CommandFailed::Rejected(
            WriteRefusal::Catalog(CatalogRefusal::Registry(RegistryRefusal::NameTaken))
            | WriteRefusal::Patrons(PatronRefusal::CategoryNameTaken),
        )) => true,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_name_is_not_repeated_with_other_accents_or_case() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let RegistryEntry::Branch(branch) = create(&store, RegistryList::Branches, "São José") else {
        panic!("a branch");
    };
    for list in [
        RegistryList::Policies,
        RegistryList::Sublocations(branch),
        RegistryList::Collections(branch),
    ] {
        create(&store, list, "São José");
    }
    new_category(&store, "São José").unwrap();
    open_stations(&store, &dir);
    station(&store, branch, "São José").unwrap();
    for name in ["SÃO JOSÉ", "Sao Jose", " são josé "] {
        for list in [
            RegistryList::Branches,
            RegistryList::Policies,
            RegistryList::Sublocations(branch),
            RegistryList::Collections(branch),
        ] {
            let name = name.to_owned();
            let answer = registry(&store, RegistryChange::Create { list, name });
            assert!(is_taken(&answer), "{list:?}");
        }
        assert!(is_taken(&new_category(&store, name)), "{name}");
        let named = station(&store, branch, name);
        assert!(
            matches!(
                named,
                Err(CommandFailed::Rejected(WriteRefusal::SelfService(
                    StationRefusal::NameTaken(_)
                )))
            ),
            "{name}"
        );
    }
    // The name of the entry itself gets its accents and its case right.
    let name = "Sao José".to_owned();
    let entry = RegistryEntry::Branch(branch);
    assert!(!is_taken(&registry(
        &store,
        RegistryChange::Rename { entry, name }
    )));
}

/// Two branches that were there, alike, before such names were refused.
#[test]
fn a_register_with_two_names_alike_keeps_both() {
    let dir = tempfile::tempdir().unwrap();
    drop(open(&dir));
    let path = dir.path().join("elzevir.db");
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch("INSERT INTO branches (name) VALUES ('Público'), ('publico'), ('Anexo');")
        .unwrap();
    let store = open(&dir);
    let branches = store.codes().unwrap().branches;
    let names: Vec<_> = branches.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Anexo", "Público", "publico"]);
    let rename = |from: &str, to: &str| {
        let id = branches.iter().find(|one| one.name == from).unwrap().id;
        let (entry, name) = (RegistryEntry::Branch(id), to.to_owned());
        is_taken(&registry(&store, RegistryChange::Rename { entry, name }))
    };
    assert!(!rename("Público", "Público"), "saved as it was");
    assert!(rename("Público", "publico"), "the very name of the other");
    assert!(rename("Anexo", "PÚBLICO"), "a third one");
    assert!(!rename("publico", "Público Leste"), "told apart");
}
