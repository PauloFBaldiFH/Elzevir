// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution's login is which staff account
//! (docs/specs/operations/institutional-login.md, section 4).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsRefusal,
    CirculationSettingsStore, Impact,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::sign_in_providers::{
    INVITATION_LASTS, InvitationDigest, LinkCommand, LinkError, LinkRefusal, LinkedBy,
    ProviderCommand, ProviderEntry, ProviderError, ProviderId, ProviderOutput, ProviderRefusal,
    SecretState, SignInProvider, SignInProviders, StaffLinks,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, StaffProfiles};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const NOW: Timestamp = Timestamp::UNIX_EPOCH;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Keeps the accounts and the system.
    keeper: StaffId,
    /// Keeps the accounts alone.
    clerk: StaffId,
    /// Works at the desk.
    desk: StaffId,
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
    /// A library that offers one provider to the staff.
    fn new() -> (Self, SignInProvider) {
        use Permission::{StaffAccounts, StaffInterface, System};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let library = Self {
            keeper: account(&store, "keeper", &[StaffInterface, StaffAccounts, System]),
            clerk: account(&store, "clerk", &[StaffInterface, StaffAccounts]),
            desk: account(&store, "desk", &[StaffInterface]),
            _dir: dir,
            store,
        };
        let provider = library.offers("University");
        (library, provider)
    }

    fn changes(&self, command: ProviderCommand) -> Result<ProviderOutput, ProviderError> {
        self.store.change_provider(Some(self.keeper), command, None)
    }

    fn registers(&self, name: &str) -> SignInProvider {
        let entry = ProviderEntry {
            name: name.to_owned(),
            issuer: "https://login.example.edu".to_owned(),
            client_id: name.to_owned(),
            domains: Vec::new(),
            own_network: false,
            secret: SecretState::Kept("0a".to_owned()),
        };
        match self.changes(ProviderCommand::Add(Box::new(entry))).unwrap() {
            ProviderOutput::Saved { id, .. } => self.one(id),
            ProviderOutput::Removed => panic!("nothing was removed"),
        }
    }

    fn offers(&self, name: &str) -> SignInProvider {
        let new = self.registers(name);
        let (id, row_version) = (new.id, new.row_version);
        self.changes(ProviderCommand::Tested {
            id,
            row_version,
            at: NOW,
        })
        .unwrap();
        self.offer(&new, true).unwrap();
        self.one(id)
    }

    fn offer(
        &self,
        provider: &SignInProvider,
        offered: bool,
    ) -> Result<ProviderOutput, ProviderError> {
        self.changes(ProviderCommand::OfferToStaff {
            id: provider.id,
            row_version: provider.row_version,
            offered,
        })
    }

    fn one(&self, id: ProviderId) -> SignInProvider {
        let mut providers = self.store.providers().unwrap().into_iter();
        providers.find(|provider| provider.id == id).unwrap()
    }

    fn links(
        &self,
        staff: StaffId,
        provider: &SignInProvider,
        subject: &str,
        by: LinkedBy,
    ) -> Result<(), LinkError> {
        self.store.change_link(
            staff,
            LinkCommand::Link {
                staff,
                provider: provider.named(),
                subject: subject.to_owned(),
                by,
                at: NOW,
            },
        )
    }

    fn invites(&self, by: StaffId, staff: StaffId, secret: &str) -> Result<(), LinkError> {
        self.store.change_link(
            by,
            LinkCommand::Invite {
                staff,
                digest: InvitationDigest::of(secret),
                until: NOW + INVITATION_LASTS,
            },
        )
    }

    fn linked(&self, provider: &SignInProvider, subject: &str) -> Option<StaffId> {
        let found = self.store.linked(provider.id, subject).unwrap();
        found.map(|account| account.id)
    }
}

fn invitation(secret: &str) -> LinkedBy {
    LinkedBy::Invitation(InvitationDigest::of(secret))
}

fn refused(why: LinkRefusal) -> Result<(), LinkError> {
    Err(LinkError::Refused(why))
}

