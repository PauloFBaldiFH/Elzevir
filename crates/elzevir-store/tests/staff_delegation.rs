// SPDX-License-Identifier: GPL-3.0-or-later
//! What an account that works at some branches only may do to the other accounts, through the
//! real command handler (docs/specs/operations/staff-profiles.md, item 48b).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::second_factor::{
    SecondFactorCommand, SecondFactorError, SecondFactorRefusal, SecondFactors as _,
};
use elzevir_app::sign_in_providers::{
    InvitationDigest, LinkCommand, LinkError, LinkRefusal, StaffLinks as _,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileOutput, ProfileRefusal, Reach,
    StaffProfiles,
};
use elzevir_app::system_accounts::{
    Described, NewKey, SystemAccountCommand, SystemAccountError, SystemAccountRefusal, Words,
};
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const MANAGER: &[Permission] = &[
    Permission::StaffInterface,
    Permission::StaffAccounts,
    Permission::OperateDesk,
];
const DESK: &[Permission] = &[Permission::StaffInterface, Permission::OperateDesk];
const CATALOGUER: &[Permission] = &[Permission::StaffInterface, Permission::Cataloguing];

struct Network {
    store: ElzevirStore,
    /// Works at every branch.
    head: StaffId,
    /// Manages the accounts of the south branch, where alone it works.
    south_manager: StaffId,
    south: BranchId,
    north: BranchId,
    managers: ProfileId,
    desks: ProfileId,
    cataloguers: ProfileId,
    _dir: tempfile::TempDir,
}

fn save(profile: Option<ProfileId>, name: &str, permissions: &[Permission]) -> ProfileCommand {
    ProfileCommand::Save {
        profile,
        name: ProfileName::new(name).unwrap(),
        permissions: permissions.iter().copied().collect(),
        read: None,
        second_factor: None,
    }
}

fn network() -> Network {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let branch = |name: &str| {
        let command = CatalogCommand::CreateBranch {
            name: name.to_owned(),
        };
        let created = store.submit(WriteCommand::Catalog(command)).unwrap().wait();
        let Ok(WriteOutput::Catalog(CatalogOutput::Branch(id))) = created else {
            panic!("expected a branch, got {created:?}")
        };
        id
    };
    let (south, north) = (branch("South"), branch("North"));
    let created = store
        .submit(WriteCommand::Staff(
            elzevir_app::commands::StaffCommand::Create {
                login: "head".to_owned(),
                password_hash: String::new(),
                permissions: Permission::ALL.into_iter().collect(),
            },
        ))
        .unwrap()
        .wait();
    let Ok(WriteOutput::StaffCreated(head)) = created else {
        panic!("expected an account, got {created:?}")
    };
    let profile = |name: &str, permissions: &[Permission]| {
        let saved = store.change(head, save(None, name, permissions)).unwrap();
        saved.created.unwrap()
    };
    let managers = profile("Managers", MANAGER);
    let desks = profile("Desk", DESK);
    let cataloguers = profile("Cataloguers", CATALOGUER);
    let mut network = Network {
        store,
        head,
        south_manager: head,
        south,
        north,
        managers,
        desks,
        cataloguers,
        _dir: dir,
    };
    network.south_manager = network.account(head, "south-manager", managers);
    network.limit(network.south_manager, &[south]);
    network
}

impl Network {
    fn account(&self, by: StaffId, login: &str, profile: ProfileId) -> StaffId {
        self.open(by, login, profile).unwrap();
        let members = self.store.members().unwrap();
        members.into_iter().find(|m| m.login == login).unwrap().id
    }

    fn open(
        &self,
        by: StaffId,
        login: &str,
        profile: ProfileId,
    ) -> Result<ProfileOutput, ProfileError> {
        self.store.change(
            by,
            ProfileCommand::Open {
                login: login.to_owned(),
                password_hash: String::new(),
                profile,
            },
        )
    }

    fn limit(&self, staff: StaffId, branches: &[BranchId]) {
        let reach = Reach::Only(branches.iter().copied().collect());
        let command = ProfileCommand::SetReach { staff, reach };
        self.store.change(self.head, command).unwrap();
    }

    /// Why the manager of the south branch is refused; `None` when the change is made.
    fn refused(&self, command: ProfileCommand) -> Option<ProfileRefusal> {
        match self.store.change(self.south_manager, command) {
            Ok(_) => None,
            Err(ProfileError::Refused(refusal)) => Some(refusal),
            Err(other) => panic!("{other}"),
        }
    }
}

