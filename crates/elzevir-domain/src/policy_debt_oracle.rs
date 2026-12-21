// SPDX-License-Identifier: GPL-3.0-or-later
//! The debt ceilings of the group "Debt and fines" against Koha's own code, recorded by
//! `tools/koha-parity/debt_ceilings.pl` (docs/specs/operations/policy-choices.md, item 23):
//! each preference text, saved in the institution row as the switch from Koha reads it,
//! gives through the single resolution the answer Koha gives with the preference at the
//! same text. `noissuescharge` and `FineNoRenewals` are recorded in the same file; their
//! choices replay it with the next pull request of `W1-8b`.

use elzevir_data::policy_choice::koha_amount;

use super::*;
use crate::account::{FineUpdate, update_fine};
use crate::catalog::BranchId;
use crate::hold::{HoldPatron, HoldRefusal, check_patron};
use crate::patron::PatronCategoryId;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-debt-ceilings-oracle.tsv");

/// The limit the switch saves for a preference text.
fn saved(text: &str) -> MoneyLimit {
    MoneyLimit::from_cents(koha_amount(text).unwrap())
}

fn cents(text: &str) -> i64 {
    text.parse().unwrap()
}

/// The recorded lines of one check, split in fields.
fn lines(check: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields.first() == Some(&check))
        .collect()
}

/// `maxoutstanding`: Koha refuses a patron's hold with `debt_limit` exactly when the
/// resolved limit refuses it; `0.00` is a limit of zero, empty and `0` are none.
///
/// Koha: `Koha::Patron::can_place_holds`.
#[test]
fn the_hold_debt_limit_refuses_where_koha_refuses() {
    let lines = lines("maxoutstanding");
    assert_eq!(lines.len(), 35);
    for fields in lines {
        let [_, text, debt, _, _, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            hold_debt_limit: Some(saved(text)),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let patron = HoldPatron {
            branch: BranchId(1),
            category: PatronCategoryId(1),
            suspended: false,
            balance: Money(cents(debt)),
        };
        let refused = matches!(
            check_patron(&patron, 0, &policy.hold(HoldPlacer::Patron)),
            Err(HoldRefusal::DebtLimit { .. })
        );
        assert_eq!(refused, answer == "debt_limit", "{fields:?}");
        // The staff desk never looks at the debt.
        assert!(check_patron(&patron, 0, &policy.hold(HoldPlacer::Staff)).is_ok());
    }
}

/// `MaxFine`: the loan's fine after a new fine is asked, with other overdue fines owed and
/// the loan's own fine before, is Koha's to the cent; `0.00` charges nothing more.
///
/// Koha: `C4::Overdues::UpdateFine`.
#[test]
fn the_fine_cap_gives_the_fine_koha_gives() {
    let lines = lines("MaxFine");
    assert_eq!(lines.len(), 84);
    for fields in lines {
        let [_, text, other, asked, before, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            overdue_fine_cap: Some(saved(text)),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let before = cents(before);
        let charged = (before != 0).then_some(Money(before));
        let update = update_fine(
            Money(cents(asked)),
            charged,
            Money(cents(other) + before),
            policy.debt().max_fine,
        );
        let after = match (update, charged) {
            (FineUpdate::Charge(Money(amount)) | FineUpdate::Adjust(Money(amount)), _) => {
                amount.to_string()
            }
            (FineUpdate::Nothing, Some(Money(amount))) => amount.to_string(),
            (FineUpdate::Nothing, None) => "none".to_owned(),
        };
        assert_eq!(after, answer, "{fields:?}");
    }
}
