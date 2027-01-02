// SPDX-License-Identifier: GPL-3.0-or-later
//! An Item kept for a patron between two days (docs/specs/circulation/bookings.md), against what
//! was recorded on the oracle: the booking, the checkout, the renewal, the holds and the return.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::bookings::{
    BookingCommand, BookingDone, BookingFilter, BookingId, BookingLine, BookingOutput,
    BookingRefusal, BookingRefused, BookingWish,
};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::loans::{
    CheckedIn, CheckedOut, CheckoutRefusal, LoanDesk as _, RenewRefusal, RenewRequest,
};
use elzevir_app::modules::{
    Module, ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings as _,
};
use elzevir_app::notices::{NoticeAbout, NoticeQueue as _};
use elzevir_app::patrons::HistoryPart;
use elzevir_app::staff::StaffId;
use elzevir_app::trail::TrailReader as _;
use elzevir_app::undo_checkout::UndoCheckout;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::checkout::Confirm;
use elzevir_domain::renewal::RenewalRefusal;
use jiff::civil::{Date, time};
use jiff::{ToSpan as _, Zoned};

use super::*;

const RECORDED: &str = include_str!("../../../elzevir-domain/tests/data/koha-bookings-oracle.tsv");

/// `days` after the day of the tests.
fn moment(days: i64) -> Zoned {
    let now: Zoned = AT.parse().unwrap();
    now.checked_add(days.days()).unwrap()
}

fn day(days: i64) -> Date {
    moment(days).date()
}

