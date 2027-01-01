// SPDX-License-Identifier: GPL-3.0-or-later
//! Emergency access of the staff (docs/specs/operations/staff-profiles.md, items 62 to 67).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, SignInJournal, SignedIn, StaffId, hash_password};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileRefusal, StaffMember,
    StaffProfiles,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const MANAGER: [Permission; 2] = [Permission::StaffInterface, Permission::StaffAccounts];
const DESK: [Permission; 2] = [Permission::StaffInterface, Permission::OperateDesk];

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self { dir, store }
    }

    fn account(&self, login: &str, permissions: &[Permission]) -> StaffId {
        self.with_hash(login, permissions, hash_password("a password").unwrap())
    }

    fn with_hash(&self, login: &str, permissions: &[Permission], hash: String) -> StaffId {
        let created = self
            .store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash,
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

    fn profile(&self, actor: StaffId, name: &str, permissions: &[Permission]) -> ProfileId {
        self.save(actor, None, name, permissions).unwrap();
        let profiles = self.store.profiles().unwrap();
        profiles.into_iter().find(|p| p.name == name).unwrap().id
    }

    fn save(
        &self,
        actor: StaffId,
        profile: Option<ProfileId>,
        name: &str,
        permissions: &[Permission],
    ) -> Result<(), ProfileRefusal> {
        let permissions: BTreeSet<_> = permissions.iter().copied().collect();
        let name = ProfileName::new(name).unwrap();
        self.change(
            actor,
            ProfileCommand::Save {
                profile,
                name,
                permissions,
                read: None,
                second_factor: None,
            },
        )
    }

    fn change(&self, actor: StaffId, command: ProfileCommand) -> Result<(), ProfileRefusal> {
        match self.store.change(actor, command) {
            Ok(_) => Ok(()),
            Err(ProfileError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn mark(&self, actor: StaffId, staff: StaffId, emergency: bool) -> Result<(), ProfileRefusal> {
        self.change(actor, ProfileCommand::SetEmergency { staff, emergency })
    }

    fn active(&self, actor: StaffId, staff: StaffId, active: bool) -> Result<(), ProfileRefusal> {
        self.change(actor, ProfileCommand::SetActive { staff, active })
    }

    fn member(&self, staff: StaffId) -> StaffMember {
        let members = self.store.members().unwrap();
        members.into_iter().find(|m| m.id == staff).unwrap()
    }

    fn logged(&self, kind: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE kind = ?1",
                [kind],
                |row| row.get(0),
            )
            .unwrap()
    }
}

#[test]
fn only_an_account_that_can_let_the_others_in_is_marked() {
    let library = Library::new();
    let ana = library.account("ana", &MANAGER);
    let desk = library.account("desk", &DESK);
    let koha = library.with_hash("koha", &MANAGER, String::new());

    assert_eq!(
        library.mark(ana, desk, true),
        Err(ProfileRefusal::NotAWayIn)
    );
    // It came from Koha without a password, so it has none to enter with.
    assert_eq!(
        library.mark(ana, koha, true),
        Err(ProfileRefusal::NotAWayIn)
    );
    assert_eq!(
        library.mark(ana, StaffId(99), true),
        Err(ProfileRefusal::UnknownAccount)
    );
    let rui = library.account("rui", &MANAGER);
    library.active(ana, rui, false).unwrap();
    assert_eq!(library.mark(ana, rui, true), Err(ProfileRefusal::NotAWayIn));
    // A refusal leaves nothing behind.
    for staff in [desk, koha, rui] {
        assert!(!library.member(staff).emergency);
    }
    assert_eq!(library.logged("staff.set_emergency"), 0);

    library.mark(ana, ana, true).unwrap();
    library.mark(ana, ana, true).unwrap();
    assert!(library.member(ana).is_way_in());
}

#[test]
fn no_change_leaves_the_library_without_its_last_emergency_access() {
    let library = Library::new();
    let ana = library.account("ana", &MANAGER);
    let eva = library.account("eva", &DESK);
    let managers = library.profile(ana, "Gestão", &MANAGER);
    let desk = library.profile(ana, "Balcão", &DESK);
    library
        .change(
            ana,
            ProfileCommand::Give {
                staff: eva,
                profile: managers,
            },
        )
        .unwrap();
    // Without the mark anywhere, nothing is held back.
    library.active(ana, eva, false).unwrap();
    library.active(ana, eva, true).unwrap();
    library.mark(ana, eva, true).unwrap();

    let last = Err(ProfileRefusal::LastEmergency);
    let to_desk = || ProfileCommand::Give {
        staff: eva,
        profile: desk,
    };
    assert_eq!(library.mark(ana, eva, false), last);
    assert_eq!(library.active(ana, eva, false), last);
    assert_eq!(library.change(ana, to_desk()), last);
    assert_eq!(library.save(ana, Some(managers), "Gestão", &DESK), last);
    assert!(library.member(eva).is_way_in());

    // With another one, each is accepted, and the account keeps a mark that does not count.
    library.mark(ana, ana, true).unwrap();
    library.change(ana, to_desk()).unwrap();
    let member = library.member(eva);
    assert!(member.emergency && !member.is_way_in());
    assert_eq!(library.mark(ana, ana, false), last);
    library.mark(ana, eva, false).unwrap();
    // The only administrator hears the refusal that says more.
    assert_eq!(
        library.active(ana, ana, false),
        Err(ProfileRefusal::LastAdministrator)
    );
}

#[test]
fn a_sign_in_of_an_emergency_account_is_recorded_whatever_the_library_chose() {
    let library = Library::new();
    let ana = library.account("ana", &MANAGER);
    let rui = library.account("rui", &MANAGER);
    library.mark(ana, ana, true).unwrap();
    let enter = |staff| {
        library
            .store
            .accepted(SignedIn {
                staff,
                origin: None,
                provider: None,
                with_code: false,
            })
            .unwrap();
    };
    enter(rui);
    assert_eq!(library.logged("staff.signed_in"), 0);
    enter(ana);
    assert_eq!(library.logged("staff.signed_in"), 1);
}