/// Every change that takes an account over or shuts it out.
fn takeovers(staff: StaffId, profile: ProfileId, reach: Reach) -> [ProfileCommand; 5] {
    [
        ProfileCommand::SetPassword {
            staff,
            password_hash: "taken".to_owned(),
        },
        ProfileCommand::Give { staff, profile },
        ProfileCommand::SetReach { staff, reach },
        ProfileCommand::SetEmergency {
            staff,
            emergency: false,
        },
        ProfileCommand::SetActive {
            staff,
            active: false,
        },
    ]
}

#[test]
fn the_manager_of_one_branch_does_not_change_the_accounts_of_others() {
    let network = network();
    let own = || Reach::Only([network.south].into());
    let north = network.account(network.head, "north-desk", network.desks);
    network.limit(north, &[network.north]);
    let both = network.account(network.head, "both", network.desks);
    network.limit(both, &[network.south, network.north]);
    let everywhere = network.account(network.head, "everywhere", network.desks);
    let beyond = ProfileRefusal::BeyondReach;
    for (staff, why) in [
        // Who manages the system is kept from every other manager already.
        (network.head, ProfileRefusal::SystemProtected),
        (north, beyond.clone()),
        (both, beyond.clone()),
        (everywhere, beyond),
    ] {
        for command in takeovers(staff, network.desks, own()) {
            let asked = format!("{command:?}");
            assert_eq!(network.refused(command), Some(why.clone()), "{asked}");
        }
    }
    // Those of its own branch it manages, within it.
    let desk = network.account(network.south_manager, "south-desk", network.desks);
    assert_eq!(network.store.reach(desk).unwrap(), own());
    assert_eq!(
        network.refused(ProfileCommand::SetReach {
            staff: desk,
            reach: Reach::Everywhere
        }),
        Some(ProfileRefusal::BeyondReach)
    );
    for command in takeovers(desk, network.managers, own()) {
        let asked = format!("{command:?}");
        assert_eq!(network.refused(command), None, "{asked}");
    }
}

#[test]
fn the_manager_of_one_branch_gives_and_changes_only_the_permissions_it_has() {
    let network = network();
    let beyond = Some(ProfileRefusal::BeyondOwn(Permission::Cataloguing));
    let myself = network.south_manager;
    let cataloguer = network.account(network.head, "south-cataloguer", network.cataloguers);
    network.limit(cataloguer, &[network.south]);
    let own = || Reach::Only([network.south].into());
    for command in takeovers(cataloguer, network.desks, own()) {
        let asked = format!("{command:?}");
        assert_eq!(network.refused(command), beyond, "{asked}");
    }
    let (staff, profile) = (myself, network.cataloguers);
    assert_eq!(
        network.refused(ProfileCommand::Give { staff, profile }),
        beyond
    );
    assert!(matches!(
        network.open(myself, "new", network.cataloguers),
        Err(ProfileError::Refused(ProfileRefusal::BeyondOwn(_)))
    ));
    assert_eq!(
        network.refused(save(None, "Everything", CATALOGUER)),
        beyond
    );
    assert_eq!(
        network.refused(save(Some(network.cataloguers), "Emptied", DESK)),
        beyond
    );
    assert_eq!(network.refused(ProfileCommand::Remove(profile)), beyond);
    assert_eq!(network.refused(save(None, "South desk", DESK)), None);
    // A profile that somebody of another branch follows changes that account too.
    network.account(network.head, "north-desk", network.desks);
    assert_eq!(
        network.refused(save(Some(network.desks), "Desk", &DESK[..1])),
        Some(ProfileRefusal::BeyondReach)
    );
    // Its own password is its own.
    assert_eq!(
        network.refused(ProfileCommand::ChangeOwnPassword {
            staff: myself,
            password_hash: "new".to_owned()
        }),
        None
    );
}

#[test]
fn the_manager_of_one_branch_opens_no_other_account_by_the_institution_s_login() {
    let network = network();
    let links = |staff| {
        let digest = InvitationDigest::of("secret");
        let until = jiff::Timestamp::UNIX_EPOCH;
        let invite = LinkCommand::Invite {
            staff,
            digest,
            until,
        };
        [invite, LinkCommand::TakeBack(staff)]
            .map(|command| network.store.change_link(network.south_manager, command))
    };
    let refused = |why| [Err(LinkError::Refused(why)); 2];
    let north = network.account(network.head, "north-desk", network.desks);
    network.limit(north, &[network.north]);
    assert_eq!(links(north), refused(LinkRefusal::BeyondReach));
    let cataloguer = network.account(network.head, "south-cataloguer", network.cataloguers);
    network.limit(cataloguer, &[network.south]);
    let beyond = LinkRefusal::BeyondOwn(Permission::Cataloguing);
    assert_eq!(links(cataloguer), refused(beyond));
    let desk = network.account(network.south_manager, "south-desk", network.desks);
    assert_eq!(links(desk), [Ok(()); 2]);
}

