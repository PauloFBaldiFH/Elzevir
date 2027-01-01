// SPDX-License-Identifier: GPL-3.0-or-later
//! Who is outside the ages of their category, through the real store
//! (docs/specs/circulation/category-ages.md, items 6 and 10 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::outside_ages::{AgesFilter, CategoryOutside, OutsideAgesReader};
use elzevir_app::patron_batches::{
    Choice, NewCategory, PatronBatches, PatronChange, PatronFilter, Preview,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::{AgeRange, AgeSide, CategoryAges};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId, age_on};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

/// The day of the counts: 29 February is not in its year.
const TODAY: Date = date(2027, 3, 1);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    branches: [BranchId; 2],
    child: PatronCategoryId,
    youth: PatronCategoryId,
    adult: PatronCategoryId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// "Infantil" to 12, then "Juvenil" from 13 to 17, and "Adulto" from 18 on, which nobody
/// comes after.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let branches = ["Central", "Bairro"].map(|name| {
        let command = CatalogCommand::CreateBranch {
            name: name.to_owned(),
        };
        match submit(&store, WriteCommand::Catalog(command)) {
            WriteOutput::Catalog(CatalogOutput::Branch(branch)) => branch,
            other => panic!("no branch: {other:?}"),
        }
    });
    let change = |change| {
        let command = WriteCommand::Patrons(PatronCommand::ChangeCategory(change));
        match submit(&store, command) {
            WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) => category,
            other => panic!("no category: {other:?}"),
        }
    };
    let [child, youth, adult] = ["Infantil", "Juvenil", "Adulto"].map(|name| {
        change(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        })
    });
    for (category, from, to, next) in [
        (child, None, Some(12), Some(youth)),
        (youth, Some(13), Some(17), None),
        (adult, Some(18), None, None),
    ] {
        change(CategoryChange::SetAges {
            category,
            ages: CategoryAges {
                range: AgeRange { from, to },
                next,
            },
            read: None,
        });
    }
    Library {
        _dir: dir,
        store,
        branches,
        child,
        youth,
        adult,
    }
}

