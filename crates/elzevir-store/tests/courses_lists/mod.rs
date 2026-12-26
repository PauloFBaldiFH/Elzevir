// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading list of an offering (docs/specs/circulation/course-reserves.md, items 25 to
//! 26b): what may be added, the order, and what readers are told.

use elzevir_app::courses::{CourseCommand, CourseDesk as _, CourseOutput, CourseRefusal};
use elzevir_app::reading_lists::{
    Asks, Entry, EntryDetails, EntryId, EntryKind, ListChange, MAX_ENTRIES, ReadingLists as _,
    Wanted,
};
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::course_rule::OfferingId;

use super::{Library, day, library, term};

fn typed(typed: &str, any_edition: bool) -> Wanted {
    Wanted::Typed {
        typed: typed.to_owned(),
        any_edition,
    }
}

const fn noted(kind: EntryKind) -> EntryDetails {
    EntryDetails {
        kind,
        staff_note: String::new(),
        public_note: String::new(),
    }
}

impl Library {
    fn change(&self, offering: OfferingId, change: ListChange) -> Result<EntryId, CourseRefusal> {
        match self.send(CourseCommand::List { offering, change })? {
            CourseOutput::Entry(_, of, entry) if of == offering => Ok(entry),
            other => panic!("{other:?}"),
        }
    }

    fn add(&self, offering: OfferingId, wanted: Wanted) -> Result<EntryId, CourseRefusal> {
        let details = noted(EntryKind::Basic);
        self.change(offering, ListChange::Add { wanted, details })
    }

    fn list(&self, offering: OfferingId) -> Vec<Entry> {
        self.store.entries(offering).unwrap()
    }

    fn work(&self) -> WorkId {
        WorkId(self.number(&format!(
            "SELECT work_id FROM instances WHERE id = {}",
            self.instance.0
        )))
    }

    fn number(&self, sql: &str) -> i64 {
        let read = |row: &rusqlite::Row<'_>| row.get(0);
        self.database().query_row(sql, [], read).unwrap()
    }

    /// A second edition of the Work of the library's title.
    fn second_edition(&self) -> InstanceId {
        let database = self.database();
        database
            .execute(
                "INSERT INTO instances (work_id, title, date) VALUES (?1, 'Segunda edição', '2030')",
                [self.work().0],
            )
            .unwrap();
        InstanceId(database.last_insert_rowid())
    }
}

#[test]
fn a_title_is_added_by_barcode_number_or_text_and_never_twice() {
    let library = library();
    let list = library.offering("Cálculo", term(day(3, 1), Some(day(7, 1))));
    let number = library.instance.0.to_string();

    let this = library.add(list, typed(&library.ours.1, false)).unwrap();
    // The other copy, and the number, are of the same record.
    for again in [&library.theirs.1, &number] {
        assert!(matches!(
            library.add(list, typed(again, false)),
            Err(CourseRefusal::AlreadyInList(_))
        ));
    }
    // Any edition is another thing to ask for, once too.
    let any = library.add(list, typed(&number, true)).unwrap();
    let record = Wanted::Record {
        instance: library.instance,
        any_edition: true,
    };
    assert!(matches!(
        library.add(list, record),
        Err(CourseRefusal::AlreadyInList(_))
    ));
    let text = Wanted::Text("  Um livro\n que falta ".to_owned());
    let missing = library.add(list, text).unwrap();
    assert_eq!(
        library.add(list, typed("978000", false)),
        Err(CourseRefusal::NotInCatalog("978000".to_owned()))
    );
    for title in [" ".to_owned(), "x".repeat(1_001)] {
        let refused = library.add(list, Wanted::Text(title));
        assert_eq!(refused, Err(CourseRefusal::BadTitle));
    }

    let entries = library.list(list);
    let asks: Vec<(EntryId, Asks)> = entries.iter().map(|one| (one.id, one.asks)).collect();
    assert_eq!(
        asks,
        [
            (this, Asks::Edition(library.instance)),
            (any, Asks::AnyEdition(library.work())),
            (missing, Asks::Text { was_there: false }),
        ]
    );
    assert_eq!(entries[2].title, "Um livro que falta");
    assert_eq!((entries[0].items, entries[2].items), (2, 0));
    assert!(entries.iter().all(|entry| !entry.repeated));
    assert_eq!(library.store.offering(list).unwrap().unwrap().titles, 3);

    // The module leaves with the Items, not with the lists.
    library.switch(false).unwrap();
    library.switch(true).unwrap();
    assert_eq!(library.list(list).len(), 3);
}

