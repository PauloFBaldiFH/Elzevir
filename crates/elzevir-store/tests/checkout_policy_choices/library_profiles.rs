// SPDX-License-Identifier: GPL-3.0-or-later
//! The profile of a kind of library: applied, undone, and taken out by the switch from Koha
//! (docs/specs/operations/library-profiles.md, items 11 to 21).

use elzevir_app::circulation_rules::{CirculationCommand, RuleBook as _, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand as Command,
    CirculationSettingsRefusal as Refusal, CirculationSettingsStore as _,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::library_profiles::{
    Applied, ProfileChange, Proposal, Standing, answers, undoable,
};
use elzevir_data::library_profile::LibraryProfile;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_store::{CommandFailed, ElzevirStore};

use super::change;
use crate::{Library, library};

const REASON: &str = "The team agreed";

/// The changes of `profile` where the library differs, all of them or the open ones.
fn changes(store: &ElzevirStore, profile: LibraryProfile, all: bool) -> Vec<ProfileChange> {
    answers(
        Proposal::of(profile),
        &store.policies_in_force().unwrap(),
        &store.rules().unwrap(),
    )
    .into_iter()
    .filter(|answer| answer.standing == Standing::Open || all && answer.standing != Standing::Same)
    .map(|answer| answer.change)
    .collect()
}

fn applying(profile: LibraryProfile, changes: Vec<ProfileChange>, origin: bool) -> Command {
    Command::ApplyProfile {
        profile: Applied::Kind(profile),
        changes,
        origin,
        reason: if origin { "" } else { REASON }.to_owned(),
        at: "2026-06-01T12:00:00Z".parse().unwrap(),
    }
}

/// The undoing of the last application, as the page computes it.
fn undoing(store: &ElzevirStore) -> Command {
    let applications = store.profile_applications().unwrap();
    let last = undoable(&applications).unwrap();
    let plan = last.undo_plan(&store.policies_in_force().unwrap(), &store.rules().unwrap());
    Command::UndoProfile {
        application: last.id,
        profile: last.profile,
        changes: plan.back,
        reason: REASON.to_owned(),
        at: "2026-06-02T12:00:00Z".parse().unwrap(),
    }
}

fn refusal(library: &Library, command: Command) -> Refusal {
    match change(library, command) {
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

/// What the library has: the general rules and every row of choices, without versions.
fn state(store: &ElzevirStore) -> (Vec<(String, String)>, Vec<Option<ChoiceValue>>) {
    let policies = store.policies_in_force().unwrap();
    let mut rules: Vec<_> = store
        .rules()
        .unwrap()
        .into_iter()
        .map(|rule| (format!("{:?}{:?}", rule.kind, rule.scope), rule.value))
        .collect();
    rules.sort();
    let choices = ChoiceKey::ALL
        .into_iter()
        .map(|choice| {
            let now = elzevir_app::circulation_settings::in_force(&policies, choice);
            matches!(
                now.source,
                elzevir_domain::policy::Source::Institution { .. }
            )
            .then_some(now.value)
        })
        .collect();
    (rules, choices)
}

fn set_rule(library: &Library, rule: &str, value: &str) {
    library
        .store
        .submit(elzevir_app::commands::WriteCommand::Circulation(
            CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: vec![(rule.to_owned(), Some(value.to_owned()))],
            }),
        ))
        .unwrap()
        .wait()
        .unwrap();
}

/// Every profile, one after another, and undone in the opposite order: the library is back
/// where it was, answer by answer.
#[test]
fn undoing_every_profile_gives_back_what_was_there() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    let mut before = vec![state(store)];
    for profile in LibraryProfile::ALL {
        let all = changes(store, profile, true);
        change(&library, applying(profile, all, false)).unwrap();
        // The library works as the profile says, and there is nothing left to apply.
        assert_eq!(changes(store, profile, true), []);
        before.push(state(store));
    }
    before.pop();
    while let Some(expected) = before.pop() {
        change(&library, undoing(store)).unwrap();
        assert_eq!(state(store), expected);
    }
    assert_eq!(undoable(&store.profile_applications().unwrap()), None);
}

