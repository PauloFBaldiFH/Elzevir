// SPDX-License-Identifier: GPL-3.0-or-later
//! Guarantors through the real command handler (docs/specs/circulation/guarantors.md,
//! items 1 to 8 and edge cases 1 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patrons::{
    CategoryChange, NewDependent, PatronCommand, PatronDesk, PatronFields, PatronOutput,
    PatronRefusal, PatronUpdate, ReadingHistory, Retention,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::{GuaranteeRule, Guarantor, GuarantorRefusal};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

type Outcome = Result<PatronOutput, CommandFailed<WriteRefusal>>;

fn run(store: &ElzevirStore, command: PatronCommand) -> Outcome {
    store
        .submit_as(7, WriteCommand::Patrons(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Patrons(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

fn refusal(outcome: Outcome) -> GuarantorRefusal {
    match outcome {
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(PatronRefusal::Guarantors(refusal)))) => {
            refusal
        }
        other => panic!("not a guarantor refusal: {other:?}"),
    }
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

struct Library {
    store: ElzevirStore,
    branch: BranchId,
    adults: PatronCategoryId,
    minors: PatronCategoryId,
}

fn category(store: &ElzevirStore, name: &str, rule: GuaranteeRule, may: bool) -> PatronCategoryId {
    let PatronOutput::CategoryChanged(Some(category)) = run(
        store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        }),
    )
    .unwrap() else {
        panic!("no category");
    };
    run(
        store,
        PatronCommand::ChangeCategory(CategoryChange::SetGuarantee {
            category,
            rule,
            may_guarantee: may,
            limits: elzevir_domain::guarantor::GuaranteeLimits::default(),
        }),
    )
    .unwrap();
    category
}

/// Adults who may guarantee and have no guarantors; minors who must have one and may not
/// guarantee; the relationships "mother" and "father".
fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::Catalog(elzevir_app::catalog::CatalogOutput::Branch(branch)) = store
        .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("no branch");
    };
    let adults = category(&store, "Adulto", GuaranteeRule::Allowed, true);
    let minors = category(&store, "Infantil", GuaranteeRule::Required, false);
    run(
        &store,
        PatronCommand::SetRelationships {
            names: vec!["mother".to_owned(), "father".to_owned()],
            read: None,
        },
    )
    .unwrap();
    Library {
        store,
        branch,
        adults,
        minors,
    }
}

