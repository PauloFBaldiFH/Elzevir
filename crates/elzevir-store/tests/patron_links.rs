// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of the institution's login is which patron
//! (docs/specs/operations/institutional-login.md, section 5).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{Choice, ChoiceValue, CirculationSettingsCommand};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::sign_in_providers::{
    Arrival, FindBy, PatronLinkError, PatronLinkRefusal, PatronLinks, PatronOffer, ProviderCommand,
    ProviderEntry, ProviderError, ProviderOutput, ProviderProblem, ProviderRefusal, SecretState,
    SignInProvider, SignInProviders,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;

const NOW: Timestamp = Timestamp::UNIX_EPOCH;
const NOBODY: Result<PatronId, PatronLinkError> =
    Err(PatronLinkError::Refused(PatronLinkRefusal::NotFound));

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    keeper: StaffId,
    branch: BranchId,
    category: PatronCategoryId,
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

/// What a person brings from the provider.
#[derive(Clone, Copy, Default)]
struct Brings<'a> {
    number: Option<&'a str>,
    email: Option<&'a str>,
}

const fn number(number: &str) -> Brings<'_> {
    Brings {
        number: Some(number),
        email: None,
    }
}

const fn email(email: &str) -> Brings<'_> {
    Brings {
        number: None,
        email: Some(email),
    }
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let done = |command| store.submit(command).unwrap().wait().unwrap();
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) =
            done(WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }))
        else {
            panic!("no branch");
        };
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = done(
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Estudante".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let keeper = account(
            &store,
            "keeper",
            &[
                Permission::StaffInterface,
                Permission::StaffAccounts,
                Permission::System,
            ],
        );
        Self {
            dir,
            store,
            keeper,
            branch,
            category,
        }
    }

    fn patron(&self, card: &str, id: Option<&str>, emails: [Option<&str>; 2]) -> PatronId {
        let [email, second_email] = emails.map(|email| email.map(str::to_owned));
        let fields = PatronFields {
            cardnumber: card.to_owned(),
            surname: format!("Fictícia {card}"),
            first_name: None,
            preferred_name: None,
            second_email,
            external_id: id.map(str::to_owned),
            cpf: None,
            date_of_birth: None,
            email,
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        match self.does(PatronCommand::Add(Box::new(fields))) {
            PatronOutput::Added(patron) => patron,
            other => panic!("not added: {other:?}"),
        }
    }

    fn does(&self, command: PatronCommand) -> PatronOutput {
        let command = WriteCommand::Patrons(command);
        match self.store.submit(command).unwrap().wait().unwrap() {
            WriteOutput::Patrons(output) => output,
            other => panic!("not of a patron: {other:?}"),
        }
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
        self.changes(ProviderCommand::Add(Box::new(entry))).unwrap();
        self.one(name)
    }

    fn one(&self, name: &str) -> SignInProvider {
        let mut providers = self.store.providers().unwrap().into_iter();
        providers.find(|one| one.entry.name == name).unwrap()
    }

    fn changes(&self, command: ProviderCommand) -> Result<ProviderOutput, ProviderError> {
        self.store.change_provider(Some(self.keeper), command, None)
    }

    fn tests(&self, name: &str) {
        let one = self.one(name);
        self.changes(ProviderCommand::Tested {
            id: one.id,
            row_version: one.row_version,
            at: NOW,
        })
        .unwrap();
    }

    fn offer(&self, name: &str, offer: Option<PatronOffer>) -> Result<(), ProviderError> {
        let one = self.one(name);
        self.changes(ProviderCommand::OfferToPatrons {
            id: one.id,
            row_version: one.row_version,
            offer,
        })
        .map(drop)
    }

    /// Registers a provider that finds the patrons by `find_by`.
    fn offers(&self, name: &str, find_by: FindBy) -> SignInProvider {
        self.registers(name);
        self.tests(name);
        self.offer(name, Some(by(find_by))).unwrap();
        self.one(name)
    }

    /// Who enters when the person `subject` of `provider` comes with what it `brings`.
    fn enters(
        &self,
        provider: &SignInProvider,
        subject: &str,
        brings: Brings<'_>,
    ) -> Result<PatronId, PatronLinkError> {
        self.store
            .sign_in(Arrival {
                provider: provider.named(),
                offer: provider.for_patrons.clone().unwrap(),
                subject: subject.to_owned(),
                number: brings.number.map(str::to_owned),
                verified_email: brings.email.map(str::to_owned),
                at: NOW,
            })
            .map(|identity| identity.id)
    }

    fn links_of(&self, patron: PatronId) -> Vec<String> {
        let links = self.store.of_patron(patron).unwrap();
        links.into_iter().map(|link| link.provider.name).collect()
    }
}

