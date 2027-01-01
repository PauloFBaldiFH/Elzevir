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
    CategoryChange, PatronCommand, PatronDesk as _, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::self_registration::SelfRegistrations as _;
use elzevir_app::sign_in_providers::{
    Arrival, Brings, FindBy, Names, Newcomers, PatronLinkError, PatronLinkRefusal, PatronLinks,
    PatronOffer, ProviderCommand, ProviderEntry, ProviderError, ProviderOutput, ProviderProblem,
    ProviderRefusal, SecretState, SignInProvider, SignInProviders,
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
struct Came<'a> {
    number: Option<&'a str>,
    email: Option<&'a str>,
    /// The surname and the given name.
    names: Option<(&'a str, &'a str)>,
}

const fn number(number: &str) -> Came<'_> {
    Came {
        number: Some(number),
        email: None,
        names: None,
    }
}

const fn email(email: &str) -> Came<'_> {
    Came {
        number: None,
        email: Some(email),
        names: None,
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

    /// Who enters when the person `subject` of `provider` comes with what `came`.
    fn enters(
        &self,
        provider: &SignInProvider,
        subject: &str,
        came: Came<'_>,
    ) -> Result<PatronId, PatronLinkError> {
        self.store
            .sign_in(Arrival {
                provider: provider.named(),
                offer: provider.for_patrons.clone().unwrap(),
                subject: subject.to_owned(),
                number: came.number.map(str::to_owned),
                verified_email: came.email.map(str::to_owned),
                names: came.names.map(|(surname, first_name)| Names::Apart {
                    surname: surname.to_owned(),
                    first_name: first_name.to_owned(),
                }),
                at: NOW,
                waiting: self.store.waiting_category().unwrap(),
                today: date(2026, 12, 31),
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
        newcomers: Newcomers::Refuse,
        brings: Brings::default(),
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
        field: None,
        ..by(FindBy::CardNumber)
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
    assert_eq!(library.enters(&by_id, "a", Came::default()), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number(" ")), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number("1")), NOBODY);
    assert_eq!(library.enters(&by_id, "a", number("2026001")), Ok(ana));
    assert_eq!(library.enters(&by_card, "a", number("2026001")), Ok(rui));
    // A number that changed there, or that somebody else has now, opens the same record.
    assert_eq!(library.enters(&by_id, "a", number("another")), Ok(ana));
    assert_eq!(library.enters(&by_id, "a", Came::default()), Ok(ana));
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
    assert_eq!(library.enters(&provider, "a", Came::default()), NOBODY);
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
    assert_eq!(library.enters(&provider, "b", Came::default()), Ok(ana));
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

/// The person of the tests of a record that is made: the number `id`, called Ana Nova.
fn newcomer<'a>(id: &'a str, email: Option<&'a str>) -> Came<'a> {
    Came {
        number: Some(id),
        email,
        names: Some(("Nova", "Ana")),
    }
}

impl Library {
    /// Offers `name` by `find_by` with what it does with `newcomers` and what it `brings`.
    fn chooses(
        &self,
        name: &str,
        find_by: FindBy,
        (newcomers, brings): (Newcomers, Brings),
    ) -> SignInProvider {
        let offer = PatronOffer {
            newcomers,
            brings,
            ..by(find_by)
        };
        self.offer(name, Some(offer)).unwrap();
        self.one(name)
    }

    fn at_once(&self) -> (Newcomers, Brings) {
        let (branch, category) = (self.branch, self.category);
        (Newcomers::Register { branch, category }, Brings::default())
    }

    fn fields(&self, patron: PatronId) -> PatronFields {
        self.store.patron(patron).unwrap().unwrap().fields
    }

    fn count(&self) -> u32 {
        self.store.found_by(FindBy::CardNumber).unwrap()
    }
}

#[test]
fn who_has_no_record_is_registered_at_once_where_the_library_says_so() {
    let library = Library::new();
    library.patron("41", Some("2026000"), [None, None]);
    let refuses = library.offers("University", FindBy::ExternalId);
    let came = newcomer("2026001", Some("ana@example.edu"));
    assert_eq!(library.enters(&refuses, "a", came), NOBODY);
    assert_eq!(library.count(), 1);

    let by_id = library.chooses("University", FindBy::ExternalId, library.at_once());
    // Nothing is made of who has no name or no number.
    assert_eq!(library.enters(&by_id, "a", number("2026001")), NOBODY);
    let numberless = Came {
        number: None,
        ..came
    };
    assert_eq!(library.enters(&by_id, "a", numberless), NOBODY);
    let ana = library.enters(&by_id, "a", came).unwrap();
    assert_eq!(library.enters(&by_id, "a", came), Ok(ana));
    assert_eq!(library.count(), 2);
    let fields = library.fields(ana);
    assert_eq!(
        (fields.surname.as_str(), fields.first_name.as_deref()),
        ("Nova", Some("Ana"))
    );
    assert_eq!(fields.cardnumber, "42");
    assert_eq!(fields.external_id.as_deref(), Some("2026001"));
    assert_eq!(fields.email.as_deref(), Some("ana@example.edu"));
    assert_eq!(fields.enrolled, date(2026, 12, 31));
    assert_eq!(fields.expires, Some(date(2027, 12, 31)));

    // The same names with another number there are of somebody else.
    let other = library
        .enters(&by_id, "b", newcomer("2026002", None))
        .unwrap();
    assert_ne!(other, ana);
    // A record without a number may be of the person, and so may one of the same number.
    let library_card = library.patron("90", None, [None, None]);
    let same_names = Came {
        number: Some("2026003"),
        email: None,
        names: Some(("Fictícia 90", "Rui")),
    };
    assert_eq!(library.enters(&by_id, "c", same_names), NOBODY);
    assert_eq!(
        library.enters(&by_id, "c", newcomer("2026001", None)),
        NOBODY
    );
    assert_eq!(library.links_of(library_card), [""; 0]);
    assert_eq!(library.count(), 4);

    // The number of a card is the card of the new record, and what cannot be one makes none.
    library.registers("Cards");
    library.tests("Cards");
    let by_card = library.chooses("Cards", FindBy::CardNumber, library.at_once());
    let long = "7".repeat(300);
    let came = |card| Came {
        names: Some(("Outra", "Bia")),
        ..number(card)
    };
    assert_eq!(library.enters(&by_card, "d", came(&long)), NOBODY);
    let bia = library.enters(&by_card, "d", came("B-77")).unwrap();
    let fields = library.fields(bia);
    assert_eq!(
        (fields.cardnumber.as_str(), fields.external_id),
        ("B-77", None)
    );
}

#[test]
fn a_registration_waits_only_while_a_category_is_marked_for_it() {
    let library = Library::new();
    library.registers("University");
    library.tests("University");
    let asks = Newcomers::Ask {
        branch: library.branch,
    };
    let provider = library.chooses("University", FindBy::Email, (asks, Brings::default()));
    let came = Came {
        email: Some("ana@example.edu"),
        names: Some(("Nova", "Ana")),
        number: None,
    };
    assert_eq!(library.enters(&provider, "a", came), NOBODY);
    let PatronOutput::CategoryChanged(Some(waits)) =
        library.does(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Espera".to_owned(),
            enrolment: Enrolment::Months(1),
        }))
    else {
        panic!("no category");
    };
    library.does(PatronCommand::ChangeCategory(CategoryChange::SetWaiting {
        category: waits,
        waits: true,
    }));
    let ana = library.enters(&provider, "a", came).unwrap();
    assert_eq!(library.fields(ana).category, waits);
    let waiting = library
        .store
        .waiting_patrons(library.keeper, waits, 0)
        .unwrap();
    assert_eq!(waiting.total, 1);
    // Without a checked e-mail there is nothing to find, or to register, the person by next
    // time but the link: the record is made all the same.
    let rui = Came {
        email: None,
        names: Some(("Novo", "Rui")),
        number: None,
    };
    let rui = library.enters(&provider, "b", rui).unwrap();
    assert_eq!(library.fields(rui).email, None);
}