fn fields(library: &Library, card: &str, category: PatronCategoryId) -> PatronFields {
    PatronFields {
        cardnumber: card.to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some(card.to_owned()),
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
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

fn patron(library: &Library, card: &str, category: PatronCategoryId) -> PatronId {
    let PatronOutput::Added(patron) = run(
        &library.store,
        PatronCommand::Add(Box::new(fields(library, card, category))),
    )
    .unwrap() else {
        panic!("not added");
    };
    patron
}

fn by(patron: PatronId, relationship: &str) -> Guarantor {
    Guarantor::Patron {
        patron,
        relationship: relationship.to_owned(),
    }
}

fn set(library: &Library, patron: PatronId, guarantors: Vec<Guarantor>) -> Outcome {
    run(
        &library.store,
        PatronCommand::SetGuarantors {
            patron,
            guarantors,
            read: None,
        },
    )
}

#[test]
fn a_minor_gets_guarantors_within_the_rules() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let mother = patron(&library, "M1", library.adults);
    let father = patron(&library, "F1", library.adults);
    let child = patron(&library, "C1", library.minors);
    let sibling = patron(&library, "C2", library.minors);
    // Saved without a guarantor, the page says one is missing (item 5).
    assert!(library.store.guarantors(child).unwrap().missing);
    let outside = Guarantor::Outside {
        name: "Rita Souza".to_owned(),
        relationship: "mother".to_owned(),
    };
    assert_eq!(
        set(
            &library,
            child,
            vec![by(mother, "mother"), by(father, "father"), outside]
        ),
        Ok(PatronOutput::GuarantorsSet(child))
    );
    let read = library.store.guarantors(child).unwrap();
    assert!(!read.missing);
    let names: Vec<&str> = read
        .guarantors
        .iter()
        .map(|line| line.name.as_str())
        .collect();
    assert_eq!(names, ["F1 Silva", "M1 Silva", "Rita Souza"]);
    assert_eq!(
        library.store.guarantors(mother).unwrap().guarantees[0].patron,
        Some(child)
    );
    // Edge cases 2 to 6.
    assert_eq!(
        refusal(set(&library, child, Vec::new())),
        GuarantorRefusal::Required
    );
    assert_eq!(
        refusal(set(&library, child, vec![by(child, "mother")])),
        GuarantorRefusal::Itself
    );
    assert_eq!(
        refusal(set(&library, child, vec![by(sibling, "mother")])),
        GuarantorRefusal::GuarantorIsMinor
    );
    assert_eq!(
        refusal(set(&library, child, vec![by(PatronId(999), "mother")])),
        GuarantorRefusal::UnknownGuarantor
    );
    assert_eq!(
        refusal(set(&library, child, vec![by(mother, "aunt")])),
        GuarantorRefusal::BadRelationship
    );
    // A guarantor who has guarantors of their own (edge case 3).
    let adult = patron(&library, "A1", library.adults);
    set(&library, adult, vec![by(mother, "mother")]).unwrap();
    assert_eq!(
        refusal(set(&library, sibling, vec![by(adult, "father")])),
        GuarantorRefusal::GuarantorIsGuarantee
    );
    assert_eq!(
        refusal(set(
            &library,
            sibling,
            vec![by(mother, "mother"), by(mother, "father")]
        )),
        GuarantorRefusal::Repeated
    );
    // A guarantee cannot guarantee, and a guarantor cannot get a guarantor (edge case 4).
    let cousin = patron(&library, "A2", library.adults);
    assert_eq!(
        refusal(set(&library, cousin, vec![by(child, "mother")])),
        GuarantorRefusal::GuarantorIsGuarantee
    );
    assert_eq!(
        refusal(set(&library, mother, vec![by(cousin, "mother")])),
        GuarantorRefusal::PatronIsGuarantor
    );
}

/// A dependent is enrolled and linked together, or not at all (item 19).
#[test]
fn a_dependent_is_enrolled_with_the_guarantor_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let mother = patron(&library, "M1", library.adults);
    let enrol = |card: &str, category, guarantor, relationship: &str| {
        run(
            &library.store,
            PatronCommand::AddDependent(Box::new(NewDependent {
                fields: fields(&library, card, category),
                guarantor,
                relationship: relationship.to_owned(),
            })),
        )
    };
    let patrons = || count(&library.store, "SELECT count(*) FROM patrons");
    assert!(
        library
            .store
            .guarantors(mother)
            .unwrap()
            .may_have_dependents
    );
    let before = patrons();
    assert_eq!(
        refusal(enrol("C1", library.minors, PatronId(999), "mother")),
        GuarantorRefusal::UnknownGuarantor
    );
    assert_eq!(
        refusal(enrol("C1", library.minors, mother, "aunt")),
        GuarantorRefusal::BadRelationship
    );
    let none = category(&library.store, "Sem", GuaranteeRule::Never, true);
    assert_eq!(
        refusal(enrol("C1", none, mother, "mother")),
        GuarantorRefusal::NotAllowed
    );
    assert_eq!(
        enrol("M1", library.minors, mother, "mother"),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::CardnumberTaken
        )))
    );
    assert_eq!(patrons(), before);
    let Ok(PatronOutput::Added(child)) = enrol("C1", library.minors, mother, "mother") else {
        panic!("not enrolled");
    };
    let read = library.store.guarantors(child).unwrap();
    assert_eq!(read.guarantors[0].patron, Some(mother));
    assert_eq!(read.guarantors[0].relationship, "mother");
    assert!(!read.missing && !read.may_have_dependents);
    // Whoever has a guarantor answers for nobody.
    assert_eq!(
        refusal(enrol("C2", library.minors, child, "mother")),
        GuarantorRefusal::GuarantorIsGuarantee
    );
    assert_eq!(patrons(), before + 1);
}