impl Library {
    /// A fictitious patron who registered as a child, when the ages did not matter yet.
    fn add(&self, category: PatronCategoryId, branch: usize, born: Option<Date>) -> PatronId {
        let number = self.count();
        let fields = PatronFields {
            cardnumber: format!("C{number}"),
            surname: format!("Silva {number:02}"),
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
            branch: self.branches[branch],
            category,
            // Nobody is refused at the registration: it was long ago.
            enrolled: born.map_or(TODAY, |born| self.inside(category, born)),
            expires: Some(date(2099, 1, 1)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        let command = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
        match submit(&self.store, command) {
            WriteOutput::Patrons(PatronOutput::Added(patron)) => patron,
            other => panic!("no patron: {other:?}"),
        }
    }

    /// A day on which who was born on `born` had an age of the category.
    fn inside(&self, category: PatronCategoryId, born: Date) -> Date {
        let years = if category == self.child {
            0
        } else if category == self.youth {
            13
        } else {
            18
        };
        born.saturating_add(jiff::Span::new().years(years).days(1))
    }

    fn count(&self) -> usize {
        let every = PatronFilter {
            expires_from: Some(date(2000, 1, 1)),
            ..PatronFilter::default()
        };
        let change = PatronChange::Expires(date(2098, 1, 1));
        self.preview(every, &change).changing.len()
    }

    fn preview(&self, filter: PatronFilter, change: &PatronChange) -> Preview {
        self.store
            .preview(StaffId(0), &Choice::Filter(filter), change, TODAY)
            .unwrap()
            .unwrap()
    }

    fn outside(&self, day: Date, branch: Option<usize>) -> Vec<(PatronCategoryId, [u64; 3])> {
        self.store
            .outside_ages(filter(day, branch.map(|at| self.branches[at]), None))
            .unwrap()
            .into_iter()
            .map(|line| (line.category, [line.over, line.under, line.unknown]))
            .collect()
    }
}

const fn filter(
    day: Date,
    branch: Option<BranchId>,
    waiting: Option<PatronCategoryId>,
) -> AgesFilter {
    AgesFilter {
        day,
        branch,
        waiting,
    }
}

const fn to(category: PatronCategoryId) -> PatronChange {
    PatronChange::Category(NewCategory {
        category,
        expires: None,
        notices: false,
        waiting: None,
    })
}

/// Items 10 to 14, edge cases 1 and 2, and Koha's `search_patrons_to_update_category
/// tests`: too old, too young, and those of the category that are neither.
#[test]
fn each_category_counts_who_is_over_and_who_is_under() {
    let library = library();
    let (child, youth, adult) = (library.child, library.youth, library.adult);
    // Thirteen today; tomorrow; and born on 29 February, thirteen today too.
    library.add(child, 0, Some(date(2014, 3, 1)));
    library.add(child, 0, Some(date(2014, 3, 2)));
    library.add(child, 1, Some(date(2010, 1, 1)));
    library.add(child, 1, None);
    library.add(youth, 0, Some(date(2012, 5, 1)));
    let old = library.add(youth, 0, Some(date(2001, 5, 1)));
    // Names sort them: Adulto, Infantil, Juvenil.
    assert_eq!(
        library.outside(TODAY, None),
        [(adult, [0, 0, 0]), (child, [2, 0, 1]), (youth, [1, 0, 0])]
    );
    assert_eq!(
        library.outside(TODAY, Some(1)),
        [(adult, [0, 0, 0]), (child, [1, 0, 1]), (youth, [0, 0, 0])]
    );
    assert_eq!(
        library.outside(date(2027, 3, 2), Some(0))[1],
        (child, [2, 0, 0])
    );
    // Before their thirteenth birthday the young are too young.
    assert_eq!(
        library.outside(date(2025, 4, 30), Some(0))[2],
        (youth, [1, 1, 0])
    );

    // The work told of is only of a category that has a next one, and a registration that
    // waits is not a patron yet.
    let grown = |branch, waiting| {
        library
            .store
            .grown_patrons(filter(TODAY, branch, waiting))
            .unwrap()
    };
    assert_eq!(grown(None, None), 2);
    assert_eq!(grown(Some(library.branches[0]), None), 1);
    assert_eq!(grown(None, Some(child)), 0);
    let lines = library
        .store
        .outside_ages(filter(TODAY, None, Some(child)))
        .unwrap();
    assert!(lines.iter().all(|line| line.category != child));

    // The filter of the batch finds the same patrons (item 12).
    let side = |category, ages| {
        let filter = PatronFilter {
            category,
            ages: Some(ages),
            ..PatronFilter::default()
        };
        library.preview(filter, &to(adult)).changing.len()
    };
    assert_eq!(side(Some(child), AgeSide::Over), 2);
    assert_eq!(side(Some(youth), AgeSide::Over), 1);
    assert_eq!(side(None, AgeSide::Over), 3);
    assert_eq!(side(None, AgeSide::Under), 0);

    // Who would not fit the new category is counted, not refused (item 6, edge case 4).
    let over = PatronFilter {
        ages: Some(AgeSide::Over),
        ..PatronFilter::default()
    };
    let seen = library.preview(over.clone(), &to(adult));
    assert_eq!((seen.changing.len(), seen.outside_ages), (3, 2));
    let seen = library.preview(over, &PatronChange::Expires(date(2098, 1, 1)));
    assert_eq!((seen.changing.len(), seen.outside_ages), (3, 0));
    assert!(seen.changing.contains(&old));
}

/// The day of the year the statement compares is the rule of the domain, birthday by
/// birthday, 29 February included.
#[test]
fn the_count_follows_the_rule_of_the_domain() {
    let library = library();
    let born = [
        date(2012, 2, 28),
        date(2012, 2, 29),
        date(2012, 3, 1),
        date(2013, 12, 31),
        date(2014, 1, 1),
    ];
    for born in born {
        library.add(library.child, 0, Some(born));
    }
    let days = [
        date(2024, 2, 29),
        date(2025, 2, 27),
        date(2025, 2, 28),
        date(2025, 3, 1),
        date(2026, 12, 31),
        date(2027, 1, 1),
        date(2028, 2, 29),
    ];
    for day in days {
        let over = born.iter().filter(|born| age_on(**born, day) > 12).count();
        let lines: Vec<CategoryOutside> =
            library.store.outside_ages(filter(day, None, None)).unwrap();
        let line = lines.iter().find(|line| line.category == library.child);
        assert_eq!(line.unwrap().over, over as u64, "{day}");
    }
}
