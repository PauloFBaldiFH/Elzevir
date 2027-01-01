// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::civil::date;
use proptest::prelude::*;

use super::*;

const RECORDED: &str = include_str!("../../tests/data/koha-bookings-oracle.tsv");

/// The day the recording counts from.
const TODAY: Date = date(2026, 12, 10);

fn day(days: i64) -> Date {
    TODAY.checked_add(days.days()).unwrap()
}

fn period(first: i64, last: i64) -> BookedPeriod {
    BookedPeriod::days(day(first), day(last))
}

const fn item(id: i64) -> BookableItem {
    BookableItem {
        item: ItemId(id),
        bookable: true,
        on_loan_until: None,
        preparation: Preparation {
            before: 0,
            after: 0,
        },
    }
}

fn booking(id: i64, of: i64, first: i64, last: i64) -> OpenBooking {
    OpenBooking {
        id: BookingId(id),
        item: Some(ItemId(of)),
        period: period(first, last),
    }
}

fn ask(
    items: &[BookableItem],
    bookings: &[OpenBooking],
    preparation: Preparation,
    wanted: (Option<i64>, BookedPeriod),
) -> Result<ItemId, BookingRefusal> {
    let items: Vec<_> = (items.iter())
        .map(|item| BookableItem {
            preparation,
            ..*item
        })
        .collect();
    check_booking(
        &BookingFacts {
            now: TODAY.at(10, 0, 0, 0),
            items: &items,
            bookings,
        },
        &WantedBooking {
            booking: None,
            begins_now: None,
            item: wanted.0.map(ItemId),
            period: wanted.1,
        },
    )
}

fn recorded(subject: &str) -> Vec<Vec<&'static str>> {
    let lines: Vec<_> = RECORDED
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == subject)
        .collect();
    assert!(!lines.is_empty(), "{subject}");
    lines
}

fn number(text: &str) -> i64 {
    text.parse().unwrap()
}

/// The two answers of Koha that this version does not give are periods nobody can use.
#[test]
fn two_bookings_of_a_copy_meet_as_in_koha() {
    let none = Preparation::default();
    for case in recorded("clash") {
        let one = [booking(1, 1, 5, 9)];
        let loan = |days: i64| {
            [BookableItem {
                on_loan_until: Some(day(days).at(23, 59, 0, 0)),
                ..item(1)
            }]
        };
        let over = |first, last| ask(&[item(1)], &one, none, (Some(1), period(first, last)));
        let answer = match case[1] {
            "same days" => over(5, 9),
            "ends on the first day" => over(2, 5),
            "ends the day before" => over(2, 4),
            "begins on the last day" => over(9, 12),
            "begins the day after" => over(10, 12),
            "inside" => over(6, 7),
            "around" => over(2, 12),
            "on loan until that day" => ask(&loan(5), &[], none, (Some(1), period(5, 9))),
            "on loan until the day before" => ask(&loan(4), &[], none, (Some(1), period(5, 9))),
            "on loan until later" => ask(&loan(8), &[], none, (Some(1), period(5, 9))),
            "the other copy, same days" | "the same patron, the other copy" => {
                ask(&[item(1), item(2)], &one, none, (Some(2), period(5, 9)))
            }
            "an Item that is not for booking" => {
                let fixed = [BookableItem {
                    bookable: false,
                    ..item(1)
                }];
                ask(&fixed, &[], none, (Some(1), period(5, 9)))
            }
            "in the past" => {
                assert_eq!(over(-9, -5), Err(BookingRefusal::InThePast));
                assert_eq!(case[2], "made");
                continue;
            }
            "ends before it begins" => {
                assert_eq!(over(40, 30), Err(BookingRefusal::EndsBeforeItBegins));
                assert_eq!(case[2], "made");
                continue;
            }
            other => panic!("{other}"),
        };
        assert_eq!(answer.is_ok(), case[2] == "made", "{case:?}: {answer:?}");
    }
}

#[test]
fn any_copy_is_the_one_free_for_longest_as_in_koha() {
    let mut bookings = vec![
        booking(1, 1, 12, 14),
        booking(2, 2, 30, 34),
        booking(3, 3, 20, 24),
    ];
    for (case, id) in recorded("any").iter().zip(4..) {
        let none = Preparation::default();
        let items = [item(1), item(2), item(3)];
        match ask(&items, &bookings, none, (None, period(5, 9))) {
            Ok(got) => {
                assert_eq!(case[2], got.0.to_string(), "{case:?}");
                bookings.push(booking(id, got.0, 5, 9));
            }
            Err(refusal) => {
                assert!(case[2].ends_with("Clash"), "{case:?}");
                // Back from the 9th on, and booked again on the 12th; the second is free from
                // the 10th through the 29th.
                assert_eq!(
                    refusal,
                    BookingRefusal::Taken {
                        wanted: period(5, 9),
                        free_from: Some(day(10)),
                    }
                );
            }
        }
    }
}

/// A loan of 14 days, or its renewal, beside a booking.
fn beside(due: i64, before: u32, of: (i64, i64), mine: bool) -> LoanBesideBooking {
    let bookings = [booking(1, 1, of.0, of.1)];
    let loan = (TODAY.at(10, 0, 0, 0), day(due).at(23, 59, 0, 0));
    loan_beside(loan, before, &bookings, |_| mine)
}

