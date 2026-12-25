// SPDX-License-Identifier: GPL-3.0-or-later
//! What on-site loans count for and become (evolution roadmap item W2-29;
//! docs/specs/circulation/checkout.md, items 4 and 23).

use super::hold_end::choose;
use super::*;

pub(super) const AT: &str = "2026-11-12T10:00:00-03:00";
const LATER: &str = "2026-11-12T10:06:00-03:00";

/// Three Items and a patron who may have `loans` loans and one on-site loan.
pub(super) fn reading_room(dir: &tempfile::TempDir, loans: &str) -> Library {
    let library = library(dir);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, ItemStatus::default());
    }
    library.rules(&[
        ("maxissueqty", loans),
        ("maxonsiteissueqty", "1"),
        ("issuelength", "7"),
        ("fine", "1"),
        ("chargeperiod", "1"),
    ]);
    library
}

pub(super) fn lend(
    library: &Library,
    barcode: &str,
    at: &str,
    on_site: bool,
) -> Result<CheckedOut, CheckoutRefusal> {
    let request = CheckoutRequest {
        patron: library.patron,
        barcode: barcode.to_owned(),
        desk: library.annex,
        on_site,
        confirmed: false,
        exception: None,
        keep_loan_period: false,
        chosen_due: None,
        automatic_renewal: false,
        later_in_list: false,
        at: format!("{at}[America/Sao_Paulo]").parse().unwrap(),
    };
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkout(request)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// The loans open and ended of the library, on-site ones first.
fn loans(dir: &tempfile::TempDir) -> [(i64, i64); 2] {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    ["loans", "returned_loans"].map(|table| {
        connection
            .query_row(
                &format!("SELECT total(on_site), total(1 - on_site) FROM {table}"),
                [],
                |row| {
                    let (on_site, regular): (f64, f64) = (row.get(0)?, row.get(1)?);
                    #[expect(clippy::cast_possible_truncation, reason = "a small count")]
                    Ok((on_site as i64, regular as i64))
                },
            )
            .unwrap()
    })
}

#[test]
fn an_on_site_loan_leaves_the_loan_limit_free_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "1");
    lend(&library, "0001", AT, true).unwrap();
    // Koha's default: the on-site loan takes the only place.
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = lend(&library, "0002", AT, false) else {
        panic!("lent over the limit");
    };
    assert!(matches!(asked[..], [Confirm::TooMany(_)]), "{asked:?}");
    let now = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
    let situation = || {
        let read = library.store.situation(library.patron, library.annex, &now);
        read.unwrap().unwrap()
    };
    choose(
        &library,
        ChoiceKey::OnSiteCountsInLimit,
        ChoiceValue::Boolean(false),
    );
    assert!(situation().is_empty(), "{:?}", situation());
    lend(&library, "0002", AT, false).unwrap();
    // The on-site loan still has a limit of its own.
    assert!(lend(&library, "0003", AT, true).is_err());
}

#[test]
fn an_on_site_loan_becomes_a_regular_one_only_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "1");
    lend(&library, "0001", AT, true).unwrap();
    let renew = Err(CheckoutRefusal::NeedsConfirmation(vec![Confirm::Renew]));
    assert_eq!(lend(&library, "0001", LATER, false), renew);
    choose(
        &library,
        ChoiceKey::SwitchOnSite,
        ChoiceValue::Boolean(true),
    );
    // The reader that beeped twice does not send the book home, nor does a second on-site
    // checkout.
    assert_eq!(lend(&library, "0001", AT, false), renew);
    assert_eq!(lend(&library, "0001", LATER, true), renew);
    assert_eq!(loans(&dir), [(1, 0), (0, 0)]);
    let done = lend(&library, "0001", LATER, false).unwrap();
    assert_eq!(done.alerts, [Alert::SwitchedFromOnSite]);
    assert_eq!(done.returned_from, None);
    assert_eq!(done.due.date(), date(2026, 11, 19));
    // Both loans stay in the History.
    assert_eq!(loans(&dir), [(0, 1), (1, 0)]);
}

#[test]
fn a_late_on_site_loan_is_fined_as_it_becomes_a_regular_one() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "5");
    choose(
        &library,
        ChoiceKey::SwitchOnSite,
        ChoiceValue::Boolean(true),
    );
    lend(&library, "0001", AT, true).unwrap();
    lend(&library, "0001", "2026-11-16T10:00:00-03:00", false).unwrap();
    assert_eq!(loans(&dir), [(0, 1), (1, 0)]);
    let now = "2026-11-16T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let lines = library
        .store
        .situation(library.patron, library.annex, &now)
        .unwrap()
        .unwrap();
    assert!(!lines.is_empty(), "the late on-site loan left no debt");
}
