// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of a period and the next one (docs/specs/circulation/course-reserves.md, items 26
//! to 26h): what is to be put back, what a return says, and what a copy takes along.

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::courses::{
    Copied, CourseCommand, CourseDesk as _, CourseOutput, CourseRefusal, CourseReturn,
    ItemToPutBack, WhichItem,
};
use elzevir_app::loans::CheckinRequest;
use elzevir_app::reading_lists::{Copies, EntryDetails, ListChange, ReadingLists as _, Wanted};
use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::course_rule::OfferingId;
use jiff::civil::Date;

use super::{Library, day, library, term};

impl Library {
    fn left(&self, today: Date, branch: Option<BranchId>) -> Vec<ItemToPutBack> {
        let page = self.store.to_put_back(today, branch, 0).unwrap();
        assert_eq!(page.total, page.items.len());
        page.items
    }

    fn left_items(&self, today: Date) -> Vec<ItemId> {
        let left = self.left(today, None);
        left.into_iter().map(|one| one.item).collect()
    }

    fn put_back(&self, which: WhichItem, today: Date) -> Result<CourseOutput, CourseRefusal> {
        self.send(CourseCommand::PutBack { which, today })
    }

    fn read_ours(&self, today: Date) -> Result<CourseOutput, CourseRefusal> {
        self.put_back(WhichItem::Barcode(format!(" {} ", self.ours.1)), today)
    }

    fn execute(&self, sql: &str) {
        self.database().execute_batch(sql).unwrap();
    }

    /// What the courses say when our Item is read on `today`, by a person or a terminal.
    fn returned(&self, today: Date, at_desk: bool) -> Option<CourseReturn> {
        let desk = BranchId(self.own("home_branch"));
        let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
        let request = CheckinRequest {
            barcode: self.ours.1.clone(),
            desk,
            at: today.at(10, 0, 0, 0).to_zoned(zone).unwrap(),
            returned: None,
            at_desk,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        };
        let command = WriteCommand::Circulation(CirculationCommand::Checkin(request));
        match self.store.submit(command).unwrap().wait().unwrap() {
            WriteOutput::Circulation(CirculationOutput::CheckedIn(done)) => {
                done.course.map(|course| *course)
            }
            other => panic!("{other:?}"),
        }
    }

    /// What a column of our Item says.
    fn own(&self, column: &str) -> i64 {
        let sql = format!("SELECT {column} FROM items WHERE id = ?1");
        let read = |row: &rusqlite::Row<'_>| row.get(0);
        self.database()
            .query_row(&sql, [self.ours.0.0], read)
            .unwrap()
    }

