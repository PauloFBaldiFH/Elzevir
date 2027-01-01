// SPDX-License-Identifier: GPL-3.0-or-later
//! A fine left growing by an older loan of the same Item, as the switch from Koha may bring, is
//! not taken for the fine of the loan that ends (docs/specs/circulation/account.md, item 7a), and
//! the days a loss is counted from (docs/specs/circulation/lost-items.md, item 16).

use elzevir_app::item_status::NoRefund;
use elzevir_domain::account::{Reduction, RefundTo};
use jiff::ToSpan;

use super::super::checkout_reductions::{asked, reduce};
use super::lost_items::{lose, overdue, saved};
use super::*;

/// What Koha did, recorded by `tools/koha-parity/audit_code_cases.pl`.
const RECORDED: &str = include_str!("../data/koha-audit-code-cases.tsv");

fn write(library: &Library, sql: &str) {
    rusqlite::Connection::open(library.read::<String>("SELECT file FROM pragma_database_list"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

/// A growing fine of 7.00 of the same patron and Item, of no loan.
fn stray(library: &Library) {
    write(
        library,
        "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding, item_id,
                                    created_at, updated_at)
         SELECT p.id, 'OVERDUE', 'UNRETURNED', 700, 700, i.id,
                '2026-01-10T10:00:00-03:00[America/Sao_Paulo]',
                '2026-01-10T10:00:00-03:00[America/Sao_Paulo]'
         FROM patrons p, items i WHERE i.barcode = '0001'",
    );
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

    // The only fine growing says it is of an earlier loan: the loss neither takes nor forgives it.
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, "none");
    write(&library, "UPDATE account_lines SET loan_id = loan_id + 90");
    saved(
        &library,
        ChoiceKey::ForgiveLostItemFine,
        ChoiceValue::Boolean(true),
    );
    lose(&library);
    assert_eq!(fines(&library), "1 loan RETURNED 400 400");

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

/// A return kept by a desk without a server, made before the loss and sent after it, came on
/// time.
#[test]
fn an_item_returned_before_it_was_lost_is_not_late_for_the_refund() {
    let dir = tempfile::tempdir().unwrap();
    let library = overdue(&dir);
    saved(
        &library,
        ChoiceKey::LostRefundDays,
        ChoiceValue::WholeNumber(30),
    );
    let lost_at = "2027-02-10T10:00:00-03:00";
    set_status(&library, "0001", (StatusKind::Lost, 0, 1), lost_at).unwrap();
    let back = library
        .give_back("0001", library.central, "2026-12-28T10:00:00-03:00")
        .unwrap();
    assert_eq!(back.found.no_refund, None);
    assert_eq!(back.found.lost_refunded, Some(Money(4500)));
}

/// The term of a loss paid whole is counted from the last movement of the charge, so money given
/// back at the account starts it again, as in Koha; what had been given back does not go twice
/// (DEV-0059), where Koha gives the whole charge.
#[test]
fn the_term_of_a_paid_loss_counts_from_its_last_movement_as_in_koha() {
    let mut compared = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("refund\t")) {
        let row: Vec<&str> = line.split('\t').collect();
        let [_, paid_ago, back, back_ago, _, after] = row[..] else {
            panic!("{line}");
        };
        let days = |text: &str| text.parse::<i64>().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let library = overdue(&dir);
        saved(
            &library,
            ChoiceKey::PaidLostRefundDays,
            ChoiceValue::WholeNumber(60),
        );
        lose(&library);
        let lost = debit_of(&library, "0001", "LOST");
        // Paid on 2026-12-22.
        let paid: Zoned = "2026-12-22T12:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        pay(&library, PaymentKind::Payment, 4500, &[lost]).unwrap();
        let found_at = paid.checked_add(days(paid_ago).days()).unwrap();
        let (back, to) = match back.strip_suffix(" paid out") {
            Some(back) => (back, RefundTo::Patron),
            None => (back, RefundTo::Credit),
        };
        let given = days(back) * 100;
        if given > 0 {
            let mut refund = asked(&library, lost, Reduction::Refund(to), given, 1);
            refund.at = found_at.checked_sub(days(back_ago).days()).unwrap();
            reduce(&library, refund).unwrap();
        }
        let at = found_at.strftime("%Y-%m-%dT%H:%M:%S-03:00").to_string();
        let found = library
            .give_back("0001", library.central, &at)
            .unwrap()
            .found;
        let koha_gives = after.contains("LOST_FOUND");
        assert_eq!(
            found.lost_refunded,
            koha_gives.then_some(Money(4500 - given)),
            "{line}"
        );
        assert_eq!(
            matches!(found.no_refund, Some(NoRefund::PaidLongAgo { .. })),
            !koha_gives,
            "{line}"
        );
        compared += 1;
    }
    assert_eq!(compared, 8);
}