#[test]
fn a_provider_is_offered_after_its_test_and_while_the_test_holds() {
    let (library, university) = Library::new();
    assert!(university.signs_staff_in());
    let untested = library.registers("Another");
    assert_eq!(
        library.offer(&untested, true),
        Err(ProviderError::Refused(ProviderRefusal::NotTested))
    );
    // A change that takes the test away hides it, and the offer is still there.
    let mut entry = university.entry.clone();
    entry.own_network = true;
    library
        .changes(ProviderCommand::Edit {
            id: university.id,
            row_version: university.row_version,
            entry: Box::new(entry),
        })
        .unwrap();
    let changed = library.one(university.id);
    assert!(changed.for_staff && !changed.signs_staff_in());
    assert_eq!(
        library.links(library.desk, &changed, "f3a1", LinkedBy::Themselves),
        refused(LinkRefusal::ProviderChanged)
    );
    library.offer(&changed, false).unwrap();
    assert!(!library.one(university.id).for_staff);
}

#[test]
fn a_person_is_of_one_account_and_an_account_has_one_person_at_each_provider() {
    let (library, university) = Library::new();
    let own = || LinkedBy::Themselves;
    assert_eq!(library.linked(&university, "f3a1"), None);
    library
        .links(library.desk, &university, "f3a1", own())
        .unwrap();
    assert_eq!(library.linked(&university, "f3a1"), Some(library.desk));
    // The same again changes nothing.
    library
        .links(library.desk, &university, "f3a1", own())
        .unwrap();
    assert_eq!(
        library.links(library.clerk, &university, "f3a1", own()),
        refused(LinkRefusal::PersonTaken)
    );
    assert_eq!(
        library.links(library.desk, &university, "b7c2", own()),
        refused(LinkRefusal::AccountTaken)
    );
    // At another provider the same number is another person.
    let city = library.offers("City");
    assert_eq!(library.linked(&city, "f3a1"), None);
    library.links(library.clerk, &city, "f3a1", own()).unwrap();
    assert_eq!(library.linked(&city, "f3a1"), Some(library.clerk));
    let links = library.store.of_account(library.desk, NOW).unwrap();
    let since: Vec<_> = links
        .providers
        .iter()
        .map(|one| (one.provider.name.as_str(), one.linked_at))
        .collect();
    assert_eq!(since, [("City", None), ("University", Some(NOW))]);
}

#[test]
fn nobody_links_or_unlinks_the_account_of_another() {
    let (library, university) = Library::new();
    library
        .links(library.desk, &university, "f3a1", LinkedBy::Themselves)
        .unwrap();
    let staff = library.desk;
    let provider = university.named();
    let link = LinkCommand::Link {
        staff: library.keeper,
        provider: provider.clone(),
        subject: "b7c2".to_owned(),
        by: LinkedBy::Themselves,
        at: NOW,
    };
    // Not even by whoever keeps the accounts: they invite.
    for by in [library.desk, library.clerk] {
        let sent = library.store.change_link(by, link.clone());
        assert_eq!(sent, Err(LinkError::Denied));
    }
    let unlink_own = LinkCommand::UnlinkOwn {
        staff,
        provider: provider.clone(),
    };
    let sent = library.store.change_link(library.clerk, unlink_own.clone());
    assert_eq!(sent, Err(LinkError::Denied));
    let unlink = LinkCommand::Unlink { staff, provider };
    let sent = library.store.change_link(library.desk, unlink.clone());
    assert_eq!(sent, Err(LinkError::Denied));
    library.store.change_link(library.clerk, unlink).unwrap();
    assert_eq!(library.linked(&university, "f3a1"), None);
    library.store.change_link(library.desk, unlink_own).unwrap();
}

