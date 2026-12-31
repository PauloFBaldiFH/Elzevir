// SPDX-License-Identifier: GPL-3.0-or-later
//! The kinds of debt that do not count to the limit of loans and renewals
//! (docs/specs/circulation/account.md, item 8a; Koha: `restricts_checkouts` of each debit
//! type): the desk, the renewal, the situation and the previews leave them out, and the
//! account goes on asking for them.

use elzevir_app::circulation_settings::{MoneyLimit, OptionSet};
use elzevir_app::loans::LoanDesk;
use rusqlite::Connection;

use super::debt::{limit, owing, save_money};
use super::*;

const NOT_COUNTED: Choice = Choice(ChoiceKey::DebtsNotCounted);
const AT: &str = "2026-11-11T10:00:00-03:00";

fn kinds(codes: &str) -> ChoiceValue {
    ChoiceValue::OptionSet(OptionSet::from_text(codes).unwrap())
}

fn spare(library: &Library, codes: &str) {
    save_money(library, NOT_COUNTED, kinds(codes), Some("board decision")).unwrap();
}

/// What the line that came from Koha says of itself, for a kind the library made there.
fn came_saying(dir: &tempfile::TempDir, counts: Option<bool>) {
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE account_lines SET counts_to_loans = ?1", [counts])
        .unwrap();
}

/// What the patron owes, and what of it the loans count.
fn owes(library: &Library) -> (Money, Money) {
    let store = &library.store;
    (
        store.owed(library.patron).unwrap(),
        store.owed_for_loans(library.patron).unwrap(),
    )
}

#[test]
fn a_kind_left_out_does_not_stop_the_loan_and_stays_owed() {
    let dir = tempfile::tempdir().unwrap();
    // Koha's limit of 5.00, and a fine of 6.00.
    let library = owing(&dir);
    library.lend("0001", AT, true).unwrap_err();
    let store = &library.store;
    assert_eq!(
        store
            .impact(ChoiceKey::DebtsNotCounted, kinds("OVERDUE"), &previewed())
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 1, after: 0 })
    );
    // Another kind changes nothing for a fine, and the name of one inside another neither.
    spare(&library, "LOST,RENT");
    assert_eq!(owes(&library), (Money(600), Money(600)));
    library.lend("0001", AT, true).unwrap_err();

    spare(&library, "OVERDUE");
    assert_eq!(owes(&library), (Money(600), Money(0)));
    // Not even a question about the debt (`AllFinesNeedOverride` asks about what counts).
    library.lend("0001", AT, false).unwrap();
    assert_eq!(
        store
            .impact(ChoiceKey::CheckoutDebtLimit, limit(0), &previewed())
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 0, after: 0 })
    );

    spare(&library, "");
    library.item("0003", ItemStatus::default());
    library.lend("0003", AT, true).unwrap_err();
}

#[test]
fn a_line_from_koha_says_itself_whether_it_counts() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    came_saying(&dir, Some(false));
    assert_eq!(owes(&library), (Money(600), Money(0)));
    library.lend("0001", AT, false).unwrap();
    // A kind Koha counted goes on counting, though the library lets its own kind go.
    came_saying(&dir, Some(true));
    spare(&library, "OVERDUE");
    assert_eq!(owes(&library), (Money(600), Money(600)));
    came_saying(&dir, None);
    assert_eq!(owes(&library), (Money(600), Money(0)));
}

/// The renewal counts the same debts, when unused credits do not lower them; with the credits
/// it looks at the whole balance, as Koha does.
#[test]
fn a_kind_left_out_does_not_stop_the_renewal_that_counts_debts_alone() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.rules(&[("renewalsallowed", "5"), ("renewalperiod", "7")]);
    let no_limit = ChoiceValue::MoneyLimit(MoneyLimit::NoLimit);
    let checkout = Choice(ChoiceKey::CheckoutDebtLimit);
    save_money(&library, checkout, no_limit, Some("to test renewals")).unwrap();
    library.lend("0001", AT, true).unwrap();
    let renewal = Choice(ChoiceKey::RenewalDebtLimit);
    save_money(&library, renewal, limit(100), Some("tight")).unwrap();
    spare(&library, "OVERDUE");
    let renew = || library.renew("0001", "2026-11-12T10:00:00-03:00", false);
    assert!(matches!(
        renew(),
        Err(RenewRefusal::Refused(RenewalRefusal::TooMuchOwing { .. }))
    ));
    let credits = Choice(ChoiceKey::CreditsLowerRenewalDebt);
    save_money(
        &library,
        credits,
        ChoiceValue::Boolean(false),
        Some("debts alone"),
    )
    .unwrap();
    renew().unwrap();
}

#[test]
fn the_situation_of_the_patron_leaves_it_out_too() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let situation = || {
        let now = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
        let read = library
            .store
            .situation(library.patron, library.central, &now);
        read.unwrap().unwrap()
    };
    assert!(!situation().is_empty());
    spare(&library, "OVERDUE");
    assert!(situation().is_empty(), "{:?}", situation());
}
