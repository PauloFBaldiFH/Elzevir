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
    PatronRefusal, PatronUpdate, ReadingHistory,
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
        PatronCommand::SetRelationships(vec!["mother".to_owned(), "father".to_owned()]),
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
        PatronCommand::SetGuarantors { patron, guarantors },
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
        PatronCommand::SetRelationships(vec!["father".to_owned()]),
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
            patron: other,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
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