/// The recorded cases of `subject`, without its name.
fn recorded(subject: &str) -> Vec<Vec<&'static str>> {
    let cases: Vec<Vec<_>> = RECORDED
        .lines()
        .filter_map(|line| line.strip_prefix(subject)?.strip_prefix('\t'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert!(!cases.is_empty(), "nothing recorded of {subject}");
    cases
}

/// A title with `copies` copies for booking, `0001` on, lent for 14 days.
struct Bookings {
    library: Library,
}

impl Bookings {
    fn new(copies: usize) -> Self {
        let library = library(Some("1"));
        for barcode in ["0001", "0002", "0003"].into_iter().take(copies) {
            library.item(barcode, ItemStatus::default());
        }
        let bookings = Self { library };
        bookings.switch(true).unwrap();
        bookings.rules(&[
            ("renewalsallowed", Some("3")),
            ("renewalperiod", Some("14")),
        ]);
        bookings.for_booking(true);
        bookings
    }

    fn switch(&self, on: bool) -> Result<(), ModuleError> {
        let store = &self.library.store;
        let states = store.modules().unwrap();
        let kept = states.iter().find(|one| one.module == Module::Bookings);
        let row_version = kept.unwrap().row_version;
        store.change_module(
            StaffId(1),
            ModuleCommand::Switch {
                module: Module::Bookings,
                on,
                row_version,
            },
        )
    }

    fn rules(&self, values: &[(&str, Option<&str>)]) {
        self.send(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), value.map(str::to_owned)))
                .collect(),
        }))
        .unwrap();
    }

    /// Whether the Items of every circulation policy are for booking.
    fn for_booking(&self, are: bool) {
        let every = self.library.store.bookable().unwrap().policies;
        self.book(BookingCommand::SetPolicies {
            policies: every
                .into_iter()
                .filter(|_| are)
                .map(|(policy, ..)| policy)
                .collect(),
            at: moment(0),
        })
        .unwrap();
    }

    fn send(&self, command: CirculationCommand) -> Result<CirculationOutput, CirculationRefusal> {
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn book(&self, command: BookingCommand) -> Result<BookingOutput, BookingRefused> {
        match self.send(CirculationCommand::Booking(command)) {
            Ok(CirculationOutput::Booking(output)) => Ok(output),
            Err(CirculationRefusal::Booking(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn wish(&self, item: Option<i64>, (first, last): (i64, i64)) -> BookingWish {
        BookingWish {
            item: item.map(ItemId),
            first: day(first),
            last: day(last),
            hours: None,
            pickup: self.library.central,
        }
    }

    /// Books any copy for `patron` from one hour of today to another.
    fn make_by_the_hour(
        &self,
        patron: PatronId,
        (from, until): (i8, i8),
    ) -> Result<BookingDone, BookingRefused> {
        let hour = |hour| time(hour, 0, 0, 0);
        let command = BookingCommand::Make {
            patron,
            instance: self.library.instance,
            wish: BookingWish {
                hours: Some((hour(from), hour(until))),
                ..self.wish(None, (0, 0))
            },
            at: moment(0),
        };
        match self.book(command)? {
            BookingOutput::Booking(done) => Ok(*done),
            other => panic!("{other:?}"),
        }
    }

    /// Books for `patron` on the day `made`.
    fn make_on(
        &self,
        made: i64,
        patron: PatronId,
        (item, days): (Option<i64>, (i64, i64)),
    ) -> Result<BookingDone, BookingRefused> {
        let command = BookingCommand::Make {
            patron,
            instance: self.library.instance,
            wish: self.wish(item, days),
            at: moment(made),
        };
        match self.book(command)? {
            BookingOutput::Booking(done) => Ok(*done),
            other => panic!("{other:?}"),
        }
    }

    fn make(
        &self,
        patron: PatronId,
        wanted: (Option<i64>, (i64, i64)),
    ) -> Result<BookingDone, BookingRefused> {
        self.make_on(0, patron, wanted)
    }

    fn close(&self, on: i64) -> (Vec<BookingDone>, Vec<BookingDone>) {
        match self.book(BookingCommand::Close { at: moment(on) }) {
            Ok(BookingOutput::Closed { ended, moved }) => (ended, moved),
            other => panic!("{other:?}"),
        }
    }

    fn open(&self) -> Vec<BookingLine> {
        let every = BookingFilter::default();
        self.library.store.bookings(&every).unwrap()
    }

    /// The Item each open booking has, by the booking.
    fn copies(&self) -> Vec<(BookingId, Option<i64>)> {
        let mut copies: Vec<_> = self
            .open()
            .into_iter()
            .map(|line| (line.booking, line.item.map(|(item, _)| item.0)))
            .collect();
        copies.sort_unstable();
        copies
    }

    fn check_out(
        &self,
        patron: PatronId,
        barcode: &str,
        change: impl FnOnce(&mut CheckoutRequest),
    ) -> Result<CheckedOut, CheckoutRefusal> {
        let mut request = CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: self.library.central,
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: moment(0),
        };
        change(&mut request);
        match self.send(CirculationCommand::Checkout(request)) {
            Ok(CirculationOutput::CheckedOut(done)) => Ok(done),
            Err(CirculationRefusal::Checkout(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// What the desk is asked about the loan, nothing when it was made.
    fn asked(&self, patron: PatronId, barcode: &str) -> Vec<Confirm> {
        match self.check_out(patron, barcode, |_| {}) {
            Ok(_) => Vec::new(),
            Err(CheckoutRefusal::NeedsConfirmation(asked)) => asked,
            Err(other) => panic!("{other:?}"),
        }
    }

    fn check_in(&self, barcode: &str) -> CheckedIn {
        let returned = self.send(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: self.library.central,
            at: moment(0),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }));
        match returned {
            Ok(CirculationOutput::CheckedIn(done)) => done,
            other => panic!("{other:?}"),
        }
    }

    fn lose(&self, item: i64, (from, to): (i64, i64)) {
        self.send(CirculationCommand::SetItemStatus(ItemStatusChange {
            item: ItemId(item),
            kind: StatusKind::Lost,
            from,
            to,
            desk: None,
            price: None,
            at: moment(0),
        }))
        .unwrap();
    }

    /// How each booking that ended did, by the booking, and whether it still says whose it was.
    fn ended(&self) -> Vec<(i64, String, bool)> {
        self.library
            .store
            .readers()
            .read(|c| {
                c.prepare(
                    "SELECT id, outcome, patron_id IS NOT NULL FROM ended_bookings ORDER BY id",
                )?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect()
            })
            .unwrap()
    }
}

fn exception() -> DeskException {
    DeskException {
        reason: None,
        note: "The class was put off".to_owned(),
        authorized_by: None,
    }
}

fn taken(free_from: Option<i64>) -> impl Fn(&BookingRefused) -> bool {
    move |refusal| {
        matches!(refusal, BookingRefused::Rules(BookingRefusal::Taken { free_from: day_, .. })
            if *day_ == free_from.map(|days| day(days).at(0, 0, 0, 0)))
    }
}

#[test]
fn any_copy_takes_the_one_free_for_longest_and_the_last_refusal_says_from_when() {
    let bookings = Bookings::new(2);
    let [one, two, three] = ["1", "2", "3"].map(|card| bookings.library.patron(card));
    let first = bookings.make(one, (Some(1), (12, 14))).unwrap();
    assert_eq!((first.item, first.had), (Some(ItemId(1)), None));
    let any = bookings.make(two, (None, (5, 9))).unwrap();
    assert_eq!(any.item, Some(ItemId(2)));
    let any = bookings.make(three, (None, (5, 9))).unwrap();
    assert_eq!(any.item, Some(ItemId(1)));
    let refused = bookings.make(one, (None, (8, 9))).unwrap_err();
    assert!(taken(Some(10))(&refused), "{refused:?}");

    let title = (bookings.library.store)
        .title_bookings(bookings.library.instance, &moment(0))
        .unwrap()
        .unwrap();
    assert_eq!(title.copies.len(), 2);
    assert!(title.copies.iter().all(|copy| copy.bookable));
    assert_eq!(title.bookings.len(), 3);
    let of_one = BookingFilter {
        patron: Some(one),
        ..BookingFilter::default()
    };
    let of_one = bookings.library.store.bookings(&of_one).unwrap();
    assert_eq!(of_one.len(), 1);
    assert_eq!(of_one[0].asked_item, Some(ItemId(1)));
    let soon = BookingFilter {
        by: Some(day(6)),
        ..BookingFilter::default()
    };
    assert_eq!(bookings.library.store.bookings(&soon).unwrap().len(), 2);
}

#[test]
fn only_what_is_for_booking_is_booked() {
    let bookings = Bookings::new(2);
    let patron = bookings.library.patron("1");
    let not_for_booking = Err(BookingRefused::Rules(BookingRefusal::NotForBooking));
    bookings.for_booking(false);
    assert_eq!(bookings.make(patron, (None, (5, 9))), not_for_booking);
    let says = |bookable| {
        bookings
            .book(BookingCommand::SetItem {
                item: ItemId(2),
                bookable,
                at: moment(0),
            })
            .unwrap()
    };
    says(Some(true));
    assert_eq!(bookings.make(patron, (Some(1), (5, 9))), not_for_booking);
    let booked = bookings.make(patron, (None, (5, 9))).unwrap();
    assert_eq!(booked.item, Some(ItemId(2)));
    // No longer for booking: it stays open, without a copy, and gets it back with the word.
    let BookingOutput::Bookable(moved) = says(None) else {
        panic!("not the answer to what may be booked");
    };
    assert_eq!((moved[0].had, moved[0].item), (Some(ItemId(2)), None));
    assert_eq!(bookings.copies(), [(booked.booking, None)]);
    says(Some(true));
    assert_eq!(bookings.copies(), [(booked.booking, Some(2))]);
    // The library keeps the module on while there are bookings.
    assert_eq!(
        bookings.switch(false),
        Err(ModuleError::Refused(ModuleRefusal::OpenBookings(1)))
    );
}

#[test]
fn what_a_booking_asks_for_is_checked() {
    let bookings = Bookings::new(1);
    let patron = bookings.library.patron("1");
    let rules = |refusal| Err(BookingRefused::Rules(refusal));
    assert_eq!(
        bookings.make(patron, (None, (9, 5))),
        rules(BookingRefusal::EndsBeforeItBegins)
    );
    assert_eq!(
        bookings.make(patron, (None, (-1, 5))),
        rules(BookingRefusal::InThePast)
    );
    assert_eq!(
        bookings.make(patron, (Some(99), (5, 9))),
        Err(BookingRefused::UnknownItem)
    );
    assert_eq!(
        bookings.make(PatronId(99), (None, (5, 9))),
        Err(BookingRefused::UnknownPatron)
    );
    let elsewhere = BookingCommand::Make {
        patron,
        instance: bookings.library.instance,
        wish: BookingWish {
            pickup: BranchId(99),
            ..bookings.wish(None, (5, 9))
        },
        at: moment(0),
    };
    assert_eq!(bookings.book(elsewhere), Err(BookingRefused::NoPickupThere));
}

#[test]
fn a_booking_is_changed_once_and_cancelled_with_a_reason() {
    let bookings = Bookings::new(1);
    let patron = bookings.library.patron("1");
    let made = bookings.make_on(-2, patron, (None, (-2, 5))).unwrap();
    let change = |row_version, days| {
        bookings.book(BookingCommand::Change {
            booking: made.booking,
            row_version,
            wish: bookings.wish(Some(1), days),
            at: moment(0),
        })
    };
    let version = bookings.open()[0].row_version;
    // It began two days ago, and keeps that day.
    let Ok(BookingOutput::Booking(changed)) = change(version, (-2, 7)) else {
        panic!("not changed");
    };
    assert_eq!(changed.period.to.date(), day(7));
    assert_eq!(change(version, (-2, 8)), Err(BookingRefused::Changed));
    assert_eq!(
        change(version + 1, (-1, 8)),
        Err(BookingRefused::Rules(BookingRefusal::InThePast))
    );
    let line = bookings.open().remove(0);
    assert_eq!(line.asked_item, Some(ItemId(1)));

    let cancel = |reason| {
        bookings.book(BookingCommand::Cancel {
            booking: made.booking,
            reason,
            at: moment(0),
        })
    };
    let unknown = elzevir_app::hold_reasons::CancellationReasonId(99);
    assert_eq!(cancel(Some(unknown)), Err(BookingRefused::UnknownReason));
    cancel(None).unwrap();
    assert_eq!(cancel(None), Err(BookingRefused::NotOpen));
    assert_eq!(
        bookings.ended(),
        [(made.booking.0, "cancelled".to_owned(), true)]
    );
}

/// What Koha asks or refuses, one of the two questions of the desk here (items 11, 12 and 14).
#[test]
fn a_checkout_asks_as_the_oracle_does() {
    for case in recorded("checkout") {
        let &[begins, ends, preparation, who, refused, asks, _] = case.as_slice() else {
            panic!("{case:?}");
        };
        let [begins, ends] = [begins, ends].map(|day| day.parse::<i64>().unwrap());
        let bookings = Bookings::new(1);
        let lead = Some(preparation).filter(|days| *days != "-");
        bookings.rules(&[("bookings_lead_period", lead)]);
        let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
        bookings
            .make_on(begins.min(0), booker, (Some(1), (begins, ends)))
            .unwrap();
        let reader = if who == "own" { booker } else { other };
        let asked: Vec<_> = bookings
            .asked(reader, "0001")
            .iter()
            .map(Confirm::koha_key)
            .collect();
        let koha: Vec<_> = [refused, asks]
            .into_iter()
            .filter(|answer| *answer != "-")
            .collect();
        assert_eq!(asked, koha, "{case:?}");
    }
}

#[test]
fn a_loan_goes_until_the_day_before_the_booking() {
    let bookings = Bookings::new(1);
    let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
    bookings.rules(&[("bookings_lead_period", Some("2"))]);
    bookings.make(booker, (Some(1), (8, 9))).unwrap();
    let asked = Confirm::Booked {
        from: day(8).at(0, 0, 0, 0),
        until: Some(day(5).at(23, 59, 0, 0)),
    };
    assert_eq!(bookings.asked(other, "0001"), [asked]);
    // The whole period goes through the exception of the desk alone.
    let whole = bookings.check_out(other, "0001", |request| {
        request.confirmed = true;
        request.keep_loan_period = true;
    });
    assert!(whole.is_err(), "{whole:?}");
    let lent = bookings
        .check_out(other, "0001", |request| request.confirmed = true)
        .unwrap();
    assert_eq!(lent.due.date(), day(5));
    assert_eq!(bookings.copies()[0].1, Some(1));
}

#[test]
fn a_booking_that_began_yields_to_the_exception_of_the_desk_alone() {
    let bookings = Bookings::new(2);
    let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
    let made = bookings.make(booker, (None, (0, 4))).unwrap();
    assert_eq!(made.item, Some(ItemId(1)));
    let confirmed = bookings.check_out(other, "0001", |request| request.confirmed = true);
    assert!(confirmed.is_err(), "{confirmed:?}");
    bookings
        .check_out(other, "0001", |request| {
            request.confirmed = true;
            request.exception = Some(exception());
        })
        .unwrap();
    // In Koha the booking is cancelled; here the other copy serves it.
    assert_eq!(bookings.copies(), [(made.booking, Some(2))]);
}

/// The state of the booking after the checkout: Koha cancels the one a confirmed checkout goes
/// over (DEV-0104), which here stays open, without a copy when none is left.
#[test]
fn a_booking_ends_with_the_checkout_of_its_patron_alone() {
    for case in recorded("after") {
        let &[begins, due, who, koha, _] = case.as_slice() else {
            panic!("{case:?}");
        };
        let [begins, due] = [begins, due].map(|day| day.parse::<i64>().unwrap());
        let bookings = Bookings::new(1);
        let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
        let made = bookings
            .make_on(begins.min(0), booker, (Some(1), (begins, begins + 4)))
            .unwrap();
        let reader = if who == "own" { booker } else { other };
        bookings
            .check_out(reader, "0001", |request| {
                request.confirmed = true;
                request.keep_loan_period = true;
                request.chosen_due = Some(day(due));
                request.exception = Some(exception());
            })
            .unwrap();
        let open = bookings.copies();
        match koha {
            "completed" => {
                assert_eq!(open, [], "{case:?}");
                let ended = (made.booking.0, "collected".to_owned(), true);
                assert_eq!(bookings.ended(), [ended], "{case:?}");
            }
            "new" => assert_eq!(open, [(made.booking, Some(1))], "{case:?}"),
            "cancelled" => assert_eq!(open, [(made.booking, None)], "{case:?}"),
            other => panic!("{other}"),
        }
    }
}

#[test]
fn an_undone_checkout_opens_the_booking_again() {
    let bookings = Bookings::new(1);
    let patron = bookings.library.patron("1");
    let made = bookings.make(patron, (None, (0, 4))).unwrap();
    let lent = bookings.check_out(patron, "0001", |_| {}).unwrap();
    // The loan is for the days booked.
    assert_eq!(lent.due.date(), day(4));
    assert_eq!(bookings.copies(), []);
    bookings
        .send(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron,
            desk: bookings.library.central,
            barcode: "0001".to_owned(),
            loan: lent.loan,
            before: lent.before,
            reason: exception(),
            at: moment(0),
        })))
        .unwrap();
    assert_eq!(bookings.copies(), [(made.booking, Some(1))]);
    assert_eq!(bookings.open()[0].asked_item, None);
    assert_eq!(bookings.ended(), []);
}

#[test]
fn a_renewal_stops_at_the_booking_of_somebody_else_as_on_the_oracle() {
    for case in recorded("renewal") {
        let &[due, begins, who, _, reason] = case.as_slice() else {
            panic!("{case:?}");
        };
        let [due, begins] = [due, begins].map(|day| day.parse::<i64>().unwrap());
        let bookings = Bookings::new(1);
        let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
        let reader = if who == "own" { booker } else { other };
        bookings
            .check_out(reader, "0001", |request| request.at = moment(due - 14))
            .unwrap();
        bookings
            .make(booker, (Some(1), (begins, begins + 4)))
            .unwrap();
        let renewed = bookings.send(CirculationCommand::Renew(RenewRequest {
            barcode: "0001".to_owned(),
            override_limit: false,
            exception: None,
            chosen_due: None,
            desk: Some(bookings.library.central),
            at: moment(0),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
        }));
        match reason {
            "booked" => {
                let from = day(begins).at(0, 0, 0, 0);
                let refusal = RenewRefusal::Refused(RenewalRefusal::Booked { from });
                assert_eq!(renewed, Err(CirculationRefusal::Renew(refusal)), "{case:?}");
            }
            _ => assert!(renewed.is_ok(), "{case:?}: {renewed:?}"),
        }
    }
}

#[test]
fn a_hold_waits_for_the_copy_that_is_booked_and_the_desk_is_told() {
    let bookings = Bookings::new(1);
    let [booker, reader] = ["1", "2"].map(|card| bookings.library.patron(card));
    bookings
        .check_out(reader, "0001", |request| request.at = moment(-13))
        .unwrap();
    bookings.make(booker, (Some(1), (2, 4))).unwrap();
    let waiting = bookings.library.patron("3");
    bookings
        .library
        .hold(waiting, "0001", HoldLevel::Record, false)
        .unwrap();
    // The booking begins before the hold would stop waiting on the shelf.
    let returned = bookings.check_in("0001");
    assert_eq!(returned.hold, None);
    assert_eq!(returned.booked, None);
    // Two days to make it ready: it is set aside for the booking now.
    bookings.rules(&[("bookings_lead_period", Some("2"))]);
    let returned = bookings.check_in("0001");
    assert_eq!(
        returned.booked,
        Some((day(2).at(0, 0, 0, 0), bookings.library.central)),
        "{returned:?}"
    );
    let booking = bookings.open()[0].booking;
    bookings
        .book(BookingCommand::Cancel {
            booking,
            reason: None,
            at: moment(0),
        })
        .unwrap();
    let returned = bookings.check_in("0001");
    assert!(returned.hold.is_some(), "{returned:?}");
}

#[test]
fn the_daily_run_ends_what_nobody_collected_and_finds_another_copy() {
    let bookings = Bookings::new(2);
    let [one, two, three] = ["1", "2", "3"].map(|card| bookings.library.patron(card));
    let over = bookings.make_on(-9, one, (Some(1), (-9, -5))).unwrap();
    let any = bookings.make(two, (None, (3, 5))).unwrap();
    assert_eq!(any.item, Some(ItemId(1)));
    // A copy lost on the shelf: the act itself finds the other one.
    bookings.lose(1, (0, 1));
    assert_eq!(
        bookings.copies(),
        [(over.booking, Some(1)), (any.booking, Some(2))]
    );
    // The other copy is late from its loan on the day the booking begins.
    bookings
        .check_out(three, "0002", |request| {
            request.confirmed = true;
            request.chosen_due = Some(day(2));
        })
        .unwrap();
    let (ended, moved) = bookings.close(3);
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].booking, over.booking);
    assert_eq!(moved.len(), 1);
    assert_eq!((moved[0].had, moved[0].item), (Some(ItemId(2)), None));
    let without = BookingFilter {
        without_copy: true,
        ..BookingFilter::default()
    };
    let without = bookings.library.store.bookings(&without).unwrap();
    assert_eq!(without.len(), 1);
    assert_eq!(bookings.close(3), (Vec::new(), Vec::new()));
    // Found again, it serves the booking.
    bookings.lose(1, (1, 0));
    assert_eq!(bookings.copies(), [(any.booking, Some(1))]);
    assert_eq!(
        bookings.ended(),
        [(over.booking.0, "not_collected".to_owned(), true)]
    );
}

