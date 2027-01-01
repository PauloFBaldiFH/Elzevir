// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff accounts created, disabled and given passwords through the profiles commands
//! (docs/specs/operations/staff-profiles.md, items 13 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{
    LoginRefused, Permission, StaffDirectory, StaffId, hash_password, log_in,
};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileOutput, ProfileRefusal,
    StaffProfiles,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const MANAGER: [Permission; 2] = [Permission::StaffInterface, Permission::StaffAccounts];

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn manager(store: &ElzevirStore, login: &str) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("first password").unwrap(),
            permissions: MANAGER.into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

fn profile(
    store: &ElzevirStore,
    actor: StaffId,
    name: &str,
    permissions: &[Permission],
) -> ProfileId {
    store
        .change(
            actor,
            ProfileCommand::Save {
                profile: None,
                name: ProfileName::new(name).unwrap(),
                permissions: permissions.iter().copied().collect(),
                read: None,
                second_factor: None,
            },
        )
        .unwrap();
    store
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == name)
        .unwrap()
        .id
}

fn opened(store: &ElzevirStore, actor: StaffId, login: &str, profile: ProfileId) -> StaffId {
    store
        .change(
            actor,
            ProfileCommand::Open {
                login: login.to_owned(),
                password_hash: hash_password("desk password").unwrap(),
                profile,
            },
        )
        .unwrap();
    store.by_login(login).unwrap().unwrap().id
}

fn refusal(result: Result<ProfileOutput, ProfileError>) -> ProfileRefusal {
    match result {
        Err(ProfileError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_account_is_opened_with_a_profile_and_its_password_stays_out_of_the_audit() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let admin = manager(&store, "admin");
    let desk = profile(
        &store,
        admin,
        "Balcão",
        &[Permission::StaffInterface, Permission::OperateDesk],
    );

    let eva = opened(&store, admin, "eva", desk);
    let who = log_in(&store, "eva", "desk password").unwrap();
    assert_eq!(who.id, eva);
    assert_eq!(
        who.permissions,
        [Permission::StaffInterface, Permission::OperateDesk].into()
    );
    let member = store
        .members()
        .unwrap()
        .into_iter()
        .find(|member| member.id == eva)
        .unwrap();
    assert_eq!((member.profile, member.active), (Some(desk), true));

    // Edge case 8: a login in use, and a profile that does not exist.
    let again = store.change(
        admin,
        ProfileCommand::Open {
            login: "eva".to_owned(),
            password_hash: String::new(),
            profile: desk,
        },
    );
    assert_eq!(refusal(again), ProfileRefusal::LoginTaken("eva".to_owned()));
    let nowhere = store.change(
        admin,
        ProfileCommand::Open {
            login: "ivo".to_owned(),
            password_hash: String::new(),
            profile: ProfileId(99),
        },
    );
    assert_eq!(refusal(nowhere), ProfileRefusal::UnknownProfile);
    assert!(store.by_login("ivo").unwrap().is_none());

    // Item 15: a new password works at once, the old one no longer does, and the
    // account's sessions end.
    let set = store
        .change(
            admin,
            ProfileCommand::SetPassword {
                staff: eva,
                password_hash: hash_password("second password").unwrap(),
            },
        )
        .unwrap();
    assert_eq!(set.signed_out, [eva]);
    assert!(log_in(&store, "eva", "second password").is_ok());
    assert_eq!(
        log_in(&store, "eva", "desk password"),
        Err(LoginRefused::InvalidCredentials)
    );

    let audit = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let commands: Vec<String> = audit
        .prepare("SELECT command FROM audit_log WHERE kind IN ('staff.open_account', 'staff.set_password')")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(commands.len(), 2, "{commands:?}");
    assert!(
        commands.iter().all(|command| !command.contains("argon2")),
        "{commands:?}"
    );
    assert!(commands.first().unwrap().contains("eva"));
}

/// Item 15b: the account needs no permission over the accounts, and changes only its own.
#[test]
fn an_account_changes_its_own_password_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let admin = manager(&store, "admin");
    let desk = profile(
        &store,
        admin,
        "Desk",
        &[Permission::StaffInterface, Permission::OperateDesk],
    );
    let (eva, rui) = (
        opened(&store, admin, "eva", desk),
        opened(&store, admin, "rui", desk),
    );
    let change = |actor, staff| {
        let password_hash = hash_password("a phrase of her own").unwrap();
        store.change(
            actor,
            ProfileCommand::ChangeOwnPassword {
                staff,
                password_hash,
            },
        )
    };
    for (actor, other) in [(eva, rui), (admin, eva)] {
        assert_eq!(
            change(actor, other),
            Err(ProfileError::Refused(ProfileRefusal::UnknownAccount))
        );
    }
    assert_eq!(change(eva, eva).unwrap().signed_out, [eva]);
    assert!(log_in(&store, "eva", "a phrase of her own").is_ok());
    assert!(log_in(&store, "rui", "a phrase of her own").is_err());

    let audit = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (by, command): (i64, String) = audit
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'staff.change_own_password'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(by, eva.0);
    assert!(!command.contains("argon2"), "{command}");
}

#[test]
fn a_disabled_account_cannot_log_in_or_act_and_the_last_manager_stays() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let admin = manager(&store, "admin");
    let managers = profile(&store, admin, "Gestão", &MANAGER);
    let eva = opened(&store, admin, "eva", managers);

    // Item 14: disabled, eva keeps her profile but cannot log in or send commands.
    let disabled = store
        .change(
            admin,
            ProfileCommand::SetActive {
                staff: eva,
                active: false,
            },
        )
        .unwrap();
    assert_eq!(disabled.signed_out, [eva]);
    assert_eq!(
        log_in(&store, "eva", "wrong"),
        Err(LoginRefused::InvalidCredentials)
    );
    assert_eq!(
        log_in(&store, "eva", "desk password"),
        Err(LoginRefused::Disabled)
    );
    let sent = store
        .submit_as(
            eva.0,
            WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::SetActive {
                staff: eva,
                active: true,
            })),
        )
        .unwrap()
        .wait();
    assert_eq!(
        sent,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::StaffInterface
        )))
    );

    // Item 6: admin is now the only enabled manager.
    assert_eq!(
        refusal(store.change(
            admin,
            ProfileCommand::SetActive {
                staff: admin,
                active: false
            }
        )),
        ProfileRefusal::LastAdministrator
    );
    let enabled = store
        .change(
            admin,
            ProfileCommand::SetActive {
                staff: eva,
                active: true,
            },
        )
        .unwrap();
    assert!(enabled.signed_out.is_empty());
    assert!(log_in(&store, "eva", "desk password").is_ok());
    // Edge case 9: with eva back, admin may disable their own account.
    store
        .change(
            admin,
            ProfileCommand::SetActive {
                staff: admin,
                active: false,
            },
        )
        .unwrap();
    assert_eq!(
        refusal(store.change(
            eva,
            ProfileCommand::SetPassword {
                staff: StaffId(99),
                password_hash: String::new()
            }
        )),
        ProfileRefusal::UnknownAccount
    );
}
