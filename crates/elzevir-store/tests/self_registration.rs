// SPDX-License-Identifier: GPL-3.0-or-later
//! A person enrolling themselves from the OPAC through the real store
//! (docs/specs/opac/patron-account.md, items 35 to 40).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, PatronRefusal, ReadingHistory,
};
use elzevir_app::self_registration::{SelfRegistration, SelfRegistrations};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    waiting: PatronCategoryId,
}

fn category(store: &ElzevirStore, name: &str) -> PatronCategoryId {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(1),
        })),
    ) else {
        panic!("no category");
    };
    category
}

/// Two branches, a waiting category and Ana, card `000123`, born on 2 January 2000.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut branches = ["Central", "Bairro"].map(|name| {
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        branch
    });
    branches.sort_by_key(|branch| branch.0);
    let [branch, _] = branches;
    let adults = category(&store, "Adulto");
    let waiting = category(&store, "Cadastro pelo catálogo");
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Ávila".to_owned(),
            first_name: Some("Ana".to_owned()),
            cpf: None,
            date_of_birth: Some(date(2000, 1, 2)),
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category: adults,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    );
    Library {
        dir,
        store,
        branch,
        waiting,
    }
}

fn person(library: &Library, surname: &str, born: Option<Date>) -> SelfRegistration {
    SelfRegistration {
        surname: surname.to_owned(),
        first_name: "Ana".to_owned(),
        date_of_birth: born,
        email: Some("ana@example.org".to_owned()),
        phone: None,
        address: None,
        branch: library.branch,
        category: library.waiting,
        enrolled: date(2026, 12, 5),
        password_hash: "$argon2id$synthetic".to_owned(),
    }
}

fn row(library: &Library, cardnumber: &str) -> (i64, String, String, Option<String>) {
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT category_id, enrolled, expires, password_hash FROM patrons
             WHERE cardnumber = ?1",
            [cardnumber],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap()
}

#[test]
fn a_person_gets_the_next_card_number_in_the_waiting_category() {
    let library = library();
    let first = library
        .store
        .register(person(&library, "Souza", None))
        .unwrap()
        .unwrap();
    assert_eq!(first.cardnumber, "124");
    let (category, enrolled, expires, hash) = row(&library, "124");
    assert_eq!(category, library.waiting.0);
    assert_eq!(
        (enrolled.as_str(), expires.as_str()),
        ("2026-12-05", "2027-01-05")
    );
    assert_eq!(hash.as_deref(), Some("$argon2id$synthetic"));
    let second = library
        .store
        .register(person(&library, "Lima", None))
        .unwrap()
        .unwrap();
    assert_eq!(second.cardnumber, "125");
    let audit: Vec<String> = Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .prepare("SELECT command FROM audit_log WHERE kind = 'patrons.self_register'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(audit.len(), 2);
    assert!(
        audit
            .iter()
            .all(|line| !line.contains("Souza") && !line.contains("argon2"))
    );
}

#[test]
fn a_possible_duplicate_or_a_bad_field_saves_nothing() {
    let library = library();
    for born in [None, Some(date(2000, 1, 2))] {
        assert_eq!(
            library
                .store
                .register(person(&library, "ÁVILA", born))
                .unwrap(),
            Err(PatronRefusal::PossibleDuplicate)
        );
    }
    // Another date of birth is another person.
    let other = library
        .store
        .register(person(&library, "Ávila", Some(date(2001, 1, 2))))
        .unwrap();
    assert!(other.is_ok());
    let mut late = person(&library, "Rocha", Some(date(2027, 1, 1)));
    assert!(matches!(
        library.store.register(late.clone()).unwrap(),
        Err(PatronRefusal::BadField(_))
    ));
    late.date_of_birth = None;
    late.category = PatronCategoryId(9999);
    assert_eq!(
        library.store.register(late).unwrap(),
        Err(PatronRefusal::UnknownCategory)
    );
    let count: i64 = Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn the_offer_names_the_category_and_the_branches() {
    let library = library();
    let offer = library
        .store
        .registration_offer("Cadastro pelo catálogo", &[])
        .unwrap();
    assert_eq!(offer.category, library.waiting);
    let names: Vec<&str> = offer
        .branches
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(names, ["Bairro", "Central"]);
    let one = library
        .store
        .registration_offer("Cadastro pelo catálogo", &["Central".to_owned()])
        .unwrap();
    assert_eq!(one.branches, vec![(library.branch, "Central".to_owned())]);
    assert!(library.store.registration_offer("Visitante", &[]).is_err());
    assert!(
        library
            .store
            .registration_offer("Adulto", &["Norte".to_owned()])
            .is_err()
    );
}
