// SPDX-License-Identifier: GPL-3.0-or-later
//! The ages of the patron categories, through the real store
//! (docs/specs/circulation/category-ages.md, items 1 to 8 and 22).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::plan;
use elzevir_app::patron_details::DetailsCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    PatronUpdate, ReadingHistory,
};
use elzevir_app::self_registration::SelfRegistration;
use elzevir_app::trail::TrailReader;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::{
    AgeRange, AgeSide, BadCategoryAges, CategoryAges, OutsideAges,
};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

/// The day the patrons of these tests register.
const TODAY: Date = date(2026, 12, 23);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    child: PatronCategoryId,
    youth: PatronCategoryId,
}

const fn ages(from: Option<u32>, to: Option<u32>, next: Option<PatronCategoryId>) -> CategoryAges {
    CategoryAges {
        range: AgeRange { from, to },
        next,
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let done = store
        .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }))
        .unwrap()
        .wait();
    let Ok(WriteOutput::Catalog(CatalogOutput::Branch(branch))) = done else {
        panic!("no branch: {done:?}");
    };
    let [child, youth] = ["Infantil", "Juvenil"].map(|name| {
        let done = run(
            &store,
            PatronCommand::ChangeCategory(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Months(12),
            }),
        );
        let Ok(PatronOutput::CategoryChanged(Some(category))) = done else {
            panic!("no category: {done:?}");
        };
        category
    });
    Library {
        _dir: dir,
        store,
        branch,
        child,
        youth,
    }
}

