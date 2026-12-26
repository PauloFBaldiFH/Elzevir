// SPDX-License-Identifier: GPL-3.0-or-later
//! Each account's interface preferences through the real command handler
//! (docs/specs/interface/account-preferences.md, items 2, 3 and 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::search_combination::{CombinationUsed, SearchCombination};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_preferences::{
    Density, ListView, ListViewSaved, ListViews, OpeningView, Preferences, PreferencesError,
    PreferencesSaved, Sound, StaffPreferences, StoredPreferences,
};
use elzevir_app::trail::TrailReader;
use elzevir_domain::language::Language;
use elzevir_domain::staff_policy::FirstWeekday;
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

fn save(
    store: &ElzevirStore,
    staff: StaffId,
    replaces: i64,
    preferences: &Preferences,
) -> Result<(), PreferencesError> {
    store.save_preferences(PreferencesSaved {
        staff,
        replaces,
        preferences: preferences.clone(),
    })
}

fn chosen() -> Preferences {
    Preferences {
        first_screen: Some("/equipe/acervo".to_owned()),
        density: Some(Density::Roomy),
        opening_view: Some(OpeningView::Full),
        language: Some(Language::English),
        sound: Some(Sound::Every),
        first_weekday: Some(FirstWeekday::Monday),
        own_branch_items: Some(true),
    }
}

#[test]
fn an_account_keeps_its_own_preferences_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    assert_eq!(
        store.preferences(ana).unwrap(),
        StoredPreferences::default()
    );
    save(&store, ana, 0, &chosen()).unwrap();
    drop(store);

    let store = open(&dir);
    let kept = store.preferences(ana).unwrap();
    assert_eq!((kept.revision, kept.preferences), (1, chosen()));
    assert_eq!(
        store.preferences(rui).unwrap(),
        StoredPreferences::default()
    );

    // Replaced whole: what is not chosen any more is absent, and the revision goes on.
    save(&store, ana, 1, &Preferences::default()).unwrap();
    let kept = store.preferences(ana).unwrap();
    assert_eq!(
        (kept.revision, kept.preferences),
        (2, Preferences::default())
    );
}

#[test]
fn a_form_older_than_the_last_saving_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let ana = account(&store, "ana");
    save(&store, ana, 0, &chosen()).unwrap();
    assert_eq!(
        save(&store, ana, 0, &Preferences::default()),
        Err(PreferencesError::Changed)
    );
    assert_eq!(store.preferences(ana).unwrap().preferences, chosen());
}

#[test]
fn each_saving_is_in_the_accounts_history_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    save(&store, ana, 0, &chosen()).unwrap();
    let kinds = |staff: StaffId| -> Vec<(String, Option<String>)> {
        store
            .trail(AuditEntity::StaffAccount, staff.0, 0, 10)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| (entry.kind, entry.actor))
            .filter(|(kind, _)| kind == "staff.preferences")
            .collect()
    };
    assert_eq!(
        kinds(ana),
        [("staff.preferences".to_owned(), Some("ana".to_owned()))]
    );
    assert!(kinds(rui).is_empty());
}

#[test]
fn each_list_is_kept_by_account_and_forgotten_when_it_is_as_everyone_sees_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    let keep = |store: &ElzevirStore, staff, list: &str, view: &ListView| {
        store
            .save_list_view(ListViewSaved {
                staff,
                list: list.to_owned(),
                view: view.clone(),
            })
            .unwrap();
    };
    let view = |hidden: &[&str], order: Option<&str>| ListView {
        hidden: hidden.iter().map(|&column| column.to_owned()).collect(),
        order: order.map(str::to_owned),
    };
    let (late, invoices) = (
        "/equipe/circulacao/atrasados",
        "/equipe/aquisicao/notas-fiscais",
    );
    keep(&store, ana, late, &view(&["a", "b"], Some("titulo")));
    keep(&store, ana, late, &view(&["b"], None));
    keep(&store, ana, invoices, &view(&[], Some("data")));
    drop(store);

    let store = open(&dir);
    let kept = ListViews::from([
        (late.to_owned(), view(&["b"], None)),
        (invoices.to_owned(), view(&[], Some("data"))),
    ]);
    assert_eq!(store.list_views(ana).unwrap(), kept);
    assert_eq!(store.list_views(rui).unwrap(), ListViews::new());
    keep(&store, ana, late, &ListView::default());
    keep(&store, ana, invoices, &ListView::default());
    assert_eq!(store.list_views(ana).unwrap(), ListViews::new());

    let history = store
        .trail(AuditEntity::StaffAccount, ana.0, 0, 20)
        .unwrap();
    let saved = history.entries.iter();
    let saved = saved.filter(|entry| entry.kind == "staff.list_view");
    assert_eq!(saved.count(), 5);
}

#[test]
fn the_fields_of_the_last_search_are_the_accounts_own_and_no_act_of_its_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (ana, rui) = (account(&store, "ana"), account(&store, "rui"));
    let used = |written: &str| {
        let combination = SearchCombination::parse(written).unwrap();
        store
            .keep_combination(CombinationUsed {
                staff: ana,
                combination: combination.clone(),
            })
            .unwrap();
        combination
    };
    assert_eq!(store.last_combination(ana).unwrap(), None);
    used("and:title:all|");
    let last = used("and:author:start or:subject:all|date");
    assert_eq!(store.last_combination(ana).unwrap(), Some(last.clone()));
    assert_eq!(store.last_combination(rui).unwrap(), None);
    // A form of preferences drawn before the search is still good (item 64), and saving
    // it leaves the fields alone.
    save(&store, ana, 0, &chosen()).unwrap();
    assert_eq!(store.last_combination(ana).unwrap(), Some(last));
    let told = store
        .trail(AuditEntity::StaffAccount, ana.0, 0, 10)
        .unwrap()
        .entries;
    assert!(told.iter().all(|entry| !entry.kind.contains("search")));

    save(&store, ana, 1, &Preferences::default()).unwrap();
    assert_eq!(store.last_combination(ana).unwrap(), None);
}
