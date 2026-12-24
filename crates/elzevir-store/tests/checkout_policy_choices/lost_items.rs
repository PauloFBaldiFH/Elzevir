// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about the money of a lost Item (docs/specs/circulation/lost-items.md, items 4
//! and 16): whether the loss is charged and the fine forgiven, and until when a charge is
//! given back.

use elzevir_app::item_status::NoRefund;
use elzevir_domain::patron::PatronCategoryId;
use jiff::ToSpan;

use super::*;

const LOST: &str = "2026-11-30T10:00:00-03:00";

fn saved(library: &Library, choice: ChoiceKey, value: ChoiceValue) {
    change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: library.store.rows().unwrap().version(choice),
            reason: Some("Decisão da direção".to_owned()),
        },
    )
    .unwrap();
}

/// A library with one Item on loan, due on 2026-11-26, and a fine of 1.00 still growing.
fn overdue(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.rules(&[
        ("maxissueqty", "9"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
        ("lost_item_processing_fee", "3.00"),
    ]);
    library.priced_item("0001", ItemStatus::default(), Some(Money(4500)));
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    charge_overdues(&library, "2026-11-28T10:00:00-03:00");
    library
}

fn lose(library: &Library) -> ItemStatusChanged {
    set_status(library, "0001", (StatusKind::Lost, 0, 1), LOST).unwrap()
}

fn find(library: &Library, at: &str) -> LostFound {
    library
        .give_back("0001", library.central, at)
        .unwrap()
        .found
}

/// Koha: `C4::Circulation::LostItem` with `WhenLostChargeReplacementFee` off.
#[test]
fn a_library_that_does_not_charge_the_loss_only_ends_the_loan() {
    let dir = tempfile::tempdir().unwrap();
    let library = overdue(&dir);
    saved(
        &library,
        ChoiceKey::ChargeLostItems,
        ChoiceValue::Boolean(false),
    );
    assert_eq!(
        lose(&library),
        ItemStatusChanged {
            loan_ended: true,
            ..ItemStatusChanged::default()
        }
    );
    assert_eq!(item_lines(&library, "0001"), "OVERDUE LOST 100 100");
}

/// Koha: `_FixOverduesOnReturn` with `WhenLostForgiveFine`, and the finding that voids the
/// `FORGIVEN` credit under the rule `restore`.
#[test]
fn a_fine_forgiven_at_the_loss_is_owed_again_when_the_rule_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = overdue(&dir);
    saved(
        &library,
        ChoiceKey::ForgiveLostItemFine,
        ChoiceValue::Boolean(true),
    );
    assert_eq!(lose(&library).forgiven, Some(Money(100)));
    assert_eq!(
        item_lines(&library, "0001"),
        "OVERDUE LOST 100 0, FORGIVEN - -100 0, PROCESSING - 300 300, LOST - 4500 4500"
    );
    library.rules(&[("lostreturn", "restore")]);
    assert!(find(&library, "2026-12-05T10:00:00-03:00").restored);
    assert_eq!(
        item_lines(&library, "0001"),
        "OVERDUE FOUND 100 100, FORGIVEN VOID -100 0, PROCESSING FOUND 300 0, \
         LOST FOUND 4500 0, LOST_FOUND - -4500 0, PROCESSING_FOUND - -300 0"
    );
}