#[test]
fn a_booked_item_is_not_deleted() {
    let bookings = Bookings::new(2);
    let patron = bookings.library.patron("1");
    bookings.make(patron, (Some(1), (5, 9))).unwrap();
    // What is left of the copies 1 and 2.
    let left = |item: i64| {
        submit(
            &bookings.library.store,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(ItemDeletion {
                items: vec![ItemId(item)],
                delete_empty: false,
            })),
        )
        .unwrap();
        let title = (bookings.library.store)
            .title_bookings(bookings.library.instance, &moment(0))
            .unwrap()
            .unwrap();
        let items: Vec<_> = title.copies.iter().map(|copy| copy.item.0).collect();
        items
    };
    assert_eq!(left(1), [1, 2]);
    assert_eq!(left(2), [1]);
}

/// Neither patron keeps a reading history: whose the booking was leaves the log once it ended,
/// and the ended booking when the patron asks (lgpd.md, items 35 to 37).
#[test]
fn a_booking_that_ended_forgets_its_patron() {
    let bookings = Bookings::new(1);
    let patron = bookings.library.patron("1");
    let store = &bookings.library.store;
    let lines = || {
        let trail = store.trail(AuditEntity::Patron, patron.0, 0, 50).unwrap();
        trail
            .entries
            .iter()
            .filter(|line| line.kind.starts_with("bookings."))
            .count()
    };
    let forget = || {
        submit(
            store,
            WriteCommand::Patrons(PatronCommand::ForgetOwnHistory {
                patron,
                part: HistoryPart::Holds,
            }),
        )
        .unwrap();
    };
    bookings.make(patron, (None, (5, 9))).unwrap();
    forget();
    assert_eq!(lines(), 1, "the booking is open");
    bookings.close(12);
    assert_eq!(lines(), 2);
    forget();
    assert_eq!(lines(), 0);
    assert!(!bookings.ended()[0].2);
    let named: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE kind = 'bookings.make'
                 AND json_extract(command, '$.Circulation.Booking.Make.patron') IS NOT NULL",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(named, 0);
}

