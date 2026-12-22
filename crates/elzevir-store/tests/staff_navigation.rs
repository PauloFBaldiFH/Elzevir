// SPDX-License-Identifier: GPL-3.0-or-later
//! Each account's own navigation through the real command handler
//! (docs/specs/interface/personal-navigation.md, items 7 to 9).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_navigation::{
    Navigation, NavigationError, NavigationSaved, Pin, StaffNavigations, StoredNavigation,
};
use elzevir_app::trail::TrailReader;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    let path = dir.path().join("elzevir.db");
    ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap()
}

fn account(store: &ElzevirStore, login: &str) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: [Permission::StaffInterface].into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

fn choices(pins: &[(&str, Option<char>)], hubs: &[&str]) -> Navigation {
    let pins = pins.iter().map(|(screen, letter)| Pin {
        screen: (*screen).to_owned(),
        letter: *letter,
    });
    let hubs = hubs.iter().map(|hub| (*hub).to_owned()).collect();
    Navigation::new(pins.collect(), hubs).unwrap()
}

fn save(
    store: &ElzevirStore,
    staff: StaffId,
    replaces: i64,
    navigation: &Navigation,
) -> Result<(), NavigationError> {
    store.save_navigation(NavigationSaved {
        staff,
        replaces,
        navigation: navigation.clone(),
    })
}

#[test]
fn an_account_keeps_its_own_choices_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    assert_eq!(
        store.navigation(ana).unwrap(),
        StoredNavigation::default(),
        "nobody chose yet"
    );
    let first = choices(
        &[("/equipe/b", Some('g')), ("/equipe/a", None)],
        &["serials", "catalog"],
    );
    save(&store, ana, 0, &first).unwrap();
    drop(store);

    let store = open(&dir);
    let kept = store.navigation(ana).unwrap();
    assert_eq!((kept.revision, &kept.navigation), (1, &first));
    assert_eq!(store.navigation(rui).unwrap(), StoredNavigation::default());

    // The same letter goes to another screen, and the choices are replaced whole.
    let second = choices(&[("/equipe/c", Some('g'))], &[]);
    save(&store, ana, 1, &second).unwrap();
    let kept = store.navigation(ana).unwrap();
    assert_eq!((kept.revision, &kept.navigation), (2, &second));
    // Back to the standard is a choice too: a form drawn before it is still old.
    save(&store, ana, 2, &Navigation::default()).unwrap();
    assert_eq!(save(&store, ana, 0, &first), Err(NavigationError::Changed));
}

#[test]
fn a_form_older_than_the_last_saving_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let ana = account(&store, "ana");
    let (here, there) = (
        choices(&[("/equipe/a", None)], &[]),
        choices(&[("/equipe/b", None)], &[]),
    );
    save(&store, ana, 0, &here).unwrap();
    assert_eq!(save(&store, ana, 0, &there), Err(NavigationError::Changed));
    assert_eq!(store.navigation(ana).unwrap().navigation, here);
}

#[test]
fn each_saving_is_in_the_accounts_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    save(&store, ana, 0, &choices(&[("/equipe/a", None)], &[])).unwrap();
    let kinds = |staff: StaffId| -> Vec<(String, Option<String>)> {
        store
            .trail(AuditEntity::StaffAccount, staff.0, 0, 10)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| (entry.kind, entry.actor))
            .filter(|(kind, _)| kind == "staff.navigation")
            .collect()
    };
    assert_eq!(
        kinds(ana),
        [("staff.navigation".to_owned(), Some("ana".to_owned()))]
    );
    assert!(kinds(rui).is_empty());
}
