// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing an enrolment and replacing a card through the real store
//! (docs/specs/circulation/patrons.md, items 27 to 31).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronQuery,
    PatronRefusal, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, EnrolmentRenewalBase, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

const TODAY: Date = date(2026, 12, 5);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    year: PatronCategoryId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn write(library: &Library, command: EnrolmentCommand) -> Result<EnrolmentOutput, PatronRefusal> {
    let result = library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::Enrolment(command)))
        .unwrap()
        .wait();
    match result {
        Ok(WriteOutput::Patrons(PatronOutput::Enrolment(output))) => Ok(output),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn category(store: &ElzevirStore, name: &str, enrolment: Enrolment) -> PatronCategoryId {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment,
        })),
    ) else {
        panic!("no category");
    };
    category
}

fn add(library: &Library, cardnumber: &str, category: PatronCategoryId, expires: Date) -> PatronId {
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: cardnumber.to_owned(),
            surname: "Ávila".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: library.branch,
            category,
            enrolled: date(2025, 3, 31),
            expires: Some(expires),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    patron
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let year = category(&store, "Adulto", Enrolment::Months(12));
    Library {
        dir,
        store,
        branch,
        year,
    }
}

fn database(library: &Library) -> Connection {
    Connection::open(library.dir.path().join("elzevir.db")).unwrap()
}

fn audit_lines(library: &Library, kind: &str) -> i64 {
    database(library)
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = ?1",
            [kind],
            |row| row.get(0),
        )
        .unwrap()
}

fn renew(
    library: &Library,
    patron: PatronId,
    base: EnrolmentRenewalBase,
) -> Result<Date, PatronRefusal> {
    write(
        library,
        EnrolmentCommand::Renew {
            patron,
            today: TODAY,
            base,
        },
    )
    .map(|output| match output {
        EnrolmentOutput::Renewed { expires, .. } => expires,
        other => panic!("{other:?}"),
    })
}

#[test]
fn the_enrolment_renews_from_its_base() {
    let library = library();
    let ahead = add(&library, "1", library.year, date(2027, 3, 31));
    assert_eq!(
        renew(&library, ahead, EnrolmentRenewalBase::Now),
        Ok(date(2027, 12, 5))
    );
    // From the expiry just written, 5 December 2027.
    assert_eq!(
        renew(&library, ahead, EnrolmentRenewalBase::Expiry),
        Ok(date(2028, 12, 5))
    );
    let behind = add(&library, "2", library.year, date(2026, 1, 31));
    assert_eq!(
        renew(&library, behind, EnrolmentRenewalBase::Combination),
        Ok(date(2027, 12, 5))
    );
    let patron = library.store.patron(behind).unwrap().unwrap();
    assert_eq!(patron.fields.expires, Some(date(2027, 12, 5)));
    let fixed = category(
        &library.store,
        "Escolar",
        Enrolment::Until(date(2027, 6, 30)),
    );
    let pupil = add(&library, "3", fixed, date(2026, 6, 30));
    assert_eq!(
        renew(&library, pupil, EnrolmentRenewalBase::Expiry),
        Ok(date(2027, 6, 30))
    );
    assert_eq!(audit_lines(&library, "patrons.renew_enrolment"), 4);
}

#[test]
fn a_missing_guarantor_does_not_stop_the_renewal() {
    // Koha 26.05 renews a child without a guarantor: `renew_account` never checks it.
    let library = library();
    let minors = category(&library.store, "Infantil", Enrolment::Months(12));
    database(&library)
        .execute(
            "UPDATE patron_categories SET guarantee = 2 WHERE id = ?1",
            [minors.0],
        )
        .unwrap();
    let child = add(&library, "7", minors, date(2026, 1, 31));
    assert_eq!(
        renew(&library, child, EnrolmentRenewalBase::Now),
        Ok(date(2027, 12, 5))
    );
    assert_eq!(
        renew(&library, PatronId(999), EnrolmentRenewalBase::Now),
        Err(PatronRefusal::UnknownPatron)
    );
    // Refused writes roll back, with no line in the log.
    assert_eq!(audit_lines(&library, "patrons.renew_enrolment"), 1);
}

fn replace(
    library: &Library,
    patron: PatronId,
    typed: Option<&str>,
) -> Result<String, PatronRefusal> {
    write(
        library,
        EnrolmentCommand::ReplaceCard {
            patron,
            cardnumber: typed.map(str::to_owned),
            today: TODAY,
        },
    )
    .map(|output| match output {
        EnrolmentOutput::CardReplaced { cardnumber, .. } => cardnumber,
        other => panic!("{other:?}"),
    })
}

fn found(library: &Library, text: &str) -> Vec<PatronId> {
    let query = PatronQuery::parse(text).unwrap();
    library
        .store
        .search(elzevir_app::staff::StaffId(0), &query)
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect()
}

#[test]
fn a_replaced_card_number_is_never_given_again() {
    let library = library();
    let ana = add(&library, "41", library.year, date(2027, 3, 31));
    let bia = add(&library, "B-7", library.year, date(2027, 3, 31));
    // The next number counts the former ones: 41 stays taken after it is replaced.
    assert_eq!(replace(&library, ana, None), Ok("42".to_owned()));
    assert_eq!(replace(&library, ana, Some("A-1")), Ok("A-1".to_owned()));
    assert_eq!(replace(&library, bia, None), Ok("43".to_owned()));
    assert_eq!(
        replace(&library, bia, Some("A-1")),
        Err(PatronRefusal::CardnumberTaken)
    );
    assert_eq!(
        replace(&library, bia, Some("41")),
        Err(PatronRefusal::CardnumberTaken)
    );
    assert_eq!(
        replace(&library, ana, Some("A-1")),
        Err(PatronRefusal::SameCardnumber)
    );
    assert_eq!(
        replace(&library, PatronId(999), None),
        Err(PatronRefusal::UnknownPatron)
    );
    // Nor by hand to a new patron.
    let refused = library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::Add(Box::new(
            PatronFields {
                cardnumber: "42".to_owned(),
                surname: "Costa".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: library.branch,
                category: library.year,
                enrolled: TODAY,
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            },
        ))));
    assert!(matches!(
        refused.unwrap().wait(),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::CardnumberTaken
        )))
    ));
    // The staff search finds whose card a former number was; the current one works.
    assert_eq!(found(&library, "41"), [ana]);
    assert_eq!(found(&library, "A-1"), [ana]);
    assert_eq!(found(&library, "B-7"), [bia]);
    assert_eq!(audit_lines(&library, "patrons.replace_card"), 3);
    let export = library.store.export(ana).unwrap().unwrap();
    assert_eq!(export["former_cards"].as_array().unwrap().len(), 2);
    assert_eq!(export["former_cards"][0]["replaced_on"], "2026-12-05");
}

#[test]
fn anonymizing_removes_the_former_numbers() {
    let library = library();
    let ana = add(&library, "1000", library.year, date(2027, 3, 31));
    assert_eq!(replace(&library, ana, Some("2000")), Ok("2000".to_owned()));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(ana)),
    );
    let connection = database(&library);
    let left: i64 = connection
        .query_row("SELECT count(*) FROM patron_former_cards", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
    let named: i64 = connection
        .query_row(
            "SELECT count(*) FROM audit_log WHERE instr(command, '1000') > 0
                OR instr(command, '2000') > 0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(named, 0, "the log keeps no number of the patron");
    assert!(found(&library, "1000").is_empty());
}