/// Items 25 to 27: what the patron is told, from which branch, and what is kept of it.
#[test]
fn the_patron_is_told_of_what_changes_for_them() {
    let bookings = Bookings::new(2);
    let database = bookings.library.dir.path().join("elzevir.db");
    let patron = bookings.library.patron("1");
    let edit = |sql: &str| {
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection.execute_batch(sql).unwrap();
    };
    let messages = || {
        let connection = rusqlite::Connection::open(&database).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT n.kind || ' ' || n.status || ' ' || date(x.starts) || ' ' || date(x.ends)
                        || ' ' || coalesce(x.reason, '-')
                 FROM notices n JOIN notice_bookings x ON x.notice_id = n.id ORDER BY n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap()
    };
    let days = |first, last| format!("{} {}", day(first), day(last));

    edit("UPDATE patrons SET email = NULL");
    let made = bookings.make(patron, (Some(1), (5, 6))).unwrap();
    let mut told = vec![format!("BOOKING_CONFIRMATION failed {} -", days(5, 6))];
    assert_eq!(messages(), told);

    edit("UPDATE patrons SET email = 'fulano@example.org'");
    let change = |item, wanted| {
        bookings
            .book(BookingCommand::Change {
                booking: made.booking,
                row_version: bookings.open()[0].row_version,
                wish: bookings.wish(item, wanted),
                at: moment(0),
            })
            .unwrap();
    };
    // Another copy for the same days is nothing to write about.
    change(Some(2), (5, 6));
    assert_eq!(messages(), told);
    change(Some(2), (5, 8));
    told.push(format!("BOOKING_MODIFICATION pending {} -", days(5, 8)));
    assert_eq!(messages(), told);
    bookings
        .book(BookingCommand::Cancel {
            booking: made.booking,
            reason: None,
            at: moment(0),
        })
        .unwrap();
    told.push(format!("BOOKING_CANCELLATION pending {} -", days(5, 8)));
    assert_eq!(messages(), told);
    let mails = bookings.library.store.pending_emails(10).unwrap();
    let about: Vec<_> = (mails.iter())
        .filter(|mail| matches!(mail.about, NoticeAbout::Booking(_)))
        .collect();
    assert_eq!(about.len(), 2);

    // One nobody collected ends without a word, as in Koha.
    bookings.make(patron, (Some(1), (1, 1))).unwrap();
    let before = messages().len();
    bookings.close(2);
    assert_eq!(messages().len(), before);
}