#[test]
fn an_invitation_is_of_one_account_and_one_use_and_ends_in_seven_days() {
    let (library, university) = Library::new();
    let (clerk, desk) = (library.clerk, library.desk);
    assert_eq!(library.invites(desk, desk, "s1"), Err(LinkError::Denied));
    library.invites(clerk, desk, "s1").unwrap();
    library.invites(clerk, desk, "s2").unwrap();
    let of = |secret: &str, at| {
        let digest = InvitationDigest::of(secret);
        library.store.invited(&digest, at).unwrap()
    };
    // The second took the place of the first.
    assert_eq!(of("s1", NOW), None);
    assert_eq!(of("s2", NOW), Some((desk, "desk".to_owned())));
    assert_eq!(of("s2", NOW + INVITATION_LASTS), None);
    let ended = || refused(LinkRefusal::InvitationEnded);
    for (staff, secret) in [(desk, "s1"), (clerk, "s2")] {
        let linked = library.links(staff, &university, "f3a1", invitation(secret));
        assert_eq!(linked, ended());
    }
    library
        .links(desk, &university, "f3a1", invitation("s2"))
        .unwrap();
    assert_eq!(library.linked(&university, "f3a1"), Some(desk));
    let again = library.links(desk, &university, "f3a1", invitation("s2"));
    assert_eq!(again, ended());

    library.invites(clerk, desk, "s3").unwrap();
    library
        .store
        .change_link(clerk, LinkCommand::TakeBack(desk))
        .unwrap();
    assert_eq!(of("s3", NOW), None);
}

#[test]
fn a_disabled_account_is_not_invited_and_loses_its_invitation() {
    let (library, university) = Library::new();
    let (keeper, desk) = (library.keeper, library.desk);
    library
        .links(desk, &university, "f3a1", LinkedBy::Themselves)
        .unwrap();
    library.invites(keeper, desk, "s1").unwrap();
    let set = |active| {
        let command = ProfileCommand::SetActive {
            staff: desk,
            active,
        };
        StaffProfiles::change(&library.store, keeper, command).unwrap();
    };
    set(false);
    assert_eq!(
        library.invites(keeper, desk, "s2"),
        refused(LinkRefusal::NoAccount)
    );
    // The link stays, and the account says itself that it is disabled.
    let account = library
        .store
        .linked(university.id, "f3a1")
        .unwrap()
        .unwrap();
    assert!(account.admitted().is_err());
    set(true);
    let digest = InvitationDigest::of("s1");
    assert_eq!(library.store.invited(&digest, NOW).unwrap(), None);
}

#[test]
fn who_administers_the_system_is_invited_only_by_an_equal() {
    let (library, university) = Library::new();
    let (keeper, clerk) = (library.keeper, library.clerk);
    let guarded = || refused(LinkRefusal::SystemProtected);
    assert_eq!(library.invites(clerk, keeper, "s1"), guarded());
    library
        .links(keeper, &university, "f3a1", LinkedBy::Themselves)
        .unwrap();
    let unlink = LinkCommand::Unlink {
        staff: keeper,
        provider: university.named(),
    };
    assert_eq!(library.store.change_link(clerk, unlink), guarded());
    library.invites(keeper, keeper, "s1").unwrap();
}

#[test]
fn a_provider_with_people_keeps_its_address_and_takes_the_links_when_it_goes() {
    let (library, university) = Library::new();
    library
        .links(library.desk, &university, "f3a1", LinkedBy::Themselves)
        .unwrap();
    assert_eq!(library.store.linked_at(university.id), Ok(1));
    let edit = |change: fn(&mut ProviderEntry)| {
        let mut entry = university.entry.clone();
        change(&mut entry);
        library.changes(ProviderCommand::Edit {
            id: university.id,
            row_version: library.one(university.id).row_version,
            entry: Box::new(entry),
        })
    };
    for change in [
        (|entry| entry.issuer.push_str(".br")) as fn(&mut ProviderEntry),
        |entry| entry.client_id.push('2'),
    ] {
        assert_eq!(
            edit(change),
            Err(ProviderError::Refused(ProviderRefusal::Linked(1)))
        );
    }
    edit(|entry| entry.name.push_str(" of the city")).unwrap();
    // A page opened before the new name says that it changed.
    assert_eq!(
        library.links(library.clerk, &university, "b7c2", LinkedBy::Themselves),
        refused(LinkRefusal::ProviderChanged)
    );
    let now = library.one(university.id);
    library
        .changes(ProviderCommand::Remove {
            id: now.id,
            row_version: now.row_version,
        })
        .unwrap();
    assert_eq!(library.linked(&university, "f3a1"), None);
    let links = library.store.of_account(library.desk, NOW).unwrap();
    assert!(links.providers.is_empty());
}