/// Koha: `NoRefundOnLostReturnedItemsAge` refunds only while the days are fewer than it.
#[test]
fn an_item_back_on_the_last_day_of_the_term_gives_nothing_back() {
    for (at, given) in [
        // 29 days after the loss, by the calendar; then 30.
        ("2026-12-29T23:00:00-03:00", true),
        ("2026-12-30T08:00:00-03:00", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = overdue(&dir);
        saved(
            &library,
            ChoiceKey::LostRefundDays,
            ChoiceValue::WholeNumber(30),
        );
        lose(&library);
        let found = find(&library, at);
        assert_eq!(found.lost_refunded.is_some(), given, "{at}");
        assert_eq!(
            found.no_refund,
            (!given).then_some(NoRefund::CameBackLate {
                days: 30,
                limit: 30
            })
        );
        if !given {
            // The Item is found, and its charges stay as they were.
            assert_eq!(
                item_lines(&library, "0001"),
                "OVERDUE LOST 100 100, PROCESSING - 300 300, LOST - 4500 4500"
            );
            assert_eq!(
                library.read::<i64>("SELECT lost FROM items WHERE barcode = '0001'"),
                0
            );
        }
    }
}

/// Koha: `NoRefundOnLostFinesPaidAge` keeps only a charge paid whole, more days ago than it.
#[test]
fn a_replacement_paid_long_ago_is_not_given_back() {
    for (paid, at, given) in [
        (4500, "2027-01-21T08:00:00-03:00", true),
        (4500, "2027-01-22T08:00:00-03:00", false),
        // Part of it is still owed: given back however long ago the rest was paid.
        (4400, "2027-01-22T08:00:00-03:00", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = overdue(&dir);
        saved(
            &library,
            ChoiceKey::PaidLostRefundDays,
            ChoiceValue::WholeNumber(30),
        );
        lose(&library);
        let lost = debit_of(&library, "0001", "LOST");
        // Paid on 2026-12-22.
        pay(&library, PaymentKind::Payment, paid, &[lost]).unwrap();
        let found = find(&library, at);
        assert_eq!(found.lost_refunded.is_some(), given, "{paid} {at}");
        assert_eq!(
            found.no_refund,
            (!given).then_some(NoRefund::PaidLongAgo {
                days: 31,
                limit: 30
            })
        );
        // The processing fee stays too, as Koha stops there.
        assert_eq!(found.processing_refunded.is_some(), given);
    }
}

/// The periodic run charges and forgives by the same choices.
#[test]
fn the_long_overdue_run_follows_the_choices() {
    let dir = tempfile::tempdir().unwrap();
    let library = overdue(&dir);
    saved(
        &library,
        ChoiceKey::ChargeLostItems,
        ChoiceValue::Boolean(false),
    );
    saved(
        &library,
        ChoiceKey::ForgiveLostItemFine,
        ChoiceValue::Boolean(true),
    );
    let settings = LongOverdueSettings {
        days: 30,
        max_days: DEFAULT_MAX_DAYS,
        lost_status: 1,
        charge: true,
        mark_returned: false,
        skip_lost_statuses: Vec::new(),
    };
    let marked = mark_long_overdue(&library, "2026-12-27T10:00:00-03:00", settings);
    assert_eq!((marked.lost, marked.charged), (1, 0));
    assert_eq!(
        item_lines(&library, "0001"),
        "OVERDUE LOST 100 0, FORGIVEN - -100 0"
    );
}

/// The run leaves alone the category the library spared and the lost statuses it keeps out
/// (account.md, items 20 and 25a).
#[test]
fn the_long_overdue_run_spares_a_category_and_a_lost_status() {
    let dir = tempfile::tempdir().unwrap();
    let library = overdue(&dir);
    let run = |skip: &[i64]| {
        let settings = LongOverdueSettings {
            days: 30,
            max_days: DEFAULT_MAX_DAYS,
            lost_status: 1,
            charge: false,
            mark_returned: false,
            skip_lost_statuses: skip.to_vec(),
        };
        mark_long_overdue(&library, "2026-12-27T10:00:00-03:00", settings).lost
    };
    let category = PatronCategoryId(library.read("SELECT category_id FROM patrons LIMIT 1"));
    let spare = |spared| {
        let change =
            PatronCommand::ChangeCategory(CategoryChange::SetLongOverdue { category, spared });
        submit(&library.store, WriteCommand::Patrons(change)).unwrap();
    };
    spare(true);
    assert_eq!(run(&[]), 0);
    spare(false);
    // Not lost is a status like any other for the list, as in Koha's SQL.
    assert_eq!(run(&[0]), 0);
    assert_eq!(run(&[4]), 1);
}

/// What Koha wrote on the account, recorded by `tools/koha-parity/lost_items.pl`.
const ORACLE: &str = include_str!("../data/koha-lost-items-oracle.tsv");

/// Every line of the account: type, status, amount and what is still owed.
fn account(library: &Library) -> String {
    library.read(
        "SELECT group_concat(coalesce(debit_type, credit_type) || ' ' || coalesce(status, '-')
                             || ' ' || amount || ' ' || outstanding, ', ')
         FROM (SELECT * FROM account_lines ORDER BY id)",
    )
}

/// Koha: `C4::Circulation::LostItem`, then `Koha::Item::store` finding the Item, under each
/// choice, on the days around each term.
#[test]
fn losing_and_finding_write_the_same_account_lines_as_koha() {
    let cases: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(cases.len(), 34);
    for case in cases {
        let [
            charge,
            forgive,
            term,
            paid_term,
            credits,
            rule,
            days,
            paid,
            paid_days,
            lost,
            found,
        ] = case[..]
        else {
            panic!("{case:?}");
        };
        let number = |text: &str| text.parse::<i64>().unwrap();
        // `pay` pays on 2026-12-22, so the Item is found that many days later.
        let found_at: Zoned = "2026-12-22T12:00:00-03:00[America/Sao_Paulo]"
            .parse::<Zoned>()
            .unwrap()
            .checked_add(number(paid_days).days())
            .unwrap();
        let lost_at = found_at.checked_sub(number(days).days()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let library = overdue(&dir);
        library.rules(&[("lostreturn", rule)]);
        let whole = |text| ChoiceValue::WholeNumber(u32::try_from(number(text)).unwrap());
        for (choice, value) in [
            (
                ChoiceKey::ChargeLostItems,
                ChoiceValue::Boolean(charge == "1"),
            ),
            (
                ChoiceKey::ForgiveLostItemFine,
                ChoiceValue::Boolean(forgive == "1"),
            ),
            (ChoiceKey::LostRefundDays, whole(term)),
            (ChoiceKey::PaidLostRefundDays, whole(paid_term)),
            (
                ChoiceKey::AutoUseCredits,
                ChoiceValue::Boolean(credits == "1"),
            ),
        ] {
            saved(&library, choice, value);
        }
        let moment = |at: &Zoned| at.strftime("%Y-%m-%dT%H:%M:%S-03:00").to_string();
        set_status(
            &library,
            "0001",
            (StatusKind::Lost, 0, 1),
            &moment(&lost_at),
        )
        .unwrap();
        assert_eq!(account(&library), lost, "{case:?}");
        if number(paid) > 0 {
            let line = debit_of(&library, "0001", "LOST");
            pay(&library, PaymentKind::Payment, number(paid), &[line]).unwrap();
        }
        set_status(
            &library,
            "0001",
            (StatusKind::Lost, 1, 0),
            &moment(&found_at),
        )
        .unwrap();
        assert_eq!(account(&library), found, "{case:?}");
    }
}
