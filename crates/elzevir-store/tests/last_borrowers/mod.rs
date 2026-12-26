// SPDX-License-Identifier: GPL-3.0-or-later
//! Who returned each Item last (docs/specs/circulation/lgpd.md, items 56 to 60; evolution
//! roadmap item W4-18), after `t/db_dependent/Circulation/StoreLastBorrower.t` and the
//! `anonymize_last_borrowers` test of `t/db_dependent/Koha/Patrons.t` of Koha.

use elzevir_app::circulation_settings::{CirculationSettingsStore, Impact};
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::patrons::PatronDesk;
use elzevir_domain::catalog::ItemId;

use super::*;

impl Library {
    /// The library's answer to one of the two choices.
    fn chooses(&self, choice: ChoiceKey, number: u32) {
        let row_version = self
            .database()
            .query_row("SELECT row_version FROM circulation_settings", [], |row| {
                row.get(0)
            })
            .unwrap();
        submit(
            &self.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::WholeNumber(number),
                row_version,
                reason: None,
            }),
        );
    }

    /// `patron` has the Item for a day, returned on the day `on` of March.
    fn returned(&self, patron: PatronId, on: u8) {
        self.lend(patron, "0001", on);
        self.take_back("0001", on);
    }

    fn noted(&self) -> Vec<(PatronId, i8)> {
        let last = self.store.last_borrowers(ItemId(1)).unwrap();
        last.iter()
            .map(|one| (one.patron, one.returned.day()))
            .collect()
    }

    /// The rows of the table, whatever the page shows.
    fn rows(&self) -> i64 {
        self.database()
            .query_row("SELECT count(*) FROM item_last_borrowers", [], |row| {
                row.get(0)
            })
            .unwrap()
    }
}

#[test]
fn an_item_notes_as_many_as_the_library_keeps_and_none_where_it_keeps_none() {
    let library = library();
    let (ana, bruno) = (library.ana, library.bruno);
    library.returned(ana, 2);
    assert_eq!((library.noted(), library.rows()), (Vec::new(), 0));

    library.chooses(ChoiceKey::LastBorrowers, 2);
    library.returned(ana, 3);
    library.returned(bruno, 4);
    assert_eq!(library.noted(), [(bruno, 4), (ana, 3)]);
    library.returned(ana, 5);
    assert_eq!(library.noted(), [(ana, 5), (bruno, 4)]);
    assert_eq!(library.rows(), 2);
    // The reading history is another matter: Ana still keeps none.
    let named: i64 = library
        .database()
        .query_row(
            "SELECT count(*) FROM returned_loans WHERE patron_id = ?1",
            [ana.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(named, 0);

    // A lower number holds at once on the page, and the rows follow at the daily run.
    library.chooses(ChoiceKey::LastBorrowers, 1);
    assert_eq!((library.noted(), library.rows()), (vec![(ana, 5)], 2));
    assert_eq!(library.retain(date(2026, 3, 6), None).history, 1);
    assert_eq!(library.rows(), 1);
    library.chooses(ChoiceKey::LastBorrowers, 0);
    assert_eq!((library.noted(), library.rows()), (Vec::new(), 1));
    library.returned(bruno, 7);
    assert_eq!(library.rows(), 0);
}

#[test]
fn the_names_go_after_the_days_unless_the_item_is_damaged_lost_or_withdrawn() {
    let library = library();
    library.chooses(ChoiceKey::LastBorrowers, 3);
    library.returned(library.ana, 2);
    // Without a period the name stays.
    assert_eq!(library.retain(date(2026, 3, 20), None).history, 0);
    library.chooses(ChoiceKey::LastBorrowersDays, 10);
    assert_eq!(library.retain(date(2026, 3, 12), None).history, 0);
    for status in ["damaged", "lost", "withdrawn"] {
        let set = |to: i64| {
            library
                .database()
                .execute(
                    &format!("UPDATE items SET {status} = ?1 WHERE id = 1"),
                    [to],
                )
                .unwrap();
        };
        library
            .database()
            .execute("DELETE FROM daily_runs", [])
            .unwrap();
        set(1);
        let kept = library.retain(date(2026, 3, 13), None);
        assert_eq!((kept.ran, kept.history), (true, 0), "{status}");
        set(0);
    }
    assert_eq!(library.retain(date(2026, 3, 14), None).history, 1);
    assert_eq!(library.rows(), 0);

    // The period of the reading history takes them as well (item 58).
    library.chooses(ChoiceKey::LastBorrowersDays, 0);
    library.returned(library.ana, 14);
    assert_eq!(library.retain(date(2026, 3, 25), Some(30)).history, 0);
    assert_eq!(library.retain(date(2026, 3, 26), Some(5)).history, 1);
}

#[test]
fn the_previews_count_the_names_the_next_run_erases() {
    let library = library();
    library.chooses(ChoiceKey::LastBorrowers, 5);
    for on in [2, 6, 10] {
        library.returned(library.ana, on);
    }
    let preview = |choice, number| {
        let value = ChoiceValue::WholeNumber(number);
        library.store.impact(choice, value, &day(12)).unwrap()
    };
    let forget = |names| Some(Impact::LastBorrowersToForget { names });
    assert_eq!(preview(ChoiceKey::LastBorrowers, 1), forget(2));
    assert_eq!(preview(ChoiceKey::LastBorrowers, 0), forget(3));
    assert_eq!(preview(ChoiceKey::LastBorrowersDays, 5), forget(2));
    assert_eq!(preview(ChoiceKey::LastBorrowersDays, 0), forget(0));
}

#[test]
fn a_noted_patron_has_it_in_their_data_and_leaves_with_anonymization_or_merging() {
    let library = library();
    library.chooses(ChoiceKey::LastBorrowers, 3);
    library.returned(library.ana, 2);
    library.returned(library.bruno, 3);
    let own = PatronDesk::export(&library.store, library.ana)
        .unwrap()
        .unwrap();
    let section = own.get("last_borrower_of").unwrap().as_array().unwrap();
    assert_eq!(section.len(), 1);
    assert_eq!(section[0]["item_barcode"], "0001");

    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(library.noted(), [(library.bruno, 3)]);
    // An Item deleted takes its names with it.
    library
        .database()
        .execute_batch("PRAGMA foreign_keys = ON; DELETE FROM items WHERE id = 1")
        .unwrap();
    assert_eq!(library.rows(), 0);
}