fn by(find_by: FindBy) -> PatronOffer {
    PatronOffer {
        find_by,
        field: (find_by != FindBy::Email).then(|| "matricula".to_owned()),
    }
}

#[test]
fn a_provider_is_offered_to_the_patrons_after_its_test_and_with_the_field_it_needs() {
    let library = Library::new();
    library.registers("University");
    let refused = |refusal| Err(ProviderError::Refused(refusal));
    let offer = |offer| library.offer("University", offer);
    let untested = refused(ProviderRefusal::NotTested);
    assert_eq!(offer(Some(by(FindBy::ExternalId))), untested);
    library.tests("University");
    let nameless = PatronOffer {
        find_by: FindBy::CardNumber,
        field: None,
    };
    let unnamed = refused(ProviderRefusal::Invalid(ProviderProblem::PatronField));
    assert_eq!(offer(Some(nameless)), unnamed);
    offer(Some(by(FindBy::ExternalId))).unwrap();
    let one = library.one("University");
    assert!(one.signs_patrons_in() && !one.signs_staff_in());
    assert_eq!(one.for_patrons, Some(by(FindBy::ExternalId)));
    offer(Some(by(FindBy::Email))).unwrap();
    let one = library.one("University");
    assert_eq!(one.for_patrons, Some(by(FindBy::Email)));
    offer(None).unwrap();
    assert!(!library.one("University").signs_patrons_in());
    let patron = library.patron("1", Some("2026001"), [Some("ana@example.edu"), None]);
    let gone = Err(PatronLinkRefusal::ProviderChanged.into());
    assert_eq!(library.enters(&one, "a", email("ana@example.edu")), gone);
    assert_eq!(library.links_of(patron), [""; 0]);
}

#[test]
fn the_first_sign_in_finds_the_record_and_then_only_the_link_is_read() {
    let library = Library::new();
    let ana = library.patron("1", Some("2026001"), [None, None]);
    let rui = library.patron("2026001", None, [None, None]);
    let by_id = library.offers("University", FindBy::ExternalId);
    let by_card = library.offers("Cards", FindBy::CardNumber);
    assert_eq!(library.enters(&by_id, "a", Brings::default()), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number(" ")), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number("1")), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number("2026001")), Ok(ana));
    assert_eq!(library.enters(&by_card, "a", number("2026001")), Ok(rui));
    // A number that changed there, or that somebody else has now, opens the same record.
    assert_eq!(library.enters(&by_id, "a", number("another")), Ok(ana));
    assert_eq!(library.enters(&by_id, "a", Brings::default()), Ok(ana));
    // And another person with the number of Ana finds nobody.
    assert_eq!(library.enters(&by_id, "b", number("2026001")), NOBODY);
    assert_eq!(library.links_of(ana), ["University"]);
    assert_eq!(library.store.patrons_at(by_id.id), Ok(1));
    assert_eq!(library.store.found_by(FindBy::ExternalId), Ok(1));
    assert_eq!(library.store.found_by(FindBy::CardNumber), Ok(2));
    assert_eq!(library.store.found_by(FindBy::Email), Ok(0));
    // Whoever was at the provider while the field changed brought what was in the other.
    let other = PatronOffer {
        field: Some("numero".to_owned()),
        ..by(FindBy::ExternalId)
    };
    library.offer("University", Some(other)).unwrap();
    library.patron("5", Some("2026005"), [None, None]);
    let changed = Err(PatronLinkRefusal::ProviderChanged.into());
    assert_eq!(library.enters(&by_id, "e", number("2026005")), changed);
}

#[test]
fn an_email_finds_somebody_only_when_nobody_else_has_it() {
    let library = Library::new();
    let ana = library.patron("1", None, [Some("Ana@Example.edu"), None]);
    let rui = library.patron("2", None, [None, Some("rui@example.edu")]);
    library.patron("3", None, [Some("casa@example.edu"), None]);
    library.patron("4", None, [None, Some("casa@example.edu")]);
    let provider = library.offers("University", FindBy::Email);
    let enters = |subject, address| library.enters(&provider, subject, email(address));
    assert_eq!(enters("a", "ana@example.edu"), Ok(ana));
    assert_eq!(enters("r", "RUI@example.edu"), Ok(rui));
    assert_eq!(enters("c", "casa@example.edu"), NOBODY);
    // The address of whoever left is given to somebody else, who opens no record.
    assert_eq!(enters("new", "ana@example.edu"), NOBODY);
}