#[test]
fn a_place_that_a_provider_names_is_not_deleted_nor_made_up() {
    use elzevir_app::commands::WriteRefusal;
    use elzevir_app::patrons::PatronRefusal;
    use elzevir_store::CommandFailed;

    let library = Library::new();
    library.registers("University");
    library.tests("University");
    let PatronOutput::CategoryChanged(Some(category)) =
        library.does(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Externo".to_owned(),
            enrolment: Enrolment::Months(1),
        }))
    else {
        panic!("no category");
    };
    let to = |branch, category| {
        let offer = PatronOffer {
            newcomers: Newcomers::Register { branch, category },
            ..by(FindBy::Email)
        };
        library.offer("University", Some(offer))
    };
    let gone = ProviderRefusal::Invalid(ProviderProblem::NewcomerPlace);
    let gone = Err(ProviderError::Refused(gone));
    assert_eq!(to(BranchId(99), category), gone);
    assert_eq!(to(library.branch, PatronCategoryId(99)), gone);
    to(library.branch, category).unwrap();
    let delete = PatronCommand::ChangeCategory(CategoryChange::Delete(category));
    let delete = || {
        let sent = library.store.submit(WriteCommand::Patrons(delete.clone()));
        sent.unwrap().wait()
    };
    assert!(matches!(
        delete(),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::CategoryInUse
        )))
    ));
    library
        .offer("University", Some(by(FindBy::Email)))
        .unwrap();
    delete().unwrap();
}

#[test]
fn each_sign_in_brings_only_what_the_library_ticked() {
    let library = Library::new();
    library.registers("University");
    library.tests("University");
    let ana = library.patron("1", Some("2026001"), [Some("old@example.edu"), None]);
    let came = newcomer("2026001", Some("new@example.edu"));
    let brings = |names, email| {
        let choice = (Newcomers::Refuse, Brings { names, email });
        library.chooses("University", FindBy::ExternalId, choice)
    };
    let on_file = || {
        let fields = library.fields(ana);
        (fields.surname, fields.first_name, fields.email)
    };
    let text = |text: &str| Some(text.to_owned());
    let before = on_file();
    // The first sign-in links; from the next one on, what is ticked comes.
    assert_eq!(library.enters(&brings(false, false), "a", came), Ok(ana));
    assert_eq!(library.enters(&brings(false, false), "a", came), Ok(ana));
    assert_eq!(on_file(), before);
    assert_eq!(library.enters(&brings(false, true), "a", came), Ok(ana));
    assert_eq!(on_file(), (before.0, None, text("new@example.edu")));
    let both = brings(true, true);
    assert_eq!(library.enters(&both, "a", number("2026001")), Ok(ana));
    assert_eq!(on_file().2, text("new@example.edu"));
    assert_eq!(library.enters(&both, "a", came), Ok(ana));
    let after = ("Nova".to_owned(), text("Ana"), text("new@example.edu"));
    assert_eq!(on_file(), after);
    // What the rules refuse stays as it was, and the person enters.
    let long = "x".repeat(5_000);
    let refused = Came {
        names: Some((&long, "Ana")),
        ..came
    };
    assert_eq!(library.enters(&both, "a", refused), Ok(ana));
    assert_eq!(on_file(), after);
}