#[test]
fn a_title_moves_among_those_of_its_kind_and_changes_what_it_asks_for() {
    let library = library();
    let list = library.offering("Cálculo", term(day(3, 1), None));
    let [a, b, c] = ["A", "B", "C"].map(|title| {
        let wanted = Wanted::Text(title.to_owned());
        library.add(list, wanted).unwrap()
    });
    let titles = || -> String { library.list(list).iter().map(|one| &*one.title).collect() };
    let shift = |entry, up| {
        library
            .change(list, ListChange::Move { entry, up })
            .unwrap()
    };
    shift(c, true);
    assert_eq!(titles(), "ACB");
    // The first stays first, and the moved stays moved.
    shift(a, true);
    shift(b, false);
    assert_eq!(titles(), "ACB");
    shift(a, false);
    assert_eq!(titles(), "CAB");

    // One that changes kind goes to the end of the other, and takes its record.
    let change = ListChange::Change {
        entry: c,
        wanted: Some(typed(&library.ours.1, false)),
        details: EntryDetails {
            kind: EntryKind::Complementary,
            staff_note: "  Comprar ".to_owned(),
            public_note: "Capítulo 2".to_owned(),
        },
    };
    library.change(list, change).unwrap();
    let moved = library.list(list).pop().unwrap();
    assert_eq!((moved.id, moved.asks), (c, Asks::Edition(library.instance)));
    assert_eq!(moved.details.staff_note, "Comprar");

    // From one edition to any, and back while one edition alone says which.
    let any = |any| library.change(list, ListChange::AnyEdition { entry: c, any });
    any(true).unwrap();
    any(false).unwrap();
    any(true).unwrap();
    let second = library.second_edition();
    let moved = library.list(list).pop().unwrap();
    assert_eq!(
        moved.editions,
        [second, library.instance],
        "the latest first"
    );
    assert_eq!(any(false), Err(CourseRefusal::WhichEdition));

    library
        .change(list, ListChange::Remove { entry: a })
        .unwrap();
    let gone = library.change(list, ListChange::Remove { entry: a });
    assert_eq!(gone, Err(CourseRefusal::UnknownEntry));
    let elsewhere = library.offering("Álgebra", term(day(3, 1), None));
    let of_another = library.change(elsewhere, ListChange::Remove { entry: b });
    assert_eq!(of_another, Err(CourseRefusal::UnknownEntry));
}

#[test]
fn readers_are_told_only_of_lists_that_are_on_and_did_not_end() {
    let library = library();
    let list = library.offering("Cálculo", term(day(3, 1), Some(day(7, 1))));
    let other = library.offering("Álgebra", term(day(3, 1), None));
    let any = library.second_edition();
    let open = |today| -> Vec<OfferingId> {
        let courses = library.store.open_courses(today).unwrap();
        let offerings = courses.iter().flat_map(|course| &course.offerings);
        offerings.map(|one| one.id).collect()
    };
    let asking = |instance, today| library.store.asked_in(instance, today).unwrap();
    assert_eq!(open(day(4, 1)), [], "a list with no title is not one yet");
    library.add(list, typed(&library.ours.1, false)).unwrap();
    library.add(other, typed(&library.ours.1, true)).unwrap();

    assert_eq!(open(day(1, 1)).len(), 2, "also before its first day");
    assert_eq!(asking(library.instance, day(7, 1)), [list, other]);
    assert_eq!(asking(any, day(7, 1)), [other], "any edition of its Work");
    assert_eq!(asking(library.instance, day(7, 2)), [other]);
    assert_eq!(open(day(7, 2)), [other]);
    library
        .edited(other, |details| details.is_on = false)
        .unwrap();
    assert_eq!(open(day(7, 1)), [list]);
    assert_eq!(asking(any, day(7, 1)), []);
}

#[test]
fn a_full_list_takes_no_more() {
    let library = library();
    let list = library.offering("Cálculo", term(day(3, 1), None));
    library
        .database()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?2)
             INSERT INTO course_entries (offering_id, position, title, had_record)
             SELECT ?1, i, 'Título ' || i, 0 FROM n",
            [list.0, i64::try_from(MAX_ENTRIES).unwrap()],
        )
        .unwrap();
    let refused = library.add(list, typed(&library.ours.1, false));
    assert_eq!(refused, Err(CourseRefusal::FullList));
}
