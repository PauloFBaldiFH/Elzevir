// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about staff accounts, in their own row
//! (docs/specs/operations/policy-choices.md, item 42; staff-profiles.md, items 25a and 48a).

use elzevir_app::commands::{StaffCommand, WriteOutput};
use elzevir_app::staff::{Permission, SignInJournal, SignedIn, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileOutput, ProfileRefusal, Reach,
    StaffProfiles,
};

use super::*;

fn store(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: "synthetic-hash".to_owned(),
            permissions: permissions.iter().copied().collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

/// Who administers the system, and who manages accounts without administering it.
fn two_managers(store: &ElzevirStore) -> (StaffId, StaffId) {
    let manages = [Permission::StaffInterface, Permission::StaffAccounts];
    let system = [manages[0], manages[1], Permission::System];
    (
        account(store, "adm", &system),
        account(store, "ger", &manages),
    )
}

fn save_profile(
    store: &ElzevirStore,
    actor: StaffId,
    name: &str,
    permissions: &[Permission],
) -> Result<ProfileId, ProfileError> {
    let saved = ProfileCommand::Save {
        profile: None,
        name: ProfileName::new(name).unwrap(),
        permissions: permissions.iter().copied().collect(),
        read: None,
        second_factor: None,
    };
    settle(store, actor, saved).map(|output| output.created.unwrap())
}

/// The change of an account or a profile; the store has a `change` of its own for each port.
fn settle(
    store: &ElzevirStore,
    actor: StaffId,
    command: ProfileCommand,
) -> Result<ProfileOutput, ProfileError> {
    StaffProfiles::change(store, actor, command)
}

fn choose(
    store: &ElzevirStore,
    actor: StaffId,
    choice: ChoiceKey,
    on: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let row_version = store.rows().unwrap().version(choice);
    store
        .submit_as(
            actor.0,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Boolean(on),
                row_version,
                reason: None,
            }),
        )
        .unwrap()
        .wait()
        .map(|_saved| ())
}

#[test]
fn who_does_not_administer_the_system_does_not_change_who_does() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let (adm, ger) = two_managers(&store);
    let desk = account(&store, "bal", &[Permission::StaffInterface]);
    let system = save_profile(
        &store,
        adm,
        "Sistema",
        &[Permission::StaffInterface, Permission::System],
    )
    .unwrap();
    let plain = save_profile(&store, ger, "Balcão", &[Permission::StaffInterface]).unwrap();

    let password = |staff: StaffId| ProfileCommand::SetPassword {
        staff,
        password_hash: "another-hash".to_owned(),
    };
    let named = |profile: ProfileId, permissions: &[Permission]| ProfileCommand::Save {
        profile: Some(profile),
        name: ProfileName::new("Outro nome").unwrap(),
        permissions: permissions.iter().copied().collect(),
        read: None,
        second_factor: None,
    };
    let opened = |login: &str, profile: ProfileId| ProfileCommand::Open {
        login: login.to_owned(),
        password_hash: "synthetic-hash".to_owned(),
        profile,
    };
    let guarded = [
        password(adm),
        ProfileCommand::SetActive {
            staff: adm,
            active: false,
        },
        ProfileCommand::SetReach {
            staff: adm,
            reach: Reach::Everywhere,
        },
        ProfileCommand::Give {
            staff: adm,
            profile: plain,
        },
        ProfileCommand::Give {
            staff: desk,
            profile: system,
        },
        // Their own account gets no more than any other.
        ProfileCommand::Give {
            staff: ger,
            profile: system,
        },
        opened("novo", system),
        named(system, &[Permission::StaffInterface]),
        named(plain, &[Permission::StaffInterface, Permission::System]),
        ProfileCommand::Remove(system),
    ];
    for command in &guarded {
        let refused = settle(&store, ger, command.clone()).unwrap_err();
        assert!(
            matches!(
                refused,
                ProfileError::Refused(ProfileRefusal::SystemProtected)
            ),
            "{command:?}: {refused:?}"
        );
    }
    // The rest of the work with accounts stays theirs.
    settle(&store, ger, password(desk)).unwrap();
    settle(&store, ger, password(ger)).unwrap();
    settle(&store, ger, opened("novo", plain)).unwrap();
    settle(&store, ger, named(plain, &[Permission::StaffInterface])).unwrap();
    // Who has the permission does it all, their own password included.
    settle(&store, adm, password(adm)).unwrap();
    settle(
        &store,
        adm,
        ProfileCommand::Give {
            staff: desk,
            profile: system,
        },
    )
    .unwrap();
}

#[test]
fn only_who_administers_the_system_turns_the_protection_off() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let (adm, ger) = two_managers(&store);
    let choice = ChoiceKey::ProtectSystemAccounts;
    assert!(matches!(
        choose(&store, ger, choice, false),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::System
        )))
    ));
    choose(&store, adm, choice, false).unwrap();
    let held = store.policies_in_force().unwrap().staff;
    assert!(!held.protect_system_accounts().value);
    // The library chose otherwise: whoever manages accounts gives any permission.
    save_profile(
        &store,
        ger,
        "Sistema",
        &[Permission::StaffInterface, Permission::System],
    )
    .unwrap();
}

#[test]
fn a_sign_in_that_works_is_recorded_only_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let (adm, ger) = two_managers(&store);
    let signed_in = SignedIn {
        staff: ger,
        origin: Some("192.0.2.7".parse().unwrap()),
        provider: None,
        with_code: false,
    };
    store.accepted(signed_in.clone()).unwrap();
    choose(&store, adm, ChoiceKey::RecordSignIns, true).unwrap();
    store.accepted(signed_in).unwrap();
    store.shutdown().unwrap();

    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let rows: Vec<(Option<i64>, String, i64)> = db
        .prepare(
            "SELECT a.actor, a.command,
                    (SELECT count(*) FROM audit_entities e WHERE e.audit_seq = a.seq)
               FROM audit_log a WHERE a.kind = 'staff.signed_in'",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let [(actor, command, entities)] = rows.as_slice() else {
        panic!("expected one sign-in, got {rows:?}")
    };
    assert_eq!((*actor, *entities), (Some(ger.0), 1));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(command).unwrap(),
        serde_json::json!({"Staff": {"SignedIn": {"staff": ger.0, "origin": "192.0.2.7"}}})
    );
}