#[test]
fn categories_and_anonymizing_take_the_links_away() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let mother = patron(&library, "M1", library.adults);
    let child = patron(&library, "C1", library.minors);
    let other = patron(&library, "C3", library.adults);
    set(&library, child, vec![by(mother, "mother")]).unwrap();
    // A relationship that left the list stays on its link (edge case 5).
    run(
        &library.store,
        PatronCommand::SetRelationships {
            names: vec!["father".to_owned()],
            read: None,
        },
    )
    .unwrap();
    assert_eq!(
        set(&library, child, vec![by(mother, "mother")]),
        Ok(PatronOutput::GuarantorsSet(child))
    );
    // A category that says never refuses guarantors (edge case 1) and drops them (edge
    // case 7).
    let none = category(&library.store, "Sem", GuaranteeRule::Never, true);
    let moved = patron(&library, "C4", none);
    assert_eq!(
        refusal(set(&library, moved, vec![by(mother, "father")])),
        GuarantorRefusal::NotAllowed
    );
    set(&library, other, vec![by(mother, "father")]).unwrap();
    let stored = library.store.patron(other).unwrap().unwrap();
    run(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron: other,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: fields(&library, "C3", none),
        })),
    )
    .unwrap();
    assert!(
        library
            .store
            .guarantors(other)
            .unwrap()
            .guarantors
            .is_empty()
    );
    // Anonymizing the guarantor removes their links (edge case 8), and the audit log has
    // no names (item 8).
    assert_eq!(
        count(
            &library.store,
            "SELECT count(*) FROM patron_guarantors WHERE guarantor_id IS NOT NULL"
        ),
        1
    );
    run(&library.store, PatronCommand::Anonymize(mother)).unwrap();
    assert_eq!(
        count(&library.store, "SELECT count(*) FROM patron_guarantors"),
        0
    );
    assert!(library.store.guarantors(child).unwrap().missing);
    assert_eq!(
        count(
            &library.store,
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.set_guarantors'
               AND command LIKE '%\"guarantors\":1%' AND command NOT LIKE '%mother%'"
        ),
        3
    );
}

/// The daily run erases nobody who answers for someone on file, nor anyone with money open on
/// the account, whoever is owed (docs/specs/circulation/lgpd.md, item 14).
#[test]
fn the_retention_spares_guarantors_and_open_money() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let expired = |card: &str, category| {
        let mut fields = fields(&library, card, category);
        fields.enrolled = date(2020, 1, 31);
        fields.expires = Some(date(2021, 1, 31));
        let PatronOutput::Added(patron) =
            run(&library.store, PatronCommand::Add(Box::new(fields))).unwrap()
        else {
            panic!("not added");
        };
        patron
    };
    let of_active = expired("M1", library.adults);
    let of_expired = expired("M2", library.adults);
    let alone = expired("M3", library.adults);
    let active = patron(&library, "C1", library.minors);
    let old = expired("C2", library.minors);
    set(&library, active, vec![by(of_active, "mother")]).unwrap();
    set(&library, old, vec![by(of_expired, "mother")]).unwrap();
    let money: Vec<PatronId> = ["P1", "P2", "P3", "P4"]
        .into_iter()
        .map(|card| expired(card, library.adults))
        .collect();
    let line = |patron: PatronId, kind: &str, cents: i64| {
        let (debit, credit) = if cents > 0 {
            (format!("'{kind}'"), "NULL".to_owned())
        } else {
            ("NULL".to_owned(), format!("'{kind}'"))
        };
        format!(
            "INSERT INTO account_lines (patron_id, debit_type, credit_type, amount, outstanding,
                                        branch_id, created_at, updated_at)
             VALUES ({}, {debit}, {credit}, {cents}, {cents}, {}, '2020-02-01', '2020-02-01');",
            patron.0, library.branch.0
        )
    };
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            &[
                line(money[0], "OVERDUE", 500),
                line(money[1], "CREDIT", -1000),
                line(money[2], "OVERDUE", 500),
                line(money[2], "CREDIT", -500),
                line(money[3], "OVERDUE", 500).replace("500, 500", "500, 0"),
            ]
            .concat(),
        )
        .unwrap();
    let retention = |day| {
        run(
            &library.store,
            PatronCommand::ApplyRetention {
                today: day,
                retention: Retention {
                    anonymize_expired_days: Some(365),
                    ..Retention::default()
                },
            },
        )
        .unwrap();
        let mut gone: Vec<i64> = library
            .store
            .readers()
            .read(|c| {
                c.prepare("SELECT id FROM patrons WHERE anonymized_at IS NOT NULL")?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()
            })
            .unwrap();
        gone.sort_unstable();
        gone
    };
    // Whoever is alone, the dependent who expired too, and who paid it all.
    assert_eq!(
        retention(date(2026, 12, 1)),
        [alone.0, old.0, money[3].0],
        "the first run"
    );
    // The day after, nobody on file depends on the second mother any more.
    assert_eq!(
        retention(date(2026, 12, 2)),
        [of_expired.0, alone.0, old.0, money[3].0],
        "the second run"
    );
}
