// SPDX-License-Identifier: GPL-3.0-or-later
//! A fine left growing by an older loan of the same Item, as the switch from Koha may bring, is
//! not taken for the fine of the loan that ends (docs/specs/circulation/account.md, item 7a).

use super::lost_items::{lose, overdue, saved};
use super::*;

/// What Koha did, recorded by `tools/koha-parity/audit_code_cases.pl`.
const RECORDED: &str = include_str!("../data/koha-audit-code-cases.tsv");

/// A growing fine of 7.00 of the same patron and Item, of no loan.
fn stray(library: &Library) {
    rusqlite::Connection::open(library.read::<String>("SELECT file FROM pragma_database_list"))
        .unwrap()
        .execute_batch(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding, item_id,
                                        created_at, updated_at)
             SELECT p.id, 'OVERDUE', 'UNRETURNED', 700, 700, i.id,
                    '2026-01-10T10:00:00-03:00[America/Sao_Paulo]',
                    '2026-01-10T10:00:00-03:00[America/Sao_Paulo]'
             FROM patrons p, items i WHERE i.barcode = '0001'",
        )
        .unwrap();
}

/// The fines of the Item as the recorder writes them.
fn fines(library: &Library) -> String {
    library.read(
        "SELECT group_concat(row_number || ' ' || of || ' ' || status || ' ' || amount || ' '
                             || outstanding, ', ')
         FROM (SELECT row_number() OVER (ORDER BY id) AS row_number,
                      CASE WHEN loan_id IS NULL THEN 'none' ELSE 'loan' END AS of,
                      status, amount, outstanding
               FROM account_lines WHERE debit_type = 'OVERDUE' ORDER BY id)",
    )
}

/// An Item lent and late, with a fine of 4.00, and the stray one before or after it.
fn late(dir: &tempfile::TempDir, old: &str) -> Library {
    let library = library(dir);
    library.rules(&[
        ("maxissueqty", "9"),
        ("issuelength", "7"),
        ("fine", "4.00"),
        ("chargeperiod", "1"),
    ]);
    library.item("0001", ItemStatus::default());
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    if old == "older" {
        stray(&library);
    }
    charge_overdues(&library, "2026-11-27T10:00:00-03:00");
    if old == "newer" {
        stray(&library);
    }
    library
}

/// Koha closes the fine with the lowest number and leaves the other growing for ever. Here each
/// one says what it is: the loan is over, and the one the old fine was of ended long ago.
#[test]
fn a_return_stops_the_fine_of_its_loan_and_any_left_growing_before() {
    let mut compared = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("line\t")) {
        let row: Vec<&str> = line.split('\t').collect();
        let [_, old, before, koha] = row[..] else {
            panic!("{line}");
        };
        let dir = tempfile::tempdir().unwrap();
        let library = late(&dir, old);
        assert_eq!(fines(&library), before, "{line}");
        library
            .give_back("0001", library.annex, "2026-11-27T10:00:00-03:00")
            .unwrap();
        assert_eq!(
            fines(&library),
            koha.replace("UNRETURNED", "RETURNED"),
            "{line}"
        );
        compared += 1;
    }
    assert_eq!(compared, 3);
}

/// The loss stops and forgives the fine of the loan it ends, and the renewal the same.
#[test]
fn a_loss_and_a_renewal_touch_the_fine_of_their_loan() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, "older");
    saved(
        &library,
        ChoiceKey::ForgiveLostItemFine,
        ChoiceValue::Boolean(true),
    );
    lose(&library);
    assert_eq!(
        fines(&library),
        "1 none RETURNED 700 700, 2 loan LOST 400 0"
    );

    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, "older");
    library.rules(&[("renewalsallowed", "5")]);
    library
        .renew("0001", "2026-11-27T11:00:00-03:00", true)
        .unwrap();
    assert_eq!(
        fines(&library),
        "1 none RETURNED 700 700, 2 loan RENEWED 400 400"
    );
}

/// Where a fine paid whole renews its loan, paying the old one renews nothing: it is not the fine
/// of this loan.
#[test]
fn paying_the_fine_of_an_older_loan_does_not_renew_this_one() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, "older");
    library.rules(&[("renewalsallowed", "5")]);
    hold_end::choose(
        &library,
        ChoiceKey::RenewWhenFineIsPaid,
        ChoiceValue::Boolean(true),
    );
    let lines: Vec<i64> = ["min", "max"]
        .map(|which| library.read(&format!("SELECT {which}(id) FROM account_lines")))
        .into();
    for (line, amount, renewed) in [(lines[0], 700, 0), (lines[1], 400, 1)] {
        let paid = pay(&library, PaymentKind::Payment, amount, &[line]).unwrap();
        assert_eq!(paid.renewals.len(), renewed, "{amount}");
    }
}