    fn copy(&self, from: OfferingId, (list, items): (bool, bool)) -> (OfferingId, Copied) {
        let details = term(day(8, 1), Some(day(12, 10)));
        let command = CourseCommand::CopyOffering {
            from,
            details,
            list,
            items,
        };
        match self.send(command) {
            Ok(CourseOutput::Copied(_, new, copied)) => (new, copied),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_item_waits_to_be_put_back_from_the_day_after_the_last_until_somebody_says_it_was() {
    let library = library();
    let own = library.stands(day(4, 1));
    let first = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(first, &library.ours.1, library.shelf())
        .unwrap();
    let nowhere = Err(CourseRefusal::NowhereToGo(library.ours.1.clone()));
    // While it lasts, and before it, nothing is to be carried.
    for today in [day(2, 1), day(7, 12)] {
        assert_eq!(library.left(today, None), []);
        assert_eq!(library.read_ours(today), nowhere);
    }
    let after = day(7, 13);
    let left = library.left(after, None);
    let [one] = left.as_slice() else {
        panic!("{left:?}")
    };
    assert_eq!((one.item, one.offering), (library.ours.0, first));
    assert_eq!(one.stands.0, Some(library.reserve));
    assert_eq!(one.goes.0, own);
    assert_eq!(one.ended, Some(day(7, 12)));
    assert_eq!((one.next.as_ref(), one.on_loan), (None, false));
    assert_eq!(library.left(after, Some(one.home)).len(), 1);
    assert_eq!(library.left(after, Some(library.there)), []);

    // A later course that has it is named, so nobody carries it for three days.
    let next = library.offering("Cálculo", term(day(7, 16), None));
    library
        .aside(next, &library.ours.1, library.shelf())
        .unwrap();
    let named = library.left(after, None).remove(0).next.unwrap();
    assert_eq!(named, ("MAT 1 Cálculo · 2026/1".to_owned(), day(7, 16)));
    // Once that one begins, the Item belongs where it stands.
    assert_eq!(library.left(day(7, 16), None), []);

    let done = library.read_ours(after).unwrap();
    assert_eq!(
        done,
        CourseOutput::PutBack(library.ours.0, (own, one.goes.1))
    );
    assert_eq!(library.left(after, None), []);
    assert_eq!(library.read_ours(after), nowhere);
    // It goes on in the list of the period.
    assert_eq!(library.store.aside(first, 0).unwrap().total, 1);
    assert_eq!(
        library.put_back(WhichItem::Barcode("9999".to_owned()), after),
        Err(CourseRefusal::UnknownBarcode("9999".to_owned()))
    );
}

#[test]
fn a_period_made_longer_is_as_if_it_had_not_ended() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    library.read_ours(day(7, 13)).unwrap();
    library
        .edited(offering, |details| details.last = Some(day(7, 20)))
        .unwrap();
    assert_eq!(library.left(day(7, 15), None), []);
    assert_eq!(library.left_items(day(7, 21)), [library.ours.0]);

    // Switched off by hand before its last day, it says no day.
    library
        .edited(offering, |details| details.is_on = false)
        .unwrap();
    let left = library.left(day(5, 1), None);
    assert_eq!((left.len(), left[0].ended), (1, None));
    // One that never began moved nothing.
    assert_eq!(library.left(day(2, 1), None), []);
}

#[test]
fn what_nobody_can_carry_or_a_policy_alone_changed_is_not_in_the_list() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(offering, &library.ours.1, Library::lent_as(library.policy))
        .unwrap();
    assert_eq!(library.left(day(8, 1), None), []);
    let item = library.ours.0;
    library
        .send(CourseCommand::ChangeRule {
            offering,
            item,
            change: library.shelf(),
        })
        .unwrap();
    for status in ["lost", "withdrawn"] {
        library.execute(&format!(
            "UPDATE items SET {status} = 1 WHERE id = {}",
            item.0
        ));
        assert_eq!(library.left(day(8, 1), None), [], "{status}");
        library.execute(&format!(
            "UPDATE items SET {status} = 0 WHERE id = {}",
            item.0
        ));
    }
    // The own place became the one of the course: it is there already.
    let place = library.reserve.0;
    library.execute(&format!(
        "UPDATE items SET sublocation_id = {place} WHERE id = {}",
        item.0
    ));
    assert_eq!(library.left(day(8, 1), None), []);
}

#[test]
fn a_return_at_the_desk_says_the_place_and_counts_as_put_back() {
    let library = library();
    assert_eq!(library.returned(day(3, 2), true), None);
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    let said = library.returned(day(4, 1), true).unwrap();
    assert_eq!(said.course, "MAT 1 Álgebra · 2026/1");
    assert_eq!(said.location.as_deref(), Some("Reserva"));
    assert_eq!((said.last, said.went_back), (Some(day(7, 12)), false));

    // Nobody has the Item in hand at a terminal.
    assert_eq!(library.returned(day(7, 13), false), None);
    assert_eq!(library.left_items(day(7, 13)), [library.ours.0]);
    let said = library.returned(day(7, 13), true).unwrap();
    assert!(said.went_back);
    assert_ne!(said.location.as_deref(), Some("Reserva"));
    assert_eq!(library.left(day(7, 13), None), []);
    assert_eq!(library.returned(day(7, 14), true), None);
}

#[test]
fn the_next_period_takes_the_list_and_the_items_that_no_other_course_keeps() {
    let library = library();
    let from = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(from, &library.ours.1, library.shelf())
        .unwrap();
    for text in ["Um livro", "Outro livro"] {
        library
            .send(CourseCommand::List {
                offering: from,
                change: ListChange::Add {
                    wanted: Wanted::Text(text.to_owned()),
                    details: EntryDetails::default(),
                },
            })
            .unwrap();
    }
    let titles = |of| -> Vec<String> {
        let entries = library.store.entries(of).unwrap();
        entries.into_iter().map(|entry| entry.title).collect()
    };
    let (new, copied) = library.copy(from, (true, true));
    assert_eq!((copied.titles, copied.items), (2, 1));
    assert_eq!(copied.left, Vec::<String>::new());
    assert_eq!(titles(new), titles(from));
    assert_eq!(library.stands(day(9, 1)), Some(library.reserve));
    assert_eq!(library.store.aside(from, 0).unwrap().total, 1);
    // Copied again on the same days with the same rule, both agree.
    let (_, copied) = library.copy(from, (false, true));
    assert_eq!((copied.titles, copied.items), (0, 1));

    // Another rule on those days: the Item stays out and is named, and the rest goes.
    for of in [new, OfferingId(new.0 + 1)] {
        let item = library.ours.0;
        library
            .send(CourseCommand::TakeOut { offering: of, item })
            .unwrap();
    }
    let other = library.offering("Cálculo", term(day(10, 1), None));
    library
        .aside(other, &library.ours.1, Library::lent_as(library.policy))
        .unwrap();
    library
        .send(CourseCommand::ChangeRule {
            offering: from,
            item: library.ours.0,
            change: elzevir_domain::course_rule::CourseChange {
                policy: Some(PolicyId(library.own("policy_id"))),
                ..library.shelf()
            },
        })
        .unwrap();
    let (new, copied) = library.copy(from, (true, true));
    assert_eq!((copied.titles, copied.items), (2, 0));
    assert_eq!(copied.left, std::slice::from_ref(&library.ours.1));
    assert_eq!(library.store.aside(new, 0).unwrap().total, 0);
    let missing = CourseCommand::CopyOffering {
        from: OfferingId(99),
        details: term(day(8, 1), None),
        list: true,
        items: false,
    };
    assert_eq!(library.send(missing), Err(CourseRefusal::UnknownOffering));
}

#[test]
fn the_copies_of_a_title_are_those_that_may_be_lent_in_every_branch() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), None));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    for wanted in [
        Wanted::Typed {
            typed: library.ours.1.clone(),
            any_edition: false,
        },
        Wanted::Text("Sem registro".to_owned()),
    ] {
        let details = EntryDetails::default();
        let change = ListChange::Add { wanted, details };
        library
            .send(CourseCommand::List { offering, change })
            .unwrap();
    }
    let counted = |lendable, apart, aside| {
        let copies = library.store.copies(offering).unwrap();
        // A title with no record has no line, and so no copy.
        assert_eq!(copies.len(), 1);
        let wanted = Copies {
            lendable,
            apart,
            aside,
        };
        assert_eq!(copies.into_values().next(), Some(wanted));
    };
    let set = |sql: &str| {
        library.execute(&format!(
            "UPDATE items SET lost = 0, damaged = 0, withdrawn = 0, not_for_loan = 0; {sql}"
        ));
    };
    set("");
    counted(2, 0, 1);
    for status in ["lost", "damaged", "withdrawn", "not_for_loan"] {
        let ours = library.ours.0.0;
        set(&format!("UPDATE items SET {status} = 1 WHERE id = {ours};"));
        counted(1, 1, 0);
    }
}

#[test]
fn the_periods_said_to_be_ending_are_those_within_the_days_the_library_chose() {
    let library = library();
    library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library.offering("Cálculo", term(day(3, 1), None));
    let ending = |today| library.store.ending(today).unwrap().len();
    assert_eq!(
        [day(6, 27), day(6, 28), day(7, 12), day(7, 13)].map(ending),
        [0, 1, 1, 0]
    );
    let choose = |days: u32| {
        library.execute(&format!(
            "UPDATE circulation_settings SET course_end_notice_days = {days}"
        ));
    };
    choose(30);
    assert_eq!(ending(day(6, 12)), 1);
    choose(0);
    assert_eq!(ending(day(7, 12)), 0);
}
