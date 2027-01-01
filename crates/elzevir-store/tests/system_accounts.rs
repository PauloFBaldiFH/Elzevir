// SPDX-License-Identifier: GPL-3.0-or-later
//! The accounts of other systems (docs/specs/operations/staff-api.md): what each change keeps,
//! who may make it, and what opens nothing.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::{PatronCommand, Retention};
use elzevir_app::staff::{Permission, StaffDirectory, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileRefusal, Reach, StaffProfiles,
};
use elzevir_app::system_accounts::{
    Call, Described, NewKey, SystemAccountCommand, SystemAccountError, SystemAccountRefusal,
    SystemAccounts, SystemKeyId, Words,
};
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::{Timestamp, ToSpan as _};

const TODAY: Date = date(2027, 1, 10);
const NOW: Timestamp = Timestamp::UNIX_EPOCH;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Keeps the accounts and the system.
    keeper: StaffId,
    /// Keeps the accounts alone.
    clerk: StaffId,
    /// A profile for the other systems.
    systems: ProfileId,
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let create = WriteCommand::Staff(StaffCommand::Create {
        login: login.to_owned(),
        password_hash: "not a hash".to_owned(),
        permissions: permissions.iter().copied().collect(),
    });
    match store.submit(create).unwrap().wait().unwrap() {
        WriteOutput::StaffCreated(id) => id,
        other => panic!("expected an account, got {other:?}"),
    }
}

fn described(networks: &str) -> Described {
    Described {
        purpose: Words::new("Registers who enrolled").unwrap(),
        responsible: Words::new("IT office").unwrap(),
        networks: networks
            .split_whitespace()
            .map(|one| one.parse().unwrap())
            .collect(),
    }
}

fn key(identifier: &str, until: Date) -> NewKey {
    NewKey {
        identifier: identifier.to_owned(),
        secret_hash: "0".repeat(64),
        made_on: TODAY,
        until,
    }
}

impl Library {
    fn new() -> Self {
        use Permission::{EditPatrons, SeePatrons, StaffAccounts, StaffInterface, System};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let keeper = account(&store, "keeper", &[StaffInterface, StaffAccounts, System]);
        let clerk = account(&store, "clerk", &[StaffInterface, StaffAccounts]);
        let module = ModuleCommand::Switch {
            module: Module::StaffApi,
            on: true,
            row_version: 0,
        };
        store.change_module(StaffId(0), module).unwrap();
        let mut library = Self {
            dir,
            store,
            keeper,
            clerk,
            systems: ProfileId(0),
        };
        library.systems = library.profile("Systems", [SeePatrons, EditPatrons].into());
        library
    }

    fn profile(&self, name: &str, permissions: BTreeSet<Permission>) -> ProfileId {
        let save = ProfileCommand::Save {
            profile: None,
            name: ProfileName::new(name).unwrap(),
            permissions,
            second_factor: None,
            read: None,
        };
        StaffProfiles::change(&self.store, self.keeper, save).unwrap();
        let profiles = self.store.profiles().unwrap();
        let found = profiles.iter().find(|one| one.name == name);
        found.unwrap().id
    }