#[test]
fn undoing_a_link_lets_the_next_sign_in_look_again() {
    let library = Library::new();
    let ana = library.patron("1", Some("2026001"), [None, None]);
    let provider = library.offers("University", FindBy::ExternalId);
    let sees = |login, more: &[Permission]| {
        let permissions = [&[Permission::StaffInterface], more].concat();
        account(&library.store, login, &permissions)
    };
    let desk = sees("desk", &[Permission::OperateDesk]);
    let edits = sees("edits", &[Permission::EditPatrons]);
    let undo = |staff| library.store.unlink(staff, ana, provider.named());
    library.enters(&provider, "a", number("2026001")).unwrap();
    assert_eq!(undo(Some(desk)), Err(PatronLinkError::Denied));
    assert_eq!(library.links_of(ana), ["University"]);
    undo(Some(edits)).unwrap();
    assert_eq!(library.links_of(ana), [""; 0]);
    assert_eq!(library.enters(&provider, "b", number("2026001")), Ok(ana));
    // The patron undoes their own; once more is as was asked.
    undo(None).unwrap();
    undo(None).unwrap();
    assert_eq!(library.enters(&provider, "a", Brings::default()), NOBODY);
}

#[test]
fn the_links_follow_the_record_and_the_provider() {
    let library = Library::new();
    let ana = library.patron("1", Some("2026001"), [None, None]);
    let twice = library.patron("2", Some("2026002"), [None, None]);
    let gone = library.patron("3", Some("2026003"), [None, None]);
    let provider = library.offers("University", FindBy::ExternalId);
    for (subject, id) in [("a", "2026001"), ("b", "2026002"), ("c", "2026003")] {
        library.enters(&provider, subject, number(id)).unwrap();
    }
    // The address and the client of a provider with people do not change.
    let mut entry = provider.entry.clone();
    entry.client_id = "another".to_owned();
    let edited = library.changes(ProviderCommand::Edit {
        id: provider.id,
        row_version: provider.row_version,
        entry: Box::new(entry),
    });
    assert_eq!(edited, Err(ProviderRefusal::Linked(3).into()));

    let merge = elzevir_app::patron_enrolment::EnrolmentCommand::Merge {
        keeper: ana,
        cardnumber: "2".to_owned(),
        today: date(2026, 12, 1),
    };
    library.does(PatronCommand::Enrolment(merge));
    assert_eq!(library.enters(&provider, "b", Brings::default()), Ok(ana));
    assert_eq!(library.links_of(ana), ["University"]);
    assert_eq!(library.links_of(twice), [""; 0]);

    library.does(PatronCommand::Anonymize(gone));
    assert_eq!(library.links_of(gone), [""; 0]);
    assert_eq!(library.enters(&provider, "c", number("2026003")), NOBODY);

    // The log keeps who, where and when, and never the number of the person there.
    let db = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let logged: Vec<String> = db
        .prepare("SELECT command FROM audit_log WHERE kind = 'patrons.link_sign_in' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(logged, [r#"{"provider":"University"}"#; 3]);

    let one = library.one("University");
    library
        .changes(ProviderCommand::Remove {
            id: one.id,
            row_version: one.row_version,
        })
        .unwrap();
    assert_eq!(library.links_of(ana), [""; 0]);
}

#[test]
fn a_linked_patron_enters_only_by_it_when_the_library_says_so() {
    let library = Library::new();
    let ana = library.patron("1", Some("2026001"), [None, None]);
    let rui = library.patron("2", Some("2026002"), [None, None]);
    let provider = library.offers("University", FindBy::ExternalId);
    library.enters(&provider, "a", number("2026001")).unwrap();
    let instead = |patron| library.store.instead_of_password(patron).unwrap();
    assert_eq!(instead(ana), []);
    // To the patrons it needs no emergency account: the desk serves who cannot enter.
    let values = vec![(
        Choice(ChoiceKey::PatronsByInstitutionOnly),
        ChoiceValue::Boolean(true),
    )];
    let command =
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values });
    library.store.submit(command).unwrap().wait().unwrap();
    assert_eq!(instead(ana), [provider.id]);
    assert_eq!(instead(rui), []);
    // Asking who somebody is links nobody.
    let known = |subject| library.store.known(provider.id, subject).unwrap();
    assert_eq!(known("a").map(|patron| patron.id), Some(ana));
    assert_eq!(known("b"), None);

    let only_way = Err(PatronLinkRefusal::OnlyWay.into());
    assert_eq!(library.store.unlink(None, ana, provider.named()), only_way);
    let edits = account(
        &library.store,
        "edits",
        &[Permission::StaffInterface, Permission::EditPatrons],
    );
    library
        .store
        .unlink(Some(edits), ana, provider.named())
        .unwrap();
    assert_eq!(instead(ana), []);
}
