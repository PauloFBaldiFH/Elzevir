// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing the category of who grew past its ages, by itself, through the real store
//! (docs/specs/circulation/category-ages.md, items 16 to 21), with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::age_moves::{AgeMovesDone, move_by_age};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_batches::{BatchId, PatronBatchCommand, PatronBatches};
use elzevir_app::patrons::{CategoryChange, PatronCommand, PatronOutput};
use elzevir_domain::category_ages::{AgeRange, CategoryAges};
use elzevir_domain::category_move::{CategoryMove, OnCategoryChange};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};
use rusqlite::Connection;

/// The library asks about the end of the enrolment, and never takes the notices.
const ASKS: CategoryMove = CategoryMove {
    expiry: OnCategoryChange::AskYes,
    notices: OnCategoryChange::Never,
};

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

/// Two in the morning of 1 March 2027.
fn night() -> Zoned {
    date(2027, 3, 1)
        .at(2, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

impl Library {
    /// "Infantil" to 12, then "Juvenil" from 13 to 17, then "Adulto" from 18 on; and the
    /// children 1, of 12 years, 2 and 3, of 13, 4, of 20, and 5, without a date of birth.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }),
        );
        let change = |change| {
            let command = WriteCommand::Patrons(PatronCommand::ChangeCategory(change));
            submit(&store, command);
        };
        for name in ["Infantil", "Juvenil", "Adulto"] {
            change(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Months(24),
            });
        }
        for (category, from, to, next) in [
            (1, None, Some(12), Some(2)),
            (2, Some(13), Some(17), Some(3)),
            (3, Some(18), None, None),
        ] {
            change(CategoryChange::SetAges {
                category: PatronCategoryId(category),
                ages: CategoryAges {
                    range: AgeRange { from, to },
                    next: next.map(PatronCategoryId),
                },
                read: None,
            });
        }
        let library = Self { dir, store };
        library.run(
            "INSERT INTO patrons (id, cardnumber, surname, date_of_birth, branch_id, category_id,
                                  enrolled, expires, reading_history)
             VALUES (1, 'C1', 'Silva', '2014-03-02', 1, 1, '2020-01-01', '2027-12-31', 0),
                    (2, 'C2', 'Silva', '2014-03-01', 1, 1, '2020-01-01', '2027-12-31', 0),
                    (3, 'C3', 'Silva', '2013-05-01', 1, 1, '2020-01-01', '2027-12-31', 0),
                    (4, 'C4', 'Silva', '2007-01-01', 1, 1, '2020-01-01', '2027-12-31', 0),
                    (5, 'C5', 'Silva', NULL, 1, 1, '2020-01-01', '2027-12-31', 0);",
        );
        library
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn run(&self, sql: &str) {
        self.connection().execute_batch(sql).unwrap();
    }

    /// The category and the end of the enrolment of each patron.
    fn standing(&self) -> Vec<(i64, String)> {
        self.connection()
            .prepare("SELECT category_id, expires FROM patrons ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn categories(&self) -> Vec<i64> {
        self.standing().into_iter().map(|patron| patron.0).collect()
    }

    /// A run at `at`: how many moved, and how many stay for the staff.
    fn night(
        &self,
        at: &Zoned,
        moves: CategoryMove,
        waiting: Option<PatronCategoryId>,
    ) -> (u64, u64) {
        let mut send = |command| {
            let command = WriteCommand::Patrons(PatronCommand::Batch(command));
            match submit(&self.store, command) {
                WriteOutput::Patrons(PatronOutput::Batch(slice)) => Ok(slice),
                other => panic!("no slice: {other:?}"),
            }
        };
        let AgeMovesDone { moved, staying } =
            move_by_age(&self.store, moves, at, waiting, &mut send).unwrap();
        (moved, staying)
    }

    fn undo(&self, batch: BatchId, at: &Zoned) {
        let command = PatronBatchCommand::Undo {
            batch,
            at: at.timestamp(),
        };
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Batch(command)),
        );
    }

    fn to_move(&self, at: &Zoned) -> Option<Impact> {
        let on = ChoiceValue::Boolean(true);
        self.store
            .impact(ChoiceKey::CategoryChangeByAge, on, at)
            .unwrap()
    }
}