impl Library {
    /// Accepts nothing but the institution's sign-in from who is linked, or takes it back.
    fn only(&self, on: bool) -> Result<(), CirculationSettingsRefusal> {
        let choice = ChoiceKey::StaffByInstitutionOnly;
        let save = CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(on),
            row_version: self.store.rows().unwrap().version(choice),
            reason: None,
        };
        let command = WriteCommand::CirculationSettings(save);
        let sent = self.store.submit_as(self.keeper.0, command).unwrap();
        match sent.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => {
                Err(refusal)
            }
            Err(other) => panic!("{other:?}"),
        }
    }

    fn marks(&self, staff: StaffId) {
        let mark = ProfileCommand::SetEmergency {
            staff,
            emergency: true,
        };
        StaffProfiles::change(&self.store, self.keeper, mark).unwrap();
    }

    fn instead(&self, staff: StaffId) -> Vec<ProviderId> {
        self.store.instead_of_password(staff).unwrap()
    }
}

#[test]
fn who_is_linked_enters_only_by_it_when_the_library_says_so() {
    let (library, university) = Library::new();
    let (desk, clerk) = (library.desk, library.clerk);
    library
        .links(desk, &university, "ana", LinkedBy::Themselves)
        .unwrap();
    // Without a way back in, it cannot be turned on.
    let no_way = CirculationSettingsRefusal::NoEmergencyAccess;
    assert_eq!(library.only(true), Err(no_way));
    library.marks(library.keeper);
    let keeper = library.keeper;
    library
        .links(keeper, &university, "eva", LinkedBy::Themselves)
        .unwrap();
    assert_eq!(library.instead(desk), []);
    let choice = ChoiceKey::StaffByInstitutionOnly;
    let today = NOW.to_zoned(jiff::tz::TimeZone::UTC);
    let impact = library
        .store
        .impact(choice, ChoiceValue::Boolean(true), &today)
        .unwrap();
    assert_eq!(impact, Some(Impact::PasswordsNoLongerOpen { passwords: 1 }));

    library.only(true).unwrap();
    assert_eq!(library.instead(desk), [university.id]);
    // The emergency account keeps its password, and so does who is linked to nobody.
    assert_eq!(library.instead(keeper), []);
    assert_eq!(library.instead(clerk), []);

    // Their only way in is not undone by them, who would go back to the password.
    let provider = university.named();
    let own = LinkCommand::UnlinkOwn {
        staff: desk,
        provider: provider.clone(),
    };
    let only_way = refused(LinkRefusal::OnlyWay);
    assert_eq!(library.store.change_link(desk, own.clone()), only_way);
    // With another way, one of the two is.
    let another = library.offers("Another");
    library
        .links(desk, &another, "ana", LinkedBy::Themselves)
        .unwrap();
    library.store.change_link(desk, own).unwrap();
    assert_eq!(library.instead(desk), [another.id]);

    // A provider that nobody enters by takes no password away.
    library.offer(&another, false).unwrap();
    assert_eq!(library.instead(desk), []);
    library.offer(&library.one(another.id), true).unwrap();
    assert_eq!(library.instead(desk), [another.id]);
    library.only(false).unwrap();
    assert_eq!(library.instead(desk), []);
}

#[test]
fn a_choice_that_came_without_an_emergency_account_takes_no_password_away() {
    let (library, university) = Library::new();
    let desk = library.desk;
    library
        .links(desk, &university, "ana", LinkedBy::Themselves)
        .unwrap();
    // As the switch from Koha brings it, which asks nothing.
    let values = vec![(
        Choice(ChoiceKey::StaffByInstitutionOnly),
        ChoiceValue::Boolean(true),
    )];
    let command =
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values });
    library.store.submit(command).unwrap().wait().unwrap();
    assert_eq!(library.instead(desk), []);
    library.marks(library.keeper);
    assert_eq!(library.instead(desk), [university.id]);
}
