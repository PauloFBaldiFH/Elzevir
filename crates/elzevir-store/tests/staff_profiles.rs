// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff profiles through the real command handler (docs/specs/operations/staff-profiles.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffDirectory, StaffId};
use elzevir_app::staff_profiles::{
    MAX_PROFILES, ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileRefusal,
    StaffProfiles,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const DESK: [Permission; 2] = [Permission::StaffInterface, Permission::OperateDesk];
const ADMIN: [Permission; 2] = [Permission::StaffInterface, Permission::StaffAccounts];

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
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
            password_hash: String::new(),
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

fn save(
    store: &ElzevirStore,
    profile: Option<ProfileId>,
    name: &str,
    permissions: &[Permission],
) -> Result<Vec<(StaffId, BTreeSet<Permission>)>, ProfileError> {
    store
        .change(
            StaffId(1),
            ProfileCommand::Save {
                profile,
                name: ProfileName::new(name).unwrap(),
                permissions: permissions.iter().copied().collect(),
                read: None,
                second_factor: None,
            },
        )
        .map(|output| output.changed)
}

fn give(
    store: &ElzevirStore,
    staff: StaffId,
    profile: ProfileId,
) -> Result<Vec<(StaffId, BTreeSet<Permission>)>, ProfileError> {
    store
        .change(StaffId(1), ProfileCommand::Give { staff, profile })
        .map(|output| output.changed)
}

fn profile_named(store: &ElzevirStore, name: &str) -> ProfileId {
    store
        .profiles()
        .unwrap()
        .into_iter()
        .find(|profile| profile.name == name)
        .unwrap()
        .id
}

fn permissions(store: &ElzevirStore, login: &str) -> BTreeSet<Permission> {
    store.by_login(login).unwrap().unwrap().permissions
}

fn refusal(result: Result<Vec<(StaffId, BTreeSet<Permission>)>, ProfileError>) -> ProfileRefusal {
    match result {
        Err(ProfileError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_profile_gives_and_changes_the_permissions_of_its_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    account(&store, "admin", &ADMIN);
    let ana = account(&store, "ana", &[Permission::StaffInterface]);
    let bia = account(&store, "bia", &DESK);

    // Items 2 and 3: a new profile changes no one until it is given.
    assert_eq!(save(&store, None, " Balcão ", &DESK), Ok(Vec::new()));
    let desk = profile_named(&store, "Balcão");
    let given = give(&store, ana, desk).unwrap();
    assert_eq!(given, [(ana, DESK.into())]);
    assert_eq!(permissions(&store, "ana"), DESK.into());
    // Edge case 5: bia already had these permissions, so no session changes.
    assert_eq!(give(&store, bia, desk), Ok(Vec::new()));
    assert_eq!(give(&store, bia, desk), Ok(Vec::new()));

    // Item 4: editing the profile changes both accounts in the same transaction.
    let wider = [
        Permission::StaffInterface,
        Permission::OperateDesk,
        Permission::EditPatrons,
    ];
    let changed = save(&store, Some(desk), "Balcão", &wider).unwrap();
    assert_eq!(changed, [(ana, wider.into()), (bia, wider.into())]);
    assert_eq!(permissions(&store, "bia"), wider.into());

    let members = store.members().unwrap();
    let logins: Vec<_> = members
        .iter()
        .map(|member| (member.login.as_str(), member.profile))
        .collect();
    assert_eq!(
        logins,
        [("admin", None), ("ana", Some(desk)), ("bia", Some(desk))]
    );
    let profiles = store.profiles().unwrap();
    let [profile] = profiles.as_slice() else {
        panic!("expected one profile, got {profiles:?}")
    };
    assert_eq!((profile.accounts, &profile.permissions), (2, &wider.into()));

    // Item 5 and edge case 6: a profile in use stays; an unused one goes.
    assert_eq!(
        refusal(
            store
                .change(StaffId(1), ProfileCommand::Remove(desk))
                .map(|o| o.changed)
        ),
        ProfileRefusal::InUse(2)
    );
    save(&store, None, "Vazio", &[]).unwrap();
    let empty = profile_named(&store, "Vazio");
    store
        .change(StaffId(1), ProfileCommand::Remove(empty))
        .unwrap();
    assert_eq!(store.profiles().unwrap().len(), 1);
}

#[test]
fn names_ids_and_the_last_administrator_are_guarded() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let admin = account(&store, "admin", &ADMIN);
    save(&store, None, "Balcão", &DESK).unwrap();
    let desk = profile_named(&store, "Balcão");

    // Edge case 1: names are unique without regard to case.
    assert_eq!(
        refusal(save(&store, None, "BALCÃO", &DESK)),
        ProfileRefusal::NameTaken("BALCÃO".to_owned())
    );
    save(&store, None, "Catalogação", &[]).unwrap();
    let catalogue = profile_named(&store, "Catalogação");
    assert_eq!(
        refusal(save(&store, Some(catalogue), "balcão", &[])),
        ProfileRefusal::NameTaken("balcão".to_owned())
    );

    // Edge case 3: ids that do not exist.
    assert_eq!(
        refusal(save(&store, Some(ProfileId(99)), "Outro", &[])),
        ProfileRefusal::UnknownProfile
    );
    assert_eq!(
        refusal(give(&store, StaffId(99), desk)),
        ProfileRefusal::UnknownAccount
    );
    assert_eq!(
        refusal(give(&store, admin, ProfileId(99))),
        ProfileRefusal::UnknownProfile
    );

    // Item 6 and edge case 4: the only administrator keeps staff accounts.
    assert_eq!(
        refusal(give(&store, admin, desk)),
        ProfileRefusal::LastAdministrator
    );
    assert_eq!(permissions(&store, "admin"), ADMIN.into());
    save(&store, None, "Administração", &ADMIN).unwrap();
    let administration = profile_named(&store, "Administração");
    give(&store, admin, administration).unwrap();
    assert_eq!(
        refusal(save(&store, Some(administration), "Administração", &DESK)),
        ProfileRefusal::LastAdministrator
    );
    assert_eq!(permissions(&store, "admin"), ADMIN.into());
    // A second administrator lets the first one go.
    account(&store, "eva", &ADMIN);
    assert_eq!(give(&store, admin, desk), Ok(vec![(admin, DESK.into())]));
}

#[test]
fn the_institution_holds_at_most_a_hundred_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for number in 0..MAX_PROFILES {
        save(&store, None, &format!("Perfil {number}"), &[]).unwrap();
    }
    assert_eq!(
        refusal(save(&store, None, "Mais um", &[])),
        ProfileRefusal::TooMany
    );
}

/// Item 25: a refused sign-in is a row of the audit log with no actor, and changes
/// nothing else.
#[test]
fn a_refused_sign_in_goes_to_the_audit_log_with_no_actor() {
    use elzevir_app::staff::{SignInJournal, SignInRefused};

    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let ana = account(&store, "ana", &DESK);
    let before = permissions(&store, "ana");
    store
        .refused(SignInRefused {
            staff: Some(ana),
            origin: Some("192.0.2.7".parse().unwrap()),
            refusals: 5,
            wait_seconds: 30,
            unchecked: 2,
            after_proof: false,
        })
        .unwrap();
    store
        .refused(SignInRefused {
            staff: None,
            origin: None,
            refusals: 1,
            wait_seconds: 0,
            unchecked: 0,
            after_proof: false,
        })
        .unwrap();
    assert_eq!(permissions(&store, "ana"), before);
    store.shutdown().unwrap();

    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let rows: Vec<(Option<i64>, String)> = db
        .prepare("SELECT actor, command FROM audit_log WHERE kind = 'staff.sign_in_refused' ORDER BY seq")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let rows: Vec<(Option<i64>, serde_json::Value)> = rows
        .into_iter()
        .map(|(actor, command)| (actor, serde_json::from_str(&command).unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                None,
                serde_json::json!({"Staff": {"SignInRefused": {
                    "staff": ana.0, "origin": "192.0.2.7", "refusals": 5,
                    "wait_seconds": 30, "unchecked": 2,
                }}}),
            ),
            (
                None,
                serde_json::json!({"Staff": {"SignInRefused": {
                    "staff": null, "origin": null, "refusals": 1,
                    "wait_seconds": 0, "unchecked": 0,
                }}}),
            ),
        ]
    );
}