/// Item 28: the patron ends their own booking, and no other.
#[test]
fn a_patron_cancels_only_their_own_booking() {
    let bookings = Bookings::new(1);
    let [owner, other] = ["1", "2"].map(|card| bookings.library.patron(card));
    let made = bookings.make(owner, (None, (5, 6))).unwrap();
    let cancel = |patron| {
        bookings
            .library
            .store
            .patron_hold(CirculationCommand::Booking(BookingCommand::OwnCancel {
                booking: made.booking,
                patron: Some(patron),
                at: moment(0),
            }))
    };
    for _ in 0..2 {
        let refused = cancel(other).unwrap_err();
        assert!(
            matches!(
                refused,
                elzevir_app::circulation_rules::CirculationDeskError::Refused(
                    CirculationRefusal::Booking(BookingRefused::NotOpen)
                )
            ),
            "{refused:?}"
        );
    }
    assert_eq!(bookings.open().len(), 1);
    cancel(owner).unwrap();
    assert!(bookings.open().is_empty());
    assert!(cancel(owner).is_err());
}

/// What is lent by the hour is booked by the hour (items 30 to 34).
#[test]
fn a_booking_by_the_hour_stands_between_the_loans_of_the_day() {
    let bookings = Bookings::new(1);
    let [booker, other] = ["1", "2"].map(|card| bookings.library.patron(card));
    assert_eq!(
        bookings.make_by_the_hour(booker, (14, 16)),
        Err(BookingRefused::NotByTheHour)
    );
    bookings.rules(&[("lengthunit", Some("hours")), ("issuelength", Some("5"))]);
    let made = bookings.make_by_the_hour(booker, (14, 16)).unwrap();
    assert_eq!(made.period.until(), day(0).at(16, 0, 0, 0));
    // The next one begins when it is over.
    let refused = bookings.make_by_the_hour(other, (15, 17)).unwrap_err();
    assert!(
        matches!(&refused, BookingRefused::Rules(BookingRefusal::Taken { free_from, .. })
            if *free_from == Some(day(0).at(16, 0, 0, 0))),
        "{refused:?}"
    );
    bookings.make_by_the_hour(other, (16, 18)).unwrap();

    // It is 10:00, and five hours would reach it.
    let asked = Confirm::Booked {
        from: day(0).at(14, 0, 0, 0),
        until: Some(day(0).at(13, 59, 0, 0)),
    };
    assert_eq!(bookings.asked(other, "0001"), [asked]);
    let lent = bookings
        .check_out(other, "0001", |request| request.confirmed = true)
        .unwrap();
    assert_eq!(lent.due.datetime(), day(0).at(13, 59, 0, 0));
    // The loan ends in time, so both keep their copy.
    assert!(bookings.copies().iter().all(|(_, item)| *item == Some(1)));
    bookings.check_in("0001");

    // The booker comes at three, and has it until it is over.
    let three = |request: &mut CheckoutRequest| {
        request.at = moment(0).checked_add(5.hours()).unwrap();
    };
    let lent = bookings.check_out(booker, "0001", three).unwrap();
    assert_eq!(lent.due.datetime(), day(0).at(15, 59, 0, 0));
    assert_eq!(bookings.copies().len(), 1);
}