fn run(store: &ElzevirStore, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
    match store.submit(WriteCommand::Patrons(command)).unwrap().wait() {
        Ok(WriteOutput::Patrons(output)) => Ok(output),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

impl Library {
    fn set(&self, category: PatronCategoryId, ages: CategoryAges) -> Result<(), PatronRefusal> {
        let change = CategoryChange::SetAges {
            category,
            ages,
            read: None,
        };
        run(&self.store, PatronCommand::ChangeCategory(change)).map(|_| ())
    }

    fn stored(&self, category: PatronCategoryId) -> CategoryAges {
        self.store
            .categories()
            .unwrap()
            .into_iter()
            .find(|one| one.id == category)
            .unwrap()
            .ages
    }

    /// A fictitious patron born on `born`.
    fn fields(&self, card: &str, category: PatronCategoryId, born: Option<Date>) -> PatronFields {
        PatronFields {
            cardnumber: card.to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: born,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category,
            enrolled: TODAY,
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn add(&self, fields: PatronFields) -> Result<PatronId, PatronRefusal> {
        match run(&self.store, PatronCommand::Add(Box::new(fields)))? {
            PatronOutput::Added(patron) => Ok(patron),
            other => panic!("{other:?}"),
        }
    }

    /// Edits the record on `day`.
    fn edit(
        &self,
        patron: PatronId,
        day: Date,
        change: impl FnOnce(&mut PatronFields),
    ) -> Result<(), PatronRefusal> {
        let stored = self.store.patron(patron).unwrap().unwrap();
        let mut fields = stored.fields;
        change(&mut fields);
        run(
            &self.store,
            PatronCommand::Update(Box::new(PatronUpdate {
                sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
                patron,
                row_version: stored.row_version,
                category_notices: false,
                checked_on: Some(day),
                erase: Vec::new(),
                fields,
            })),
        )
        .map(|_| ())
    }
}

/// Items 1 to 3.
#[test]
fn a_category_keeps_its_ages_and_what_comes_next() {
    let library = library();
    assert_eq!(library.stored(library.child), CategoryAges::default());
    let child = ages(None, Some(12), Some(library.youth));
    library.set(library.child, child).unwrap();
    assert_eq!(library.stored(library.child), child);
    let trail = library
        .store
        .trail(AuditEntity::PatronCategory, library.child.0, 0, 10)
        .unwrap();
    assert_eq!(trail.entries[0].kind, "patrons.set_category_ages");

    for (category, asked, refusal) in [
        (
            library.child,
            ages(Some(13), Some(12), None),
            PatronRefusal::BadCategoryAges(BadCategoryAges::Order),
        ),
        (
            library.child,
            ages(None, Some(12), Some(PatronCategoryId(999))),
            PatronRefusal::BadCategoryAges(BadCategoryAges::Next),
        ),
        (
            PatronCategoryId(999),
            ages(None, Some(12), None),
            PatronRefusal::UnknownCategory,
        ),
    ] {
        assert_eq!(library.set(category, asked), Err(refusal));
    }
    assert_eq!(library.stored(library.child), child);

    // The next category of another one stays.
    let delete = |category| {
        run(
            &library.store,
            PatronCommand::ChangeCategory(CategoryChange::Delete(category)),
        )
    };
    assert_eq!(delete(library.youth), Err(PatronRefusal::CategoryInUse));
    library.set(library.child, ages(None, None, None)).unwrap();
    assert!(delete(library.youth).is_ok());
}

/// Items 5 and 7, edge case 1.
#[test]
fn registering_someone_of_another_age_is_refused() {
    let library = library();
    library
        .set(library.child, ages(None, Some(12), Some(library.youth)))
        .unwrap();
    library
        .set(library.youth, ages(Some(13), Some(17), None))
        .unwrap();
    let thirteen_today = Some(date(2013, 12, 23));
    let thirteen_tomorrow = Some(date(2013, 12, 24));
    let refused = |age, side, from, to| {
        Err(PatronRefusal::OutsideCategoryAges(OutsideAges {
            age,
            side,
            range: AgeRange { from, to },
        }))
    };
    assert_eq!(
        library.add(library.fields("A1", library.child, thirteen_today)),
        refused(13, AgeSide::Over, None, Some(12))
    );
    assert_eq!(
        library.add(library.fields("A1", library.youth, thirteen_tomorrow)),
        refused(12, AgeSide::Under, Some(13), Some(17))
    );
    library
        .add(library.fields("A1", library.child, thirteen_tomorrow))
        .unwrap();
    library
        .add(library.fields("A2", library.youth, thirteen_today))
        .unwrap();
    library
        .add(library.fields("A3", library.youth, None))
        .unwrap();
}

/// Item 6: the birthday stops no edit; a new category or date of birth is compared on the
/// day of the edit, and not on the day of the enrolment.
#[test]
fn growing_older_never_stops_an_edit() {
    let library = library();
    library
        .set(library.child, ages(None, Some(12), Some(library.youth)))
        .unwrap();
    library
        .set(library.youth, ages(Some(13), Some(17), None))
        .unwrap();
    let ana = library
        .add(library.fields("A1", library.child, Some(date(2014, 6, 1))))
        .unwrap();
    let grown = date(2027, 6, 1);
    library
        .edit(ana, grown, |fields| {
            fields.phone = Some("3333-0000".to_owned());
        })
        .unwrap();
    let youth = library.youth;
    assert!(matches!(
        library.edit(ana, date(2027, 5, 31), |fields| fields.category = youth),
        Err(PatronRefusal::OutsideCategoryAges(OutsideAges {
            age: 12,
            ..
        }))
    ));
    library
        .edit(ana, grown, |fields| fields.category = youth)
        .unwrap();
    assert!(matches!(
        library.edit(ana, grown, |fields| {
            fields.date_of_birth = Some(date(2000, 1, 1));
        }),
        Err(PatronRefusal::OutsideCategoryAges(OutsideAges {
            age: 27,
            side: AgeSide::Over,
            ..
        }))
    ));
}

/// Item 8: the portal compares with the category registrations wait in, or with the
/// patron's own, and its refusal is for who chooses no category.
#[test]
fn the_portal_compares_the_ages_too() {
    let library = library();
    library
        .set(library.child, ages(Some(5), Some(12), None))
        .unwrap();
    let register = |born| {
        run(
            &library.store,
            PatronCommand::SelfRegister(Box::new(SelfRegistration {
                surname: "Lima".to_owned(),
                first_name: "Bia".to_owned(),
                preferred_name: None,
                date_of_birth: Some(born),
                email: None,
                phone: None,
                address: None,
                branch: library.branch,
                category: library.child,
                enrolled: TODAY,
                password_hash: "$argon2id$synthetic".to_owned(),
                accepted_policy: None,
            })),
        )
        .map(|_| ())
    };
    let outside = |age, side| {
        Err(PatronRefusal::OutsidePortalAges(OutsideAges {
            age,
            side,
            range: AgeRange {
                from: Some(5),
                to: Some(12),
            },
        }))
    };
    assert_eq!(register(date(2022, 1, 1)), outside(4, AgeSide::Under));
    assert_eq!(register(date(2000, 1, 1)), outside(26, AgeSide::Over));
    assert_eq!(register(date(2016, 1, 1)), Ok(()));

    let ana = library
        .add(library.fields("A1", library.child, Some(date(2015, 1, 1))))
        .unwrap();
    let ask = |field: &str, value: &str| {
        run(
            &library.store,
            PatronCommand::Details(DetailsCommand::Ask {
                patron: ana,
                changes: BTreeMap::from([(field.to_owned(), Some(value.to_owned()))]),
                at: "2030-01-10T12:00:00Z".parse().unwrap(),
                approve: true,
            }),
        )
        .map(|_| ())
    };
    // Fifteen by then: only a new date of birth is compared.
    assert_eq!(ask("phone", "3333-0000"), Ok(()));
    assert_eq!(
        ask("date_of_birth", "2014-01-01"),
        outside(16, AgeSide::Over)
    );
    assert_eq!(ask("date_of_birth", "2020-01-01"), Ok(()));
}

/// Item 22: the two ages of Koha's categories, on the dump of the fictitious patrons.
#[test]
fn the_switch_brings_the_ages_with_the_category() {
    const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
    let dump = PATRONS
        .replace(
            "  PRIMARY KEY (`categorycode`)",
            "  `dateofbirthrequired` tinyint(1) DEFAULT NULL,
  `upperagelimit` smallint(6) DEFAULT NULL,
  PRIMARY KEY (`categorycode`)",
        )
        .replace("'A','default'),", "'A','default',18,NULL),")
        .replace("'C','never'),", "'C','never',5,17),")
        // Out of order: left out, both of them.
        .replace("'I','default');", "'I','default',20,10);");
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 3),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let library = library();
    for batch in plan.batches() {
        run(&library.store, PatronCommand::MigrateKoha(Box::new(batch))).unwrap();
    }
    let categories = library.store.categories().unwrap();
    let brought = |name: &str| {
        categories
            .iter()
            .find(|category| category.name == name)
            .unwrap()
            .ages
    };
    assert_eq!(brought("Adulto"), ages(Some(18), None, None));
    assert_eq!(brought("Estudante"), ages(Some(5), Some(17), None));
    assert_eq!(brought("INS"), CategoryAges::default());
}