#[test]
fn the_manager_of_one_branch_takes_no_second_factor_from_another() {
    let network = network();
    let remove = |staff| {
        let command = SecondFactorCommand::Remove(staff);
        let by = Some(network.south_manager);
        network.store.change_second_factor(by, command)
    };
    let refused = |why| Err(SecondFactorError::Refused(why));
    let north = network.account(network.head, "north-desk", network.desks);
    network.limit(north, &[network.north]);
    assert_eq!(remove(north), refused(SecondFactorRefusal::BeyondReach));
    let cataloguer = network.account(network.head, "south-cataloguer", network.cataloguers);
    network.limit(cataloguer, &[network.south]);
    let beyond = SecondFactorRefusal::BeyondOwn(Permission::Cataloguing);
    assert_eq!(remove(cataloguer), refused(beyond));
    // One of its own branch it may, and is only told that there is nothing to take away.
    let desk = network.account(network.south_manager, "south-desk", network.desks);
    assert_eq!(remove(desk), refused(SecondFactorRefusal::NotOn));
}

#[test]
fn the_manager_of_one_branch_opens_systems_and_makes_keys_within_it() {
    // Here alone: it has a `change` too, as the profiles do.
    use elzevir_app::system_accounts::SystemAccounts;

    let network = network();
    let module = ModuleCommand::Switch {
        module: Module::StaffApi,
        on: true,
        row_version: 0,
    };
    network.store.change_module(StaffId(0), module).unwrap();
    let described = || Described {
        purpose: Words::new("Registers who enrolled").unwrap(),
        responsible: Words::new("IT office").unwrap(),
        networks: Vec::new(),
    };
    let open = |by, login: &str, profile, branches: &[BranchId]| {
        let command = SystemAccountCommand::Open {
            login: login.to_owned(),
            described: described(),
            profile,
            reach: match branches {
                [] => Reach::Everywhere,
                _ => Reach::Only(branches.iter().copied().collect()),
            },
        };
        SystemAccounts::change(&network.store, by, command)
    };
    let refused = |why| Err(SystemAccountError::Refused(why));
    let (south, north) = (network.south, network.north);
    let (head, manager) = (network.head, network.south_manager);
    let reach = || SystemAccountRefusal::Account(ProfileRefusal::BeyondReach);
    let own = || SystemAccountRefusal::Account(ProfileRefusal::BeyondOwn(Permission::Cataloguing));
    for beyond in [&[][..], &[north], &[south, north]] {
        assert_eq!(
            open(manager, "academic", network.desks, beyond),
            refused(reach())
        );
    }
    let cataloguers = open(manager, "academic", network.cataloguers, &[south]);
    assert_eq!(cataloguers, refused(own()));

    let changes = |staff: StaffId| {
        let key = NewKey {
            identifier: format!("elz-{}", staff.0),
            secret_hash: "0".repeat(64),
            made_on: jiff::civil::date(2026, 12, 31),
            until: jiff::civil::date(2027, 12, 31),
        };
        let identifier = key.identifier.clone();
        [
            SystemAccountCommand::Describe {
                staff,
                row_version: 1,
                described: described(),
            },
            SystemAccountCommand::AddKey { staff, key },
            SystemAccountCommand::EndKey { staff, identifier },
        ]
        .map(|command| SystemAccounts::change(&network.store, manager, command))
    };
    let elsewhere = open(head, "north-gate", network.desks, &[north]).unwrap();
    assert_eq!(changes(elsewhere), [(); 3].map(|()| refused(reach())));
    let stronger = open(head, "south-catalogue", network.cataloguers, &[south]).unwrap();
    assert_eq!(changes(stronger), [(); 3].map(|()| refused(own())));
    let mine = open(manager, "south-gate", network.desks, &[south]).unwrap();
    assert_eq!(changes(mine), [Ok(mine), Ok(mine), Ok(mine)]);
}

#[test]
fn the_manager_of_one_branch_grants_the_reports_of_that_branch_alone() {
    let network = network();
    let desk = network.account(network.south_manager, "south-desk", network.desks);
    let grant = |by, login: &str, branch| network.store.set_report_branch(by, login, branch, true);
    let beyond = Err(ProfileError::Refused(ProfileRefusal::BeyondReach));
    grant(network.south_manager, "south-desk", network.south).unwrap();
    assert_eq!(
        grant(network.south_manager, "south-desk", network.north),
        beyond
    );
    assert_eq!(grant(network.south_manager, "head", network.south), beyond);
    grant(network.head, "south-desk", network.north).unwrap();
    assert!(network.store.report_branches(desk).unwrap().is_some());
}