#[test]
fn what_the_library_changed_since_stays_when_the_profile_is_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    let school = changes(store, LibraryProfile::School, true);
    change(&library, applying(LibraryProfile::School, school, false)).unwrap();
    set_rule(&library, "maxissueqty", "7");
    let applications = store.profile_applications().unwrap();
    let plan = undoable(&applications)
        .unwrap()
        .undo_plan(&store.policies_in_force().unwrap(), &store.rules().unwrap());
    assert_eq!(
        plan.left
            .iter()
            .map(ProfileChange::name)
            .collect::<Vec<_>>(),
        ["maxissueqty"]
    );
    change(&library, undoing(store)).unwrap();
    let rules = store.rules().unwrap();
    let limit: Vec<_> = rules
        .iter()
        .filter(|rule| rule.kind.koha_name() == "maxissueqty")
        .map(|rule| rule.value.as_str())
        .collect();
    assert_eq!(limit, ["7"]);
}

#[test]
fn a_profile_over_an_older_reading_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    let school = changes(store, LibraryProfile::School, true);
    // Someone saves the last of its answers meanwhile: the ones before it do not stay.
    set_rule(&library, "maxissueqty", "9");
    let before = state(store);
    assert_eq!(
        refusal(&library, applying(LibraryProfile::School, school, false)),
        Refusal::Stale
    );
    assert_eq!(state(store), before);
    assert_eq!(store.profile_applications().unwrap(), []);
}

#[test]
fn a_profile_needs_a_reason_something_to_change_and_to_be_the_last_to_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    let school = LibraryProfile::School;
    assert_eq!(
        refusal(&library, applying(school, Vec::new(), false)),
        Refusal::NothingInProfile
    );
    let mut silent = applying(school, changes(store, school, true), false);
    if let Command::ApplyProfile { reason, .. } = &mut silent {
        reason.clear();
    }
    assert_eq!(refusal(&library, silent), Refusal::ProfileReason);

    change(
        &library,
        applying(school, changes(store, school, true), false),
    )
    .unwrap();
    let first = undoing(store);
    let public = LibraryProfile::Public;
    change(
        &library,
        applying(public, changes(store, public, true), false),
    )
    .unwrap();
    assert_eq!(refusal(&library, first), Refusal::NotUndoable);
    let last = undoing(store);
    change(&library, last.clone()).unwrap();
    assert_eq!(refusal(&library, last), Refusal::NotUndoable);
}

/// The profile of the installation is nobody's decision once the library comes from Koha:
/// what Koha brings is written, and the rest goes back to the default (item 21).
#[test]
fn the_switch_from_koha_takes_out_the_profile_of_the_installation() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    let school = LibraryProfile::School;
    let open = changes(store, school, false);
    change(&library, applying(school, open, true)).unwrap();
    assert_eq!(undoable(&store.profile_applications().unwrap()), None);
    let brought = (
        Choice(ChoiceKey::ReturnBeforeExpiry),
        ChoiceValue::Boolean(true),
    );
    change(
        &library,
        Command::MigrateKoha {
            values: vec![brought.clone()],
        },
    )
    .unwrap();
    let saved = |choice| {
        let policies = store.policies_in_force().unwrap();
        elzevir_app::circulation_settings::in_force(&policies, choice)
    };
    assert_eq!(saved(ChoiceKey::ReturnBeforeExpiry).value, brought.1);
    assert_eq!(
        saved(ChoiceKey::OverduesBlockRenewing).source,
        elzevir_domain::policy::Source::KohaDefault
    );
    // A second batch of the switch takes nothing more out.
    change(&library, Command::MigrateKoha { values: Vec::new() }).unwrap();
    assert_eq!(saved(ChoiceKey::ReturnBeforeExpiry).value, brought.1);
}

/// A library without fines: every rule that charges goes to zero where it holds, the fines
/// owed stay, and undoing gives each amount back (items 29 to 31).
#[test]
fn without_fines_each_rule_goes_to_zero_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let store = &library.store;
    set_rule(&library, "fine", "0.50");
    assert!(store.open_fines().unwrap().charged);
    let before = state(store);
    let rules = store.rules().unwrap();
    let policies = store.policies_in_force().unwrap();
    let changes: Vec<ProfileChange> = answers(Proposal::without_fines(&rules), &policies, &rules)
        .into_iter()
        .filter(|answer| answer.standing != Standing::Same)
        .map(|answer| answer.change)
        .collect();
    let command = Command::ApplyProfile {
        profile: Applied::WithoutFines,
        changes,
        origin: false,
        reason: REASON.to_owned(),
        at: "2026-06-01T12:00:00Z".parse().unwrap(),
    };
    change(&library, command).unwrap();
    let open = store.open_fines().unwrap();
    assert!(!open.charged);
    assert_eq!(open.fines, 0);
    assert_eq!(
        store.profile_applications().unwrap()[0].profile,
        Applied::WithoutFines
    );
    change(&library, undoing(store)).unwrap();
    assert_eq!(state(store), before);
}
