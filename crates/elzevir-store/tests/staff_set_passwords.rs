// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose OPAC password the staff set, through the real store
//! (docs/specs/opac/patron-account.md, items 84 to 90; evolution item W2-26).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::own_password::OwnPasswords;
use elzevir_app::password_recovery::{
    PasswordRecoveries, RecoveryCommand, RecoveryOutput, key_hash,
};
use elzevir_app::patron_account::{PatronAccounts, log_in};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::hash_password;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use rusqlite::Connection;

const STAFF: i64 = 7;
/// The hash Koha 26.05 gave on the oracle for "Senha fictícia 1", a fictitious password.
const KOHA: &str = "$2a$08$KBCwKxOzLha2MUDgW0PjXeL8PLapJrHH7Qyn8x/oWtvIYu16Gx/s2";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

impl Library {
    /// Ana, a fictitious patron with card 100 and no password.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: "100".to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                second_email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        Self { dir, store, ana }
    }

    /// The staff set the password, or take it away.
    fn staff_sets(&self, password: Option<&str>) {
        self.store
            .submit_as(
                STAFF,
                WriteCommand::Patrons(PatronCommand::SetPassword {
                    patron: self.ana,
                    password_hash: password.map(|typed| hash_password(typed).unwrap()),
                }),
            )
            .unwrap()
            .wait()
            .unwrap();
    }

    fn sql(&self, sql: &str) {
        Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    /// Whether the library asks for another password, with the choice on or off.
    fn asks(&self, on: bool) -> bool {
        self.sql(&format!(
            "UPDATE circulation_settings SET change_staff_password = {}",
            i32::from(on)
        ));
        let own = self.store.own_password(self.ana).unwrap().unwrap();
        own.must_change
    }

    fn preview(&self) -> Option<Impact> {
        let now = date(2026, 12, 22)
            .at(10, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap();
        self.store
            .impact(
                ChoiceKey::ChangeStaffPassword,
                ChoiceValue::Boolean(true),
                &now,
            )
            .unwrap()
    }
}

/// Items 84 and 89: only the staff's password has the mark, and only the choice asks.
#[test]
fn only_a_password_the_staff_set_has_to_be_changed() {
    let library = Library::new();
    assert_eq!(
        library.preview(),
        Some(Impact::StaffPasswords { patrons: 0 })
    );
    library.staff_sets(Some("da-biblioteca"));
    assert!(!library.asks(false), "off by default, as in Koha");
    assert!(library.asks(true));
    assert_eq!(
        library.preview(),
        Some(Impact::StaffPasswords { patrons: 1 })
    );

    // The patron changes it: the mark goes.
    let old = library.store.own_password(library.ana).unwrap().unwrap();
    let new = hash_password("so-da-ana-1").unwrap();
    assert!(
        library
            .store
            .change_own_password(library.ana, new, old.password_hash.unwrap())
            .unwrap()
    );
    assert!(!library.asks(true));

    // Set again, it asks again; taken away, there is nothing to change.
    library.staff_sets(Some("da-biblioteca"));
    assert!(library.asks(true));
    library.staff_sets(None);
    assert!(!library.asks(true));
    assert_eq!(
        library.preview(),
        Some(Impact::StaffPasswords { patrons: 0 })
    );
}

/// Item 84: the recovery link is the patron's own choice of a password.
#[test]
fn a_password_from_the_recovery_link_is_the_patron_s() {
    let library = Library::new();
    library.staff_sets(Some("da-biblioteca"));
    let at = Timestamp::from_second(1_796_000_000).unwrap();
    let key = key_hash("chave");
    let start = RecoveryCommand::Start {
        patron: library.ana,
        key_hash: key.clone(),
        at,
    };
    PasswordRecoveries::apply(&library.store, start).unwrap();
    assert!(library.asks(true), "asking for the link changes nothing");
    let finish = RecoveryCommand::Finish {
        key_hash: key,
        password_hash: hash_password("so-da-ana-1").unwrap(),
        at,
    };
    let output = PasswordRecoveries::apply(&library.store, finish).unwrap();
    assert_eq!(output, RecoveryOutput::Finished(Some(library.ana)));
    assert!(!library.asks(true));
}

/// Items 4a and 84: the first sign-in replaces Koha's hash of the same password, and says
/// nothing about who set it.
#[test]
fn the_upgrade_of_koha_s_hash_keeps_the_mark() {
    for marked in [false, true] {
        let library = Library::new();
        library.sql(&format!(
            "UPDATE patrons SET password_hash = '{KOHA}', password_set_by_staff = {}",
            i32::from(marked)
        ));
        let accounts: &dyn PatronAccounts = &library.store;
        log_in(accounts, "100", "Senha fictícia 1").unwrap();
        let own = library.store.own_password(library.ana).unwrap().unwrap();
        assert!(own.password_hash.unwrap().starts_with("$argon2"));
        assert_eq!(library.asks(true), marked);
    }
}

/// Item 89: the passwords from before have no mark, and the step runs twice without harm.
#[test]
fn the_migration_marks_nobody() {
    let library = Library::new();
    library.staff_sets(Some("da-biblioteca"));
    let Library { dir, store, ana } = library;
    drop(store);
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    connection
        .execute_batch(
            "ALTER TABLE circulation_settings DROP COLUMN change_staff_password;
             ALTER TABLE patrons DROP COLUMN password_set_by_staff;",
        )
        .unwrap();
    // The first migration that has to run again; the later ones run twice without harm.
    connection
        .pragma_update(None, "user_version", version.min(279))
        .unwrap();
    drop(connection);
    let store = open(&dir);
    assert!(
        !store
            .policy_in_force()
            .unwrap()
            .change_staff_password()
            .value
    );
    let library = Library { dir, store, ana };
    assert!(!library.asks(true));
}