/// Items 17, 18 and 21: one numbered batch without a staff member, and the patrons keep
/// what the library would ask about.
#[test]
fn who_grew_goes_to_the_next_category() {
    let library = Library::new();
    // Patron 4 is 20 years old and does not fit "Juvenil" either (edge case 4).
    let preview = Some(Impact::PatronsToMove { patrons: 2 });
    assert_eq!(library.to_move(&night()), preview);
    assert_eq!(library.night(&night(), ASKS, None), (2, 1));
    let kept = "2027-12-31".to_owned();
    assert_eq!(
        library.standing(),
        [1, 2, 2, 1, 1].map(|category| (category, kept.clone()))
    );
    let (batches, total) = library.store.batches(1).unwrap();
    let batch = batches.first().unwrap();
    assert_eq!((total, batch.changed, batch.asked), (1, 2, 2));
    assert_eq!((batch.finished, batch.author.as_deref()), (true, None));
    // An hour later there is nothing to do, nor a batch of nobody.
    assert_eq!(library.night(&night(), ASKS, None), (0, 1));
    assert_eq!(library.store.batches(1).unwrap().1, 1);
    // The next day patron 1 completes thirteen years.
    let tomorrow = &night() + 1.day();
    assert_eq!(library.night(&tomorrow, ASKS, None), (1, 1));
    assert_eq!(library.categories(), [2, 2, 2, 1, 1]);
}

/// Item 18: where the library always takes the new category's, the enrolment follows it.
#[test]
fn the_enrolment_follows_the_choice_of_the_library() {
    let library = Library::new();
    let takes = CategoryMove {
        expiry: OnCategoryChange::Always,
        notices: OnCategoryChange::Always,
    };
    assert_eq!(library.night(&night(), takes, None), (2, 1));
    let ends = library.standing().into_iter().map(|patron| patron.1);
    let (old, new) = ("2027-12-31", "2029-03-01");
    assert_eq!(ends.collect::<Vec<_>>(), [old, new, new, old, old]);
}

/// Items 15, 19 and 20: a guarantor the next category does not take, one step a day, and
/// undone means undone.
#[test]
fn who_the_staff_kept_or_took_back_stays() {
    let library = Library::new();
    library.run(
        "INSERT INTO patron_guarantors (guarantee_id, name, relationship)
             VALUES (2, 'Responsável Fictício', 'mãe');
         UPDATE patron_categories SET age_from = NULL WHERE id = 2;
         UPDATE patron_categories SET age_to = 13, next_category_id = 3 WHERE id = 2;
         UPDATE patron_categories SET age_from = NULL WHERE id = 3;
         UPDATE patrons SET date_of_birth = '2012-01-01' WHERE id = 3;",
    );
    // Patron 3 is 15: over "Infantil" and over "Juvenil", so not even the first step.
    assert_eq!(library.night(&night(), ASKS, None), (0, 3));
    // Without that limit they go, and take the second step only the next day.
    library.run("UPDATE patron_categories SET age_to = 15 WHERE id = 2");
    assert_eq!(library.night(&night(), ASKS, None), (1, 2));
    library.run("UPDATE patron_categories SET age_to = 14 WHERE id = 2");
    assert_eq!(library.night(&night(), ASKS, None), (0, 3));
    let tomorrow = &night() + 1.day();
    library.run("UPDATE patrons SET date_of_birth = NULL WHERE id = 1");
    assert_eq!(library.night(&tomorrow, ASKS, None), (1, 2));
    assert_eq!(library.categories(), [1, 1, 3, 1, 1]);

    // Taken back from "Adulto", they stay in "Juvenil" from then on.
    let (batches, _) = library.store.batches(1).unwrap();
    library.undo(batches.first().unwrap().id, &tomorrow);
    assert_eq!(library.categories(), [1, 1, 2, 1, 1]);
    let later = &night() + 9.days();
    assert_eq!(library.night(&later, ASKS, None), (0, 3));
    assert_eq!(
        library.to_move(&later),
        Some(Impact::PatronsToMove { patrons: 0 })
    );
    // Once the next category takes guarantors, patron 2 goes.
    library.run("UPDATE patron_categories SET guarantee = 1 WHERE id = 2");
    assert_eq!(library.night(&later, ASKS, None), (1, 2));
}

/// Item 14: the category registrations wait in moves nobody, in or out.
#[test]
fn a_registration_that_waits_does_not_move() {
    let library = Library::new();
    for waiting in [1, 2] {
        let waiting = Some(PatronCategoryId(waiting));
        assert_eq!(library.night(&night(), ASKS, waiting), (0, 0));
    }
    assert_eq!(library.categories(), [1; 5]);
}
