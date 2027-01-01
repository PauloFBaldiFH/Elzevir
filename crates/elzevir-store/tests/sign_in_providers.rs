// SPDX-License-Identifier: GPL-3.0-or-later
//! The providers of the institution's login
//! (docs/specs/operations/institutional-login.md, section 1 and item 13).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::sign_in_providers::{
    MAX_PROVIDERS, ProviderCommand, ProviderEntry, ProviderError, ProviderId, ProviderOutput,
    ProviderProblem, ProviderRefusal, SecretState, SignInProvider, SignInProviders,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::TrailReader;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    keeper: StaffId,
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

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let both = [
            Permission::StaffInterface,
            Permission::StaffAccounts,
            Permission::System,
        ];
        let keeper = account(&store, "keeper", &both);
        Self {
            _dir: dir,
            store,
            keeper,
        }
    }

    fn change(&self, command: ProviderCommand) -> Result<ProviderOutput, ProviderRefusal> {
        match self.store.change_provider(Some(self.keeper), command, None) {
            Ok(output) => Ok(output),
            Err(ProviderError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    fn add(&self, entry: ProviderEntry) -> Result<ProviderId, ProviderRefusal> {
        match self.change(ProviderCommand::Add(Box::new(entry)))? {
            ProviderOutput::Saved { id, .. } => Ok(id),
            ProviderOutput::Removed => panic!("nothing was removed"),
        }
    }

    fn edit(
        &self,
        before: &SignInProvider,
        change: impl FnOnce(&mut ProviderEntry),
    ) -> Result<SignInProvider, ProviderRefusal> {
        let mut entry = before.entry.clone();
        change(&mut entry);
        self.change(ProviderCommand::Edit {
            id: before.id,
            row_version: before.row_version,
            entry: Box::new(entry),
        })?;
        Ok(self.one(before.id))
    }

    fn one(&self, id: ProviderId) -> SignInProvider {
        let mut providers = self.store.providers().unwrap().into_iter();
        providers.find(|provider| provider.id == id).unwrap()
    }
}

fn entry(name: &str, client: &str) -> ProviderEntry {
    ProviderEntry {
        name: name.to_owned(),
        issuer: "https://login.example.edu".to_owned(),
        client_id: client.to_owned(),
        domains: Vec::new(),
        own_network: false,
        secret: SecretState::Kept("0a".to_owned()),
    }
}

#[test]
fn it_takes_both_permissions() {
    let library = Library::new();
    for (login, one) in [
        ("accounts", Permission::StaffAccounts),
        ("system", Permission::System),
    ] {
        let staff = account(&library.store, login, &[Permission::StaffInterface, one]);
        let add = ProviderCommand::Add(Box::new(entry("One", "a")));
        let refused = library.store.change_provider(Some(staff), add, None);
        assert_eq!(refused, Err(ProviderError::Denied), "{login}");
    }
    assert!(library.store.providers().unwrap().is_empty());
}

#[test]
fn names_and_clients_are_of_one_and_numbers_are_never_used_again() {
    let library = Library::new();
    let first = library.add(entry("One", "a")).unwrap();
    assert_eq!(
        library.add(entry(" ONE ", "b")),
        Err(ProviderRefusal::NameTaken)
    );
    assert_eq!(
        library.add(entry("Two", "a")),
        Err(ProviderRefusal::ClientTaken)
    );
    let mut without_domain = entry("Google", "g");
    without_domain.issuer = "https://accounts.google.com".to_owned();
    assert_eq!(
        library.add(without_domain),
        Err(ProviderRefusal::Invalid(ProviderProblem::DomainNeeded))
    );
    for number in 1..MAX_PROVIDERS {
        let name = format!("Other {number}");
        library.add(entry(&name, &name.replace(' ', "-"))).unwrap();
    }
    assert_eq!(library.add(entry("Six", "f")), Err(ProviderRefusal::Full));

    let last = library
        .store
        .providers()
        .unwrap()
        .iter()
        .map(|provider| provider.id.0)
        .max()
        .unwrap();
    for id in [last, first.0] {
        let id = ProviderId(id);
        let remove = |row_version| library.change(ProviderCommand::Remove { id, row_version });
        assert_eq!(remove(9), Err(ProviderRefusal::Stale { current: 1 }));
        assert_eq!(remove(1), Ok(ProviderOutput::Removed));
        assert_eq!(remove(1), Err(ProviderRefusal::Gone));
    }
    assert!(library.add(entry("New", "n")).unwrap().0 > last);
}

#[test]
fn a_test_counts_until_people_are_proved_in_another_way() {
    let library = Library::new();
    let id = library.add(entry("One", "a")).unwrap();
    let at: Timestamp = "2026-12-31T12:00:00Z".parse().unwrap();
    let test = |row_version| {
        library.change(ProviderCommand::Tested {
            id,
            row_version,
            at,
        })
    };
    test(1).unwrap();
    let tested = library.one(id);
    // A page open meanwhile may still save: the version is the same.
    assert_eq!((tested.row_version, tested.tested_at), (1, Some(at)));
    let renamed = library
        .edit(&tested, |entry| entry.name = "University".to_owned())
        .unwrap();
    assert_eq!((renamed.row_version, renamed.tested_at), (2, Some(at)));
    // A test that began before the change does not count.
    assert_eq!(test(1), Err(ProviderRefusal::Stale { current: 2 }));

    let changes: [fn(&mut ProviderEntry); 4] = [
        |entry| entry.client_id = "b".to_owned(),
        |entry| entry.issuer = "https://other.example.edu".to_owned(),
        |entry| entry.own_network = true,
        |entry| entry.secret = SecretState::Kept("0b".to_owned()),
    ];
    for alter in changes {
        test(library.one(id).row_version).unwrap();
        let after = library.edit(&library.one(id), alter).unwrap();
        assert_eq!(after.tested_at, None, "{after:?}");
    }

    let trail = library
        .store
        .trail(
            elzevir_app::audit_entities::AuditEntity::SignInProvider,
            id.0,
            0,
            50,
        )
        .unwrap();
    assert_eq!(trail.total, 1 + 5 + 5, "{trail:?}");
    let logged = format!("{trail:?}");
    assert!(logged.contains("sign_in.provider_tested"));
}
