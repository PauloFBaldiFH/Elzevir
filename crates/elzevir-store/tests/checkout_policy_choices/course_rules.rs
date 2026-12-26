// SPDX-License-Identifier: GPL-3.0-or-later
//! An Item set aside for a course follows the course's values until its last day, and its own
//! ones on the day after, with no task run (docs/specs/circulation/course-reserves.md,
//! section 1).

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::holds_to_pull::{PullOrder, PullPart};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_domain::catalog::{PolicyId, SublocationId};
use elzevir_domain::hold::HoldRefusal;
use elzevir_domain::holds_to_pull::PullFilter;
use elzevir_domain::renewal::RenewalRefusal;

use super::*;

/// The last day of the course, and the day after it.
const LAST: &str = "2026-11-25T09:00:00-03:00";
const AFTER: &str = "2026-11-26T09:00:00-03:00";

fn due(text: &str) -> Zoned {
    format!("{text}[America/Sao_Paulo]").parse().unwrap()
}

/// Runs SQL in the file: courses are written by the pull request that brings their screen.
fn write(dir: &tempfile::TempDir, sql: &str) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection.execute_batch(sql).unwrap();
}

/// A library that lends for fourteen days, with "Two hours" (policy 2) and the location
/// "Reserve shelf" (1). The first Item is on them from 1 to 25 November.
fn with_course(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    library.rules(&[("issuelength", "14"), ("renewalperiod", "14")]);
    write(
        dir,
        &format!(
            "INSERT INTO module_settings (module, is_on, row_version)
                 VALUES ('course_reserves', 1, 1);
             INSERT INTO circulation_policies (id, name) VALUES (2, 'Two hours');
             INSERT INTO sublocations (id, branch_id, name) VALUES (1, {}, 'Reserve shelf');
             INSERT INTO courses (id, name) VALUES (1, 'Fictional course');
             INSERT INTO course_offerings (id, course_id, first_day, last_day)
                 VALUES (1, 1, '2026-11-01', '2026-11-25');
             INSERT INTO course_item_rules (item_id, offering_id, policy_id, sublocation_id)
                 SELECT id, 1, 2, 1 FROM items WHERE barcode = '0001';",
            library.central.0
        ),
    );
    library.two_hours(&[
        ("lengthunit", "hours"),
        ("issuelength", "2"),
        ("renewalperiod", "2"),
    ]);
    library
}

impl Library {
    /// Rules of the policy of the course.
    fn two_hours(&self, values: &[(&str, &str)]) {
        let values = values
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        let scope = RuleScopeKey {
            policy: Some(PolicyId(2)),
            ..RuleScopeKey::default()
        };
        let change = CirculationCommand::SetRules(RuleChange { scope, values });
        submit(&self.store, WriteCommand::Circulation(change)).unwrap();
    }
}

#[test]
fn the_day_after_the_course_the_item_is_lent_by_its_own_rule_with_no_task_run() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    let lent = library.lend("0001", LAST, false).unwrap();
    assert_eq!(lent.due, due("2026-11-25T11:00:00-03:00"));
    // A book out of the course follows its own rule on the same day.
    let other = library.lend("0002", LAST, false).unwrap();
    assert_eq!(other.due, due("2026-12-09T23:59:00-03:00"));
    library
        .give_back("0001", library.central, "2026-11-25T10:00:00-03:00")
        .unwrap();
    let after = library.lend("0001", AFTER, false).unwrap();
    assert_eq!(after.due, due("2026-12-10T23:59:00-03:00"));
    // Nothing was written to the Item.
    assert_eq!(
        library.read::<i64>("SELECT policy_id FROM items WHERE barcode = '0001'"),
        library.read::<i64>("SELECT policy_id FROM items WHERE barcode = '0002'")
    );
}

#[test]
fn a_loan_keeps_its_due_time_and_a_renewal_uses_the_rule_of_its_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    library
        .lend("0001", "2026-11-25T18:00:00-03:00", false)
        .unwrap();
    let kept = || {
        library
            .store
            .loans(library.patron, None, date(2026, 11, 26))
            .unwrap()
            .remove(0)
            .due
    };
    assert_eq!(kept(), due("2026-11-25T20:00:00-03:00"));
    let renewed = library
        .renew("0001", "2026-11-25T19:00:00-03:00", false)
        .unwrap();
    assert_eq!(renewed.due, due("2026-11-25T22:00:00-03:00"));
    let renewed = library.renew("0001", AFTER, false).unwrap();
    assert_eq!(renewed.due, due("2026-12-09T23:59:00-03:00"));
}