#[test]
fn a_loan_beside_a_booking_is_asked_or_refused_as_in_koha() {
    for case in recorded("checkout") {
        let before = case[3].parse().unwrap_or(0);
        let mine = case[4] == "own";
        let booked = (number(case[1]), number(case[2]));
        let said = match beside(14, before, booked, mine) {
            LoanBesideBooking::Free => ["-", "-", "-"],
            LoanBesideBooking::Own(_) => ["-", "-", "BOOKED"],
            LoanBesideBooking::OwnLater(_) => ["-", "BOOKED_EARLY", "-"],
            LoanBesideBooking::AnothersLater { last_day, .. } => {
                assert_eq!(last_day, Some(day(booked.0 - i64::from(before) - 1)));
                ["-", "BOOKED_TO_ANOTHER", "-"]
            }
            LoanBesideBooking::AnothersNow(_) => ["BOOKED_TO_ANOTHER", "-", "-"],
        };
        if before > 0 && booked.0 == 16 {
            // DEV-0102: Koha refuses here, though the booking did not begin.
            assert_eq!(case[5..], ["BOOKED_TO_ANOTHER", "-", "-"]);
            assert_eq!(said, ["-", "BOOKED_TO_ANOTHER", "-"]);
        } else {
            assert_eq!(case[5..], said, "{case:?}");
        }
    }
}

#[test]
fn a_renewal_into_the_booking_of_another_is_refused_as_in_koha() {
    for case in recorded("renewal") {
        let from = number(case[2]);
        let answer = beside(number(case[1]) + 14, 0, (from, from + 4), case[3] == "own");
        let renews = !matches!(
            answer,
            LoanBesideBooking::AnothersLater { .. } | LoanBesideBooking::AnothersNow(_)
        );
        assert_eq!(renews, case[4] == "yes", "{case:?}");
    }
}

#[test]
fn a_loan_keeps_the_days_before_the_booking_of_another() {
    // Tomorrow, with two days to prepare it: no day is left, so none is offered.
    assert_eq!(
        beside(14, 2, (1, 3), false),
        LoanBesideBooking::AnothersLater {
            booking: BookingId(1),
            last_day: None,
        }
    );
    assert_eq!(beside(4, 0, (5, 9), false), LoanBesideBooking::Free);
}

#[test]
fn the_days_after_one_and_before_the_other_are_both_kept() {
    let preparation = Preparation {
        before: 2,
        after: 1,
    };
    let taken = [booking(1, 1, 10, 12)];
    let over = |first, last| {
        ask(
            &[item(1)],
            &taken,
            preparation,
            (Some(1), period(first, last)),
        )
    };
    // The 13th is for the first, the 14th and the 15th for the second.
    assert_eq!(over(16, 18), Ok(ItemId(1)));
    let refused = BookingRefusal::Taken {
        wanted: period(15, 17),
        free_from: Some(day(16)),
    };
    assert_eq!(over(15, 17), Err(refused));
    assert_eq!(over(4, 6), Ok(ItemId(1)));
    assert!(over(5, 7).is_err());
}

/// The answer to changing the booking 1, which began on the day `began`; another booking has the 14th to the 16th day.
fn change(began: i64, first: i64, last: i64) -> Result<ItemId, BookingRefusal> {
    let bookings = [booking(1, 1, began, 9), booking(2, 1, 14, 16)];
    let facts = BookingFacts {
        now: TODAY.at(10, 0, 0, 0),
        items: &[item(1)],
        bookings: &bookings,
    };
    let wanted = WantedBooking {
        booking: Some(BookingId(1)),
        begins_now: Some(period(began, 9).from),
        item: Some(ItemId(1)),
        period: period(first, last),
    };
    check_booking(&facts, &wanted)
}

#[test]
fn a_booking_being_changed_does_not_stand_in_its_own_way() {
    assert_eq!(change(5, 6, 13), Ok(ItemId(1)));
    assert!(change(5, 6, 14).is_err());
}

#[test]
fn a_booking_that_began_keeps_its_first_day_when_it_is_changed() {
    assert_eq!(change(-2, -2, 11), Ok(ItemId(1)));
    assert_eq!(change(-2, 0, 11), Ok(ItemId(1)));
    assert_eq!(change(-2, -1, 11), Err(BookingRefusal::InThePast));
    assert_eq!(change(-2, -3, 11), Err(BookingRefusal::InThePast));
}

proptest! {
    /// Whatever is booked, the Item given is free, and the day offered really is.
    #[test]
    fn what_is_given_or_offered_is_free(
        taken in prop::collection::vec((1_i64..4, 0_i64..40, 0_i64..6), 0..12),
        wanted in (0_i64..40, 0_i64..8),
        before in 0_u32..3,
        after in 0_u32..3,
        due in prop::option::of(0_i64..20),
    ) {
        let preparation = Preparation { before, after };
        let mut items = [item(1), item(2), item(3)];
        items[0].on_loan_until = due.map(|days| day(days).at(23, 59, 0, 0));
        let bookings: Vec<_> = taken
            .iter()
            .zip(1..)
            .map(|((of, first, length), id)| booking(id, *of, *first, first + length))
            .collect();
        let (first, length) = wanted;
        let asked = period(first, first + length);
        match ask(&items, &bookings, preparation, (None, asked)) {
            Ok(got) => prop_assert!(
                bookings.iter().all(|one| one.item != Some(got) || !one.period.meets(&asked))
            ),
            Err(BookingRefusal::Taken { free_from: Some(from), .. }) => {
                prop_assert!(from > day(first));
                let last = from.checked_add(length.days()).unwrap();
                let offered = BookedPeriod::days(from, last);
                prop_assert!(ask(&items, &bookings, preparation, (None, offered)).is_ok());
            }
            // The last booking always leaves a day after it.
            other => prop_assert!(false, "{other:?}"),
        }
    }
}
