// SPDX-License-Identifier: GPL-3.0-or-later
//! The question of a title the patron had before (evolution roadmap item W2-29;
//! docs/specs/circulation/checkout.md, items 23g to 23i), against Koha's own code as
//! recorded by `tools/koha-parity/previous_loan.pl`.

use elzevir_domain::previous_loan::{AskPreviousLoan, PreviousLoan};

use super::hold_end::choose;
use super::on_site::{AT, lend, reading_room};
use super::*;

const ORACLE: &str = include_str!("koha-previous-loan.tsv");

/// A subscription to the only title, which makes it a serial.
const SUBSCRIPTION: &str = "INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id,
        pattern_id, value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
    SELECT 1, (SELECT id FROM instances), (SELECT min(id) FROM branches),
           (SELECT min(id) FROM serial_frequencies), (SELECT min(id) FROM serial_patterns),
           1, 0, 0, 0, 0, 0, '2026-01-01', '2026-01-01'";

/// The second copy leaves the collection, as deleting it does.
const DELETED_COPY: &str = "INSERT INTO deleted_items (id, instance_id, title, home_branch,
        holding_branch, policy_id, not_for_loan, damaged, lost, withdrawn, restricted, deleted_at)
    SELECT id, instance_id, 'Dom Casmurro', home_branch, holding_branch, policy_id, 0, 0, 0, 0, 0,
           '2026-11-01T10:00:00-03:00[America/Sao_Paulo]'
    FROM items WHERE barcode = '0002';
    DELETE FROM items WHERE barcode = '0002';";

fn ask(library: &Library, answer: AskPreviousLoan, days: u32) {
    choose(
        library,
        ChoiceKey::AskPreviousLoan,
        ChoiceValue::Option(OptionName(answer.koha_name())),
    );
    choose(
        library,
        ChoiceKey::PreviousLoanDays,
        ChoiceValue::WholeNumber(days),
    );
}

/// What the desk is asked about the loan of the first Item, without lending it.
fn asked(library: &Library) -> Vec<Confirm> {
    library.rules(&[("maxissueqty", "0")]);
    let Err(CheckoutRefusal::NeedsConfirmation(mut reasons)) = lend(library, "0001", AT, false)
    else {
        panic!("the limit of zero loans asks nothing");
    };
    reasons.retain(|reason| !matches!(reason, Confirm::PatronCannotBorrow | Confirm::TooMany(_)));
    reasons
}

struct Loans(rusqlite::Connection);

impl Loans {
    fn of(dir: &tempfile::TempDir) -> Self {
        Self(rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap())
    }

    fn run(&self, sql: &str) {
        self.0.execute_batch(sql).unwrap();
    }

    fn consent(&self, keeps: bool) {
        self.run(&format!(
            "UPDATE patrons SET reading_history = {}",
            i64::from(keeps)
        ));
    }

    /// The only loan of the patron of one of the two copies, from the recording's words.
    fn only(&self, loan: &str) {
        self.run("DELETE FROM loans; DELETE FROM returned_loans;");
        let item = if loan.starts_with("this") {
            "0001"
        } else {
            "0002"
        };
        let day = match loan {
            "none" => return,
            "other on loan" => {
                return self.run(&format!(
                    "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                     SELECT i.id, p.id, i.holding_branch, '{AT}[America/Sao_Paulo]',
                            '2026-11-19T23:59:00-03:00[America/Sao_Paulo]', 0
                     FROM items i, patrons p WHERE i.barcode = '{item}'"
                ));
            }
            // Ten and forty days before the checkout.
            days if days.ends_with(" 10") => "2026-11-02",
            _ => "2026-10-03",
        };
        self.run(&format!(
            "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                                         returned_at, return_branch_id)
             SELECT i.id, p.id, i.holding_branch,
                    '2026-09-20T10:00:00-03:00[America/Sao_Paulo]',
                    '2026-09-27T23:59:00-03:00[America/Sao_Paulo]', 0,
                    '{day}T10:00:00-03:00[America/Sao_Paulo]', i.holding_branch
             FROM items i, patrons p WHERE i.barcode = '{item}'"
        ));
    }
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`CURRENTISSUE`, `PREVISSUE`) and
/// `Koha::Patron::do_check_for_previous_checkout`. The lines of `softno` and `softyes`,
/// with nothing but the preference, answer as `hardno` and `hardyes`.
#[test]
fn a_title_had_before_asks_as_in_koha_of_who_keeps_a_reading_history() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "5");
    let loans = Loans::of(&dir);
    let mut compared = 0;
    let lines = ORACLE.lines().filter(|line| !line.starts_with('#'));
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let [preference, days, serial, loan, koha] = fields[..] else {
            panic!("{line}");
        };
        let answer = match preference {
            "hardno" | "softno" => AskPreviousLoan::Never,
            _ => AskPreviousLoan::Always,
        };
        compared += 1;
        if preference.starts_with("soft") {
            let hard = line.replacen("soft", "hard", 1);
            assert!(ORACLE.lines().any(|other| other == hard), "{line}");
            continue;
        }
        ask(&library, answer, days.parse().unwrap());
        loans.run("DELETE FROM subscriptions");
        if serial == "1" {
            loans.run(SUBSCRIPTION);
        }
        loans.only(loan);
        loans.consent(true);
        let keys = asked(&library)
            .iter()
            .map(Confirm::koha_key)
            .collect::<Vec<_>>()
            .join(",");
        let expected = if koha == "none" { "" } else { koha };
        assert_eq!(keys, expected, "{line}");
        // Without the agreement the desk is told nothing.
        loans.consent(false);
        assert_eq!(asked(&library), [], "{line}");
    }
    assert_eq!(compared, 96);
}

#[test]
fn the_answer_lends_and_a_copy_on_loan_is_asked_about_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "5");
    let loans = Loans::of(&dir);
    loans.consent(true);
    ask(&library, AskPreviousLoan::Always, 0);
    loans.only("other on loan");
    let origin = |reasons: &[Confirm]| match reasons {
        [
            Confirm::PreviousLoan {
                loan: PreviousLoan::OnLoan,
                origin,
            },
        ] => matches!(origin, Source::Institution { .. }),
        _ => false,
    };
    assert!(origin(&asked(&library)));
    choose(
        &library,
        ChoiceKey::AllowSeveralCopies,
        ChoiceValue::Boolean(false),
    );
    let reasons = asked(&library);
    assert!(
        matches!(reasons[..], [Confirm::TitleOnLoan { .. }]),
        "{reasons:?}"
    );
    library.rules(&[("maxissueqty", "5")]);
    library.lend("0001", AT, true).unwrap();
}

#[test]
fn a_copy_that_left_the_collection_was_a_loan_of_the_title_too() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "5");
    let loans = Loans::of(&dir);
    loans.consent(true);
    ask(&library, AskPreviousLoan::Always, 0);
    loans.only("other returned 40");
    loans.run(DELETED_COPY);
    assert_eq!(
        asked(&library)
            .iter()
            .map(Confirm::koha_key)
            .collect::<Vec<_>>(),
        ["PREVISSUE"]
    );
}