#[test]
fn the_fine_and_the_limits_are_those_of_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    library.rules(&[("fine", "0.50"), ("chargeperiod", "1")]);
    library.two_hours(&[
        ("fine", "2.00"),
        ("chargeperiod", "1"),
        ("maxissueqty", "1"),
    ]);
    write(
        &dir,
        "INSERT INTO course_item_rules (item_id, offering_id, policy_id)
             SELECT id, 1, 2 FROM items WHERE barcode = '0002';",
    );
    library.lend("0001", LAST, false).unwrap();
    // The course lends one at a time; the day after, the two books are ordinary ones.
    let Err(CheckoutRefusal::NeedsConfirmation(confirm)) = library.lend("0002", LAST, false) else {
        panic!("over the limit of the course");
    };
    assert!(matches!(confirm.as_slice(), [Confirm::TooMany(_)]));
    library
        .lend("0002", "2026-11-26T07:00:00-03:00", false)
        .unwrap();
    let back = |at| library.give_back("0001", library.central, at).unwrap();
    // Four hours late on the last day, by the course's price an hour.
    assert_eq!(back("2026-11-25T15:00:00-03:00").fine, Some(Money(800)));
}

#[test]
fn a_course_that_takes_no_holds_takes_them_again_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    library.rules(&[("reservesallowed", "5"), ("holds_per_record", "1")]);
    library.two_hours(&[("reservesallowed", "0"), ("holds_per_record", "0")]);
    // Asked on 20 November, while the course runs.
    let place = || library.hold(library.patron, "0001", HoldLevel::Item, library.central);
    assert!(matches!(
        place(),
        Err(HoldRefused::Rules(
            HoldRefusal::TooManyHoldsForThisRecord { .. } | HoldRefusal::NoReservesAllowed
        ))
    ));
    write(&dir, "UPDATE course_offerings SET last_day = '2026-11-19'");
    place().unwrap();
}

#[test]
fn an_item_on_the_reserve_shelf_is_not_renewed_while_the_course_keeps_it_there() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    let shelf = NoRenewal::Location(Some(SublocationId(1)));
    let change = CirculationCommand::ChangeNoRenewal(NoRenewalChange {
        items: shelf,
        renews: false,
    });
    submit(&library.store, WriteCommand::Circulation(change)).unwrap();
    library.lend("0001", LAST, false).unwrap();
    assert_eq!(
        library.renew("0001", "2026-11-25T10:00:00-03:00", false),
        Err(RenewRefusal::Refused(RenewalRefusal::LeftOut { by: shelf }))
    );
    library.renew("0001", AFTER, false).unwrap();
}

#[test]
fn the_portal_and_the_pull_list_read_the_rule_of_the_day_they_are_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    library.rules(&[
        ("reservesallowed", "5"),
        ("holds_per_record", "2"),
        ("holdallowed", "from_any_library"),
    ]);
    library.two_hours(&[("renewalsallowed", "0"), ("holdallowed", "not_allowed")]);
    library.lend("0001", LAST, false).unwrap();
    let left = |day| library.store.loans(library.patron, None, day).unwrap()[0].renewals_left;
    assert_eq!((left(date(2026, 11, 25)), left(date(2026, 11, 26))), (0, 2));
    library
        .give_back("0001", library.central, "2026-11-25T10:00:00-03:00")
        .unwrap();
    library
        .hold(library.patron, "0002", HoldLevel::Record, library.central)
        .unwrap();
    let pulled = |today| {
        let filter = PullFilter {
            first: date(2026, 11, 1),
            last: date(2026, 11, 30),
            branch: None,
        };
        let page = library
            .store
            .holds_to_pull(filter, today, PullOrder::Shelf, PullPart::Whole)
            .unwrap();
        let mut barcodes: Vec<String> = page
            .rows
            .iter()
            .flat_map(|row| row.items.iter().map(|item| item.barcode.clone()))
            .collect();
        barcodes.sort();
        barcodes
    };
    assert_eq!(pulled(date(2026, 11, 25)), ["0002", "0003"]);
    assert_eq!(pulled(date(2026, 11, 26)), ["0001", "0002", "0003"]);
}

#[test]
fn what_a_course_names_is_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let library = with_course(&dir);
    for entry in [
        RegistryEntry::Policy(PolicyId(2)),
        RegistryEntry::Sublocation(SublocationId(1)),
    ] {
        let delete = CatalogCommand::ChangeRegistry(RegistryChange::Delete(entry));
        let refused = submit(&library.store, WriteCommand::Catalog(delete));
        assert!(
            matches!(refused, Err(CommandFailed::Rejected(_))),
            "{refused:?}"
        );
    }
}