    fn changes(
        &self,
        actor: StaffId,
        command: SystemAccountCommand,
    ) -> Result<StaffId, SystemAccountRefusal> {
        match SystemAccounts::change(&self.store, actor, command) {
            Ok(staff) => Ok(staff),
            Err(SystemAccountError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn opens(
        &self,
        actor: StaffId,
        login: &str,
        profile: ProfileId,
    ) -> Result<StaffId, SystemAccountRefusal> {
        let open = SystemAccountCommand::Open {
            login: login.to_owned(),
            described: described("192.0.2.0/24"),
            profile,
            reach: Reach::Everywhere,
        };
        self.changes(actor, open)
    }

    fn adds(&self, staff: StaffId, key: NewKey) -> Result<StaffId, SystemAccountRefusal> {
        self.changes(self.clerk, SystemAccountCommand::AddKey { staff, key })
    }

    fn profile_change(&self, command: ProfileCommand) -> Result<(), ProfileRefusal> {
        match StaffProfiles::change(&self.store, self.keeper, command) {
            Ok(_) => Ok(()),
            Err(ProfileError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn calls(&self, caller: Option<(StaffId, SystemKeyId)>, at: Timestamp, status: u16) {
        let call = Call {
            at,
            caller,
            origin: Some("192.0.2.7".parse().unwrap()),
            method: "GET".to_owned(),
            path: "/api/v1/staff/account".to_owned(),
            status,
            took_ms: 3,
            patrons: Vec::new(),
            busy_before: 0,
        };
        self.store.record(call).unwrap();
    }

    fn count(&self, table: &str) -> i64 {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let sql = format!("SELECT count(*) FROM {table}");
        db.query_row(&sql, [], |row| row.get(0)).unwrap()
    }
}

#[test]
fn an_account_of_another_system_is_no_account_of_a_person() {
    let library = Library::new();
    let academic = library
        .opens(library.clerk, "academic", library.systems)
        .unwrap();
    let accounts = library.store.accounts(TODAY).unwrap();
    let [kept] = accounts.as_slice() else {
        panic!("{accounts:?}");
    };
    assert_eq!((kept.id, kept.active), (academic, true));
    assert_eq!(kept.described, described("192.0.2.0/24"));
    assert_eq!(
        kept.permissions,
        [Permission::SeePatrons, Permission::EditPatrons].into()
    );
    assert!(library.store.by_login("academic").unwrap().is_none());
    let people = library.store.members().unwrap();
    assert!(people.iter().all(|person| person.login != "academic"));

    // Neither a password nor the access of an emergency makes it one.
    for command in [
        ProfileCommand::SetPassword {
            staff: academic,
            password_hash: "a hash".to_owned(),
        },
        ProfileCommand::SetEmergency {
            staff: academic,
            emergency: true,
        },
    ] {
        assert_eq!(
            library.profile_change(command),
            Err(ProfileRefusal::OfASystem)
        );
    }
    // Its name is one of an account all the same.
    assert!(matches!(
        library.opens(library.clerk, "keeper", library.systems),
        Err(SystemAccountRefusal::Account(ProfileRefusal::LoginTaken(_)))
    ));
    // And a person's account has no key.
    assert_eq!(
        library.adds(library.keeper, key("elz-1", date(2027, 4, 10))),
        Err(SystemAccountRefusal::UnknownAccount)
    );
}

#[test]
fn a_key_opens_until_it_ends_and_an_account_has_two() {
    let library = Library::new();
    let academic = library
        .opens(library.clerk, "academic", library.systems)
        .unwrap();
    let last = date(2027, 4, 10);
    library.adds(academic, key("elz-1", last)).unwrap();
    library.adds(academic, key("elz-2", last)).unwrap();
    assert_eq!(
        library.adds(academic, key("elz-3", last)),
        Err(SystemAccountRefusal::ManyKeys)
    );
    let holder = library.store.holder("elz-1", TODAY).unwrap().unwrap();
    let who = (holder.staff, holder.key);
    let caller = |today| library.store.caller(who.0, who.1, today).unwrap();
    assert_eq!(caller(TODAY).unwrap().login, "academic");
    // On its day it no longer opens.
    assert!(caller(last.yesterday().unwrap()).is_some());
    assert!(caller(last).is_none());
    assert!(library.store.holder("elz-1", last).unwrap().is_none());

    // Disabled, nothing opens, and the permissions of its profile count at once.
    let set = |active| ProfileCommand::SetActive {
        staff: academic,
        active,
    };
    library.profile_change(set(false)).unwrap();
    assert!(caller(TODAY).is_none());
    library.profile_change(set(true)).unwrap();
    let fewer = library.profile("Fewer", [Permission::SeePatrons].into());
    let give = ProfileCommand::Give {
        staff: academic,
        profile: fewer,
    };
    library.profile_change(give).unwrap();
    assert_eq!(
        caller(TODAY).unwrap().permissions,
        [Permission::SeePatrons].into()
    );
    let reach = Reach::Only([BranchId(1)].into());
    let narrow = ProfileCommand::SetReach {
        staff: academic,
        reach,
    };
    // There is no such branch here.
    library.profile_change(narrow).unwrap_err();

    let end = |identifier: &str| SystemAccountCommand::EndKey {
        staff: academic,
        identifier: identifier.to_owned(),
    };
    library.changes(library.clerk, end("elz-1")).unwrap();
    assert!(caller(TODAY).is_none());
    assert_eq!(
        library.changes(library.clerk, end("elz-1")),
        Err(SystemAccountRefusal::UnknownKey)
    );
    library.adds(academic, key("elz-3", last)).unwrap();
}

#[test]
fn two_changes_of_the_same_account_do_not_run_over_each_other() {
    let library = Library::new();
    let academic = library
        .opens(library.clerk, "academic", library.systems)
        .unwrap();
    let describe = |row_version| SystemAccountCommand::Describe {
        staff: academic,
        row_version,
        described: described(""),
    };
    library.changes(library.clerk, describe(1)).unwrap();
    assert_eq!(
        library.changes(library.keeper, describe(1)),
        Err(SystemAccountRefusal::Changed)
    );
    let accounts = library.store.accounts(TODAY).unwrap();
    assert_eq!(accounts.first().unwrap().row_version, 2);
    assert!(accounts.first().unwrap().described.networks.is_empty());
}

#[test]
fn a_call_is_kept_apart_from_the_history_and_a_refused_one_uses_no_key() {
    let library = Library::new();
    let academic = library
        .opens(library.clerk, "academic", library.systems)
        .unwrap();
    library
        .adds(academic, key("elz-1", date(2027, 4, 10)))
        .unwrap();
    let who = library.store.holder("elz-1", TODAY).unwrap().unwrap().key;
    let logged = library.count("audit_log");
    library.calls(None, NOW, 401);
    library.calls(Some((academic, who)), NOW, 401);
    let used = || {
        let accounts = library.store.accounts(TODAY).unwrap();
        let account = accounts.into_iter().next().unwrap();
        account.keys.first().unwrap().last_used
    };
    assert_eq!(used(), None);
    let later = NOW + 1.minute();
    library.calls(Some((academic, who)), later, 200);
    assert_eq!(used(), Some(later));
    assert_eq!(library.count("audit_log"), logged);
    assert_eq!(library.count("system_calls"), 3);

    let all = library.store.calls(academic, false, 1).unwrap();
    assert_eq!(all.total, 2);
    let statuses: Vec<u16> = all.lines.iter().map(|line| line.call.status).collect();
    assert_eq!(statuses, [200, 401], "the last one comes first");
    assert_eq!(all.lines.first().unwrap().key.as_deref(), Some("elz-1"));
    let refused = library.store.calls(academic, true, 1).unwrap();
    assert_eq!((refused.total, refused.lines.len()), (1, 1));

    // Kept for longer than any calendar goes back, they stay; then for 90 days.
    let tomorrow = TODAY.tomorrow().unwrap();
    for (today, days, kept) in [(TODAY, u32::MAX, 3), (tomorrow, 90, 0)] {
        rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "UPDATE technical_settings SET staff_api_call_days = ?1",
                [days],
            )
            .unwrap();
        let run = WriteCommand::Patrons(PatronCommand::ApplyRetention {
            today,
            retention: Retention::default(),
        });
        library.store.submit(run).unwrap().wait().unwrap();
        assert_eq!(library.count("system_calls"), kept);
    }
}
