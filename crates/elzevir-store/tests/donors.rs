// SPDX-License-Identifier: GPL-3.0-or-later
//! The donors of the library (docs/specs/acquisitions/gifts.md, items 1 to 14; evolution
//! roadmap item W3-23), with fictitious people.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::donors::{
    DonorChangeRefusal, DonorCommand, DonorEdit, DonorId, DonorName, DonorOutput, DonorQuery,
    Donors, DonorsError, StoredIdentity,
};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory, Retention,
};
use elzevir_app::staff::StaffId;
use elzevir_data::personal_data::Movement;
use elzevir_domain::acquisitions::donor::{Donor, DonorForm, DonorKind};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

const REGISTERED: Date = date(2026, 1, 10);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let central = NamedCode {
            table: CodeTable::Branch,
            code: "B1".to_owned(),
            name: "Central".to_owned(),
        };
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                central,
            ])))
            .unwrap()
            .wait()
            .unwrap();
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let mut library = Self {
            dir,
            store,
            branch,
            category: PatronCategoryId(0),
        };
        let created = library.patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        }));
        let Ok(PatronOutput::CategoryChanged(Some(category))) = created else {
            panic!("no category");
        };
        library.category = category;
        library
    }

    fn patrons(&self, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
        let done = self.store.submit(WriteCommand::Patrons(command)).unwrap();
        match done.wait() {
            Ok(WriteOutput::Patrons(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn patron(&self, cardnumber: &str) -> PatronId {
        let added = self.patrons(PatronCommand::Add(Box::new(PatronFields {
            external_id: None,
            cardnumber: cardnumber.to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            preferred_name: Some("Zilda".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: Some("zebedeu@example.org".to_owned()),
            second_email: None,
            phone: None,
            mobile_number: None,
            address: Some("Rua das Acácias, 1".to_owned()),
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 1),
            expires: Some(date(2099, 1, 1)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        })));
        let Ok(PatronOutput::Added(patron)) = added else {
            panic!("no patron");
        };
        patron
    }

    fn change(&self, command: DonorCommand) -> Result<DonorOutput, DonorChangeRefusal> {
        match self.store.change_donor(StaffId(0), command) {
            Ok(output) => Ok(output),
            Err(DonorsError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("unexpected {other:?}"),
        }
    }

    fn add(&self, donor: Donor) -> Result<DonorId, DonorChangeRefusal> {
        self.change(DonorCommand::Add {
            donor,
            same_name: false,
            today: REGISTERED,
        })
        .map(DonorOutput::donor)
    }

    fn identity(&self, id: DonorId) -> StoredIdentity {
        self.store.donor(id).unwrap().unwrap().identity
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// Everything the audit log holds, as one text.
    fn log(&self) -> String {
        self.connection()
            .query_row(
                "SELECT group_concat(kind || command) FROM audit_log WHERE kind LIKE 'gifts.%'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}

fn named(kind: DonorKind, name: &str) -> Donor {
    DonorForm {
        kind,
        name: name.to_owned(),
        address: "Rua Fictícia, 1".to_owned(),
        email: "doacao@example.org".to_owned(),
        phone: "1133330000".to_owned(),
        notes: "Traz às segundas".to_owned(),
        ..DonorForm::default()
    }
    .checked()
    .unwrap()
}

fn cardholder(cardnumber: &str) -> Donor {
    DonorForm {
        cardnumber: cardnumber.to_owned(),
        notes: "Prefere a sala infantil".to_owned(),
        ..DonorForm::default()
    }
    .checked()
    .unwrap()
}

#[test]
fn a_donor_is_registered_changed_erased_and_deleted_and_the_log_names_nobody() {
    let library = Library::open();
    let ana = library
        .add(named(DonorKind::Person, "Ana Fictícia"))
        .unwrap();
    let edit = |row_version, name| DonorCommand::Edit {
        id: ana,
        row_version,
        donor: DonorEdit::Whole(named(DonorKind::Person, name)),
        same_name: false,
    };
    library.change(edit(1, "Ana Maria Fictícia")).unwrap();
    assert_eq!(
        library.change(edit(1, "Ana")),
        Err(DonorChangeRefusal::Stale)
    );
    let StoredIdentity::Own(details) = library.identity(ana) else {
        panic!("not her own");
    };
    assert_eq!(details.name, "Ana Maria Fictícia");
    assert_eq!(details.phone, "1133330000");

    let erase = |row_version| DonorCommand::Erase {
        id: ana,
        row_version,
    };
    assert_eq!(library.change(erase(2)), Ok(DonorOutput::Erased(ana)));
    let erased = library.store.donor(ana).unwrap().unwrap();
    assert_eq!(erased.identity, StoredIdentity::Erased(DonorKind::Person));
    assert_eq!((erased.notes.as_str(), erased.created_on), ("", REGISTERED));
    // Nothing brings it back, and there is nothing to erase again.
    assert_eq!(
        library.change(edit(3, "Ana")),
        Err(DonorChangeRefusal::Erased)
    );
    assert_eq!(library.change(erase(3)), Err(DonorChangeRefusal::Erased));

    let delete = || DonorCommand::Delete {
        id: ana,
        row_version: 3,
    };
    assert_eq!(library.change(delete()), Ok(DonorOutput::Deleted(ana)));
    assert_eq!(
        library.change(delete()),
        Err(DonorChangeRefusal::Unknown(ana))
    );
    assert_eq!(library.store.donor(ana).unwrap(), None);

    let log = library.log();
    for kind in ["add", "edit", "erase", "delete"] {
        assert!(log.contains(&format!("gifts.{kind}_donor")), "{log}");
    }
    for value in ["Ana", "Fict", "example.org", "1133330000", "segundas"] {
        assert!(!log.contains(value), "{value}: {log}");
    }
    // Every step is in the donor's own History, the first too, whose number the command
    // did not know.
    let lines: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM audit_entities WHERE entity_kind = ?1 AND entity_id = ?2",
            [AuditEntity::Donor.number(), ana.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(lines, 4);
    // A number is not used twice, so that History is never another donor's.
    let next = library.add(named(DonorKind::Person, "Bia Fictícia"));
    assert_eq!(next, Ok(DonorId(ana.0 + 1)));
}

#[test]
fn a_second_donor_with_the_name_needs_a_yes() {
    let library = Library::open();
    let first = library
        .add(named(DonorKind::Person, "Ágata Fictícia"))
        .unwrap();
    let again = || named(DonorKind::Person, "agata ficticia");
    assert_eq!(
        library.add(again()),
        Err(DonorChangeRefusal::SameName(first))
    );
    // An institution may be named after a person.
    library
        .add(named(DonorKind::Institution, "Ágata Fictícia"))
        .unwrap();
    let anyway = library.change(DonorCommand::Add {
        donor: again(),
        same_name: true,
        today: REGISTERED,
    });
    assert!(anyway.is_ok());
    // Saving the first again is not a second one.
    let edit = DonorCommand::Edit {
        id: first,
        row_version: 1,
        donor: DonorEdit::Whole(named(DonorKind::Person, "Ágata Fictícia")),
        same_name: true,
    };
    assert!(library.change(edit).is_ok());
}

#[test]
fn a_patron_is_a_donor_by_the_link_alone() {
    let library = Library::open();
    let patron = library.patron("FIC100");
    assert_eq!(
        library.add(cardholder("FIC999")),
        Err(DonorChangeRefusal::NoCardholder)
    );
    let donor = library.add(cardholder("FIC100")).unwrap();
    assert_eq!(
        library.add(cardholder("FIC100")),
        Err(DonorChangeRefusal::AlreadyDonor(donor))
    );
    let copied: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM donors
             WHERE coalesce(name, address, email, phone) IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(copied, 0, "nothing of the record is copied");
    let StoredIdentity::Patron { details, .. } = library.identity(donor) else {
        panic!("not a patron");
    };
    assert_eq!(details.name, "Zilda Quintanilha");
    assert_eq!(details.address, "Rua das Acácias, 1");

    // Only who may see patrons reads the name in the list, or finds the donor by it.
    let list = |names_for, text: &str| {
        let query = DonorQuery {
            text: text.to_owned(),
            names_for,
            page: 0,
        };
        let page = library.store.donors(&query).unwrap();
        page.lines
            .into_iter()
            .map(|line| line.name)
            .collect::<Vec<_>>()
    };
    let known = DonorName::Known("Zilda Quintanilha".to_owned());
    assert_eq!(list(Some(StaffId(0)), "quintan"), [known]);
    assert_eq!(list(None, ""), [DonorName::Patron]);
    assert_eq!(list(None, "quintan"), []);

    // Who may not see patrons still keeps the notes.
    let notes = |id| DonorCommand::Edit {
        id,
        row_version: 1,
        donor: DonorEdit::Notes("Mudou o dia".to_owned()),
        same_name: false,
    };
    assert!(library.change(notes(donor)).is_ok());
    let ana = library.add(named(DonorKind::Person, "Ana")).unwrap();
    assert_eq!(
        library.change(notes(ana)),
        Err(DonorChangeRefusal::NotAPatron)
    );

    // The record is not deleted as a mistake, and anonymizing it leaves a donor nobody is.
    assert_eq!(library.store.movement(patron).unwrap(), [Movement::Donor]);
    let copy = library.store.export(patron).unwrap().unwrap().to_string();
    assert!(copy.contains("Mudou o dia"), "{copy}");
    library.patrons(PatronCommand::Anonymize(patron)).unwrap();
    assert_eq!(
        library.identity(donor),
        StoredIdentity::Erased(DonorKind::Person)
    );
    assert_eq!(library.store.donor(donor).unwrap().unwrap().notes, "");
}

#[test]
fn merging_two_patrons_leaves_one_donor() {
    let library = Library::open();
    let merge = |keeper, cardnumber: &str| {
        library
            .patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
                keeper,
                cardnumber: cardnumber.to_owned(),
                today: date(2026, 12, 22),
            }))
            .unwrap();
    };
    let (kept, twin, third) = (
        library.patron("FIC1"),
        library.patron("FIC2"),
        library.patron("FIC3"),
    );
    // Only the record that goes is a donor: the link follows the person.
    let donor = library.add(cardholder("FIC2")).unwrap();
    merge(kept, "FIC2");
    let whose = |donor| match library.identity(donor) {
        StoredIdentity::Patron { patron, .. } => patron,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(whose(donor), kept);
    // Both are: the donor of the record kept stays.
    let other = library.add(cardholder("FIC3")).unwrap();
    merge(kept, "FIC3");
    assert_eq!(whose(donor), kept);
    assert_eq!(library.store.donor(other).unwrap(), None);
    assert_ne!(twin, third);
}

#[test]
fn retention_erases_only_people_past_the_period() {
    let library = Library::open();
    library.patron("FIC100");
    let ana = library.add(named(DonorKind::Person, "Ana")).unwrap();
    let school = library
        .add(named(DonorKind::Institution, "Escola Fictícia"))
        .unwrap();
    let patron = library.add(cardholder("FIC100")).unwrap();
    let recent = library
        .change(DonorCommand::Add {
            donor: named(DonorKind::Person, "Bia"),
            same_name: false,
            today: date(2026, 1, 11),
        })
        .unwrap()
        .donor();
    let retain = |today, donor_days| {
        let applied = library.patrons(PatronCommand::ApplyRetention {
            today,
            retention: Retention {
                donor_days,
                ..Retention::default()
            },
        });
        let Ok(PatronOutput::RetentionApplied(applied)) = applied else {
            panic!("no retention");
        };
        applied.donors
    };
    assert_eq!(retain(date(2027, 1, 9), None), 0);
    assert_eq!(retain(date(2027, 1, 10), Some(365)), 0);
    assert_eq!(retain(date(2027, 1, 11), Some(365)), 1);
    assert_eq!(
        library.identity(ana),
        StoredIdentity::Erased(DonorKind::Person)
    );
    assert!(matches!(library.identity(school), StoredIdentity::Own(_)));
    assert!(matches!(library.identity(recent), StoredIdentity::Own(_)));
    assert!(matches!(
        library.identity(patron),
        StoredIdentity::Patron { .. }
    ));
}