/// Item 44: a permission that the split gave to a profile waits for a person's choice,
/// and saving the profile, with or without it, is the choice.
#[test]
fn a_permission_nobody_chose_waits_for_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    account(&store, "admin", &ADMIN);
    save(&store, None, "Balcão", &DESK).unwrap();
    save(
        &store,
        None,
        "Coordenação",
        &[Permission::OperateDesk, Permission::MergePatrons],
    )
    .unwrap();
    let desk = profile_named(&store, "Balcão");
    // What a person ticked, or a profile without the three, asks for no choice.
    assert_eq!(store.undecided().unwrap(), []);
    store.shutdown().unwrap();

    // The profile as a migration leaves it: saved with the broad names, now with the parts.
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let changed = db
        .execute(
            "UPDATE audit_log SET command = replace(command, '\"operate_desk\"',
                 '\"circulation\",\"patrons\"')
             WHERE kind = 'staff.save_profile' AND command LIKE '%Balcão%'",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1);
    db.execute_batch(&format!(
        "INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
             ({0}, 'merge_patrons'), ({0}, 'anonymize_patrons'), ({0}, 'see_patrons');
         INSERT INTO staff_profiles (id, name) VALUES (900, 'Vindo do Koha');
         INSERT INTO staff_profile_permissions VALUES (900, 'desk_exception');",
        desk.0
    ))
    .unwrap();
    drop(db);

    let store = open(&dir);
    let waiting: Vec<(String, Vec<Permission>)> = store
        .undecided()
        .unwrap()
        .into_iter()
        .map(|grants| (grants.name, grants.permissions.into_iter().collect()))
        .collect();
    assert_eq!(
        waiting,
        [
            (
                "Balcão".to_owned(),
                vec![Permission::MergePatrons, Permission::AnonymizePatrons]
            ),
            ("Vindo do Koha".to_owned(), vec![Permission::DeskException]),
        ]
    );

    // Keeping one of the two and dropping the other is a choice about both.
    save(
        &store,
        Some(desk),
        "Balcão",
        &[
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::MergePatrons,
        ],
    )
    .unwrap();
    let waiting = store.undecided().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting.first().unwrap().profile, ProfileId(900));
    store.shutdown().unwrap();
}
