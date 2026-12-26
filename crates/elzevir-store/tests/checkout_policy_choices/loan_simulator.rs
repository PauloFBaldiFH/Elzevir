// SPDX-License-Identifier: GPL-3.0-or-later
//! What the simulator says is what the checkout does (docs/specs/circulation/loan-simulator.md,
//! items 4 to 10).

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::circulation_rules::RuleBook as _;
use elzevir_app::loan_simulator::{
    Answer, Borrower, Lent, NothingToSimulate, Simulated, SimulatedLoan,
};
use proptest::prelude::*;

use super::*;

const BARCODE: &str = "0001";

fn simulate(
    library: &Library,
    borrower: Borrower,
    lent: Lent,
    at: &str,
) -> Result<Simulated, NothingToSimulate> {
    library
        .store
        .simulate(&SimulatedLoan {
            borrower,
            lent,
            desk: library.annex,
            by: None,
            at: format!("{at}[America/Sao_Paulo]").parse().unwrap(),
        })
        .unwrap()
}

fn close(library: &Library, branch: BranchId, weekday: u8) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
            branch,
            action: CalendarAction::CloseWeekday {
                weekday,
                text: HolidayText {
                    title: "Closed".to_owned(),
                    description: None,
                },
            },
        })),
    )
    .unwrap();
}

proptest! {
    // Each case opens a library of its own on disk, so there are few of them.
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_simulated_loan_is_the_loan_made(
        length in 1_u32..60,
        unit in prop_oneof![Just("days"), Just("hours")],
        mode in prop_oneof![Just("Days"), Just("Calendar"), Just("Datedue"), Just("Dayweek")],
        most in 0_u32..3,
        closed in proptest::option::of(0_u8..7),
        ends_with_enrolment in any::<bool>(),
        (month, day, hour) in (1_u8..=12, 1_u8..=28, 8_u8..20),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        library.item(BARCODE, ItemStatus::default());
        let (length, most) = (length.to_string(), most.to_string());
        library.rules(&[
            ("issuelength", &length),
            ("lengthunit", unit),
            ("daysmode", mode),
            ("maxissueqty", &most),
        ]);
        if let Some(weekday) = closed {
            close(&library, library.central, weekday);
            close(&library, library.annex, weekday);
        }
        if ends_with_enrolment {
            save(&library, true, 1).unwrap();
        }
        let at = format!("2026-{month:02}-{day:02}T{hour:02}:30:00-03:00");
        let told = simulate(
            &library,
            Borrower::Patron(library.patron),
            Lent::Item(BARCODE.to_owned()),
            &at,
        )
        .unwrap();
        // The simulator wrote nothing, so the desk answers as if nobody had asked.
        match library.lend(BARCODE, &at, false) {
            Ok(given) => {
                prop_assert_eq!(&told.answer, &Answer::Lends);
                prop_assert_eq!(told.due, Some(given.due));
            }
            Err(refusal) => {
                prop_assert_eq!(
                    told.answer,
                    Answer::Stops(CirculationRefusal::Checkout(refusal))
                );
            }
        }
    }
}

/// Of a category and a policy the rules alone answer, and closed days are told apart.
#[test]
fn a_category_and_a_policy_are_answered_by_the_rules() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let item = Lent::Item(BARCODE.to_owned());
    let of_patron = simulate(
        &library,
        Borrower::Patron(library.patron),
        item,
        "2026-06-01T10:00:00-03:00",
    )
    .unwrap();
    assert_eq!(of_patron.without_closed_days, None);
    let borrower = Borrower::Category(of_patron.scope.category.unwrap());
    let lent = Lent::Policy(of_patron.scope.policy.unwrap());
    let simulated = |at| simulate(&library, borrower, lent.clone(), at).unwrap();
    let told = simulated("2026-06-01T10:00:00-03:00");
    assert_eq!(told.answer, Answer::ByTheRules);
    assert_eq!(
        told.due.unwrap().to_string(),
        of_patron.due.unwrap().to_string()
    );

    // 2026-06-22 is a Monday: the due date moves, and the page says from where.
    close(&library, library.annex, 1);
    let told = simulated("2026-06-01T10:00:00-03:00");
    let open = told.without_closed_days.unwrap();
    assert_eq!(open.date(), date(2026, 6, 22));
    assert!(told.due.unwrap() > open);

    library.rules(&[("maxissueqty", "0")]);
    assert_eq!(
        simulated("2026-06-01T10:00:00-03:00").answer,
        Answer::NoLoans
    );
}

#[test]
fn there_is_nothing_to_simulate_without_the_patron_or_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let at = "2026-06-01T10:00:00-03:00";
    let item = |barcode: &str| Lent::Item(barcode.to_owned());
    assert_eq!(
        simulate(&library, Borrower::Patron(library.patron), item("9999"), at),
        Err(NothingToSimulate::UnknownBarcode)
    );
    assert_eq!(
        simulate(
            &library,
            Borrower::Patron(PatronId(9_999)),
            item(BARCODE),
            at
        ),
        Err(NothingToSimulate::UnknownPatron)
    );
}
