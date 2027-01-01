// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about the money of a lost Item (docs/specs/circulation/lost-items.md, items 4
//! and 16): whether the loss is charged and the fine forgiven, and until when a charge is
//! given back.

use elzevir_app::item_status::{NoRefund, NotCharged};
use elzevir_app::loss_charges::{LossCharge, LossChargeChange, LossChargeRefusal};
use elzevir_domain::catalog::PolicyId;
use elzevir_domain::patron::PatronCategoryId;
use jiff::ToSpan;

use super::*;

const LOST: &str = "2026-11-30T10:00:00-03:00";

pub(super) fn saved(library: &Library, choice: ChoiceKey, value: ChoiceValue) {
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
pub(super) fn overdue(dir: &tempfile::TempDir) -> Library {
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

pub(super) fn lose(library: &Library) -> ItemStatusChanged {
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
            not_charged: Some(NotCharged::ByChoice),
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
            // The Item is found, and its charges are settled with all they owed (DEV-0063).
            assert_eq!(
                item_lines(&library, "0001"),
                "OVERDUE LOST 100 100, PROCESSING FOUND 300 300, LOST FOUND 4500 4500"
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
        // Koha leaves the charges that it does not give back open to another finding
        // (DEV-0063).
        let found = found
            .replace("PROCESSING - ", "PROCESSING FOUND ")
            .replace("LOST - ", "LOST FOUND ");
        assert_eq!(account(&library), found, "{case:?}");
    }
}

/// The policy of the library's Items.
fn policy_of(library: &Library) -> PolicyId {
    PolicyId(library.read("SELECT min(id) FROM circulation_policies"))
}

/// Every case of `tools/koha-parity/default_replacement_cost.pl`: what the loss charges, by
/// the Item's price, the policy's and the note, and where a capped fine stops. A policy
/// has a price only above zero, and a preference turned off is a policy without a price.
/// The fine stops elsewhere in the four cases of `DEV-0027`.
#[test]
fn the_policy_answers_for_an_item_without_a_price_as_koha_does() {
    let mut compared = 0;
    for line in include_str!("../data/koha-default-replacement-cost-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let [used, price, of_type, note, charged, capped] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line:?}");
        };
        let cents = |text: &str| text.parse::<i64>().ok().map(Money);
        let of_policy = cents(of_type).filter(|cost| used == "1" && cost.0 > 0);
        let capped = match (used, price, of_type) {
            ("1", "-", "0") => "10000",
            ("1", "0", "-") => "0",
            _ => capped,
        };
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        library.rules(&[
            ("maxissueqty", "9"),
            ("issuelength", "7"),
            ("fine", "10"),
            ("chargeperiod", "1"),
            ("cap_fine_to_replacement_price", "1"),
            ("lost_item_processing_fee", "3.00"),
        ]);
        library.priced_item("0001", ItemStatus::default(), cents(price));
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetLossCharge(LossChargeChange {
                policy: policy_of(&library),
                charge: LossCharge {
                    default_price: of_policy,
                    fee_note: Some(note.to_owned()).filter(|note| note != "-"),
                },
            })),
        )
        .unwrap();
        library
            .lend("0001", "2026-10-26T10:00:00-03:00", false)
            .unwrap();
        // Due on November 2: ten days late.
        charge_overdues(&library, "2026-11-12T23:59:00-03:00");
        let fine: i64 = library.read(
            "SELECT coalesce(sum(amount), 0) FROM account_lines WHERE debit_type = 'OVERDUE'",
        );
        assert_eq!(fine, cents(capped).unwrap().0, "{line}");
        lose(&library);
        let lines: String = library.read(
            "SELECT group_concat(debit_type || ' ' || amount || ' ' || coalesce(note, '-'), ', ')
             FROM (SELECT * FROM account_lines WHERE debit_type IN ('PROCESSING', 'LOST')
                   ORDER BY id)",
        );
        assert_eq!(lines, charged, "{line}");
        compared += 1;
    }
    assert_eq!(compared, 36);
}

/// A price that is not above zero, a note too long and a policy that is gone are refused,
/// and nothing said leaves nothing kept.
#[test]
fn a_loss_charge_is_refused_with_what_to_type() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let set = |policy: PolicyId, price: Option<i64>, note: &str| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetLossCharge(LossChargeChange {
                policy,
                charge: LossCharge {
                    default_price: price.map(Money),
                    fee_note: Some(note.to_owned()),
                },
            })),
        )
    };
    let refused = |refusal: CirculationRefusal| {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal)))
    };
    let kept = || library.read::<i64>("SELECT count(*) FROM policy_loss_charges");
    assert_eq!(
        set(policy_of(&library), Some(0), "").map(|_| ()),
        refused(LossChargeRefusal::BadPrice.into())
    );
    assert_eq!(
        set(policy_of(&library), None, &"a".repeat(256)).map(|_| ()),
        refused(LossChargeRefusal::NoteTooLong.into())
    );
    assert_eq!(
        set(PolicyId(999), Some(100), "").map(|_| ()),
        refused(CirculationRefusal::UnknownPolicy)
    );
    set(policy_of(&library), Some(4500), "").unwrap();
    assert_eq!(kept(), 1);
    set(policy_of(&library), None, " ").unwrap();
    assert_eq!(kept(), 0);
}
