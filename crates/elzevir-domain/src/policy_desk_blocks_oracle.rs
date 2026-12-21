// SPDX-License-Identifier: GPL-3.0-or-later
//! The debt rows of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/debt_matrix.pl` (docs/specs/circulation/desk-exceptions.md, item 8):
//! the four combinations of `AllowFineOverride` and `AllFinesNeedOverride`, saved in the
//! institution row as the switch from Koha reads them, with no debt, a debt under the
//! library's limit and one over it, give through the single resolution the answer Koha
//! gives with the preferences at the same values.

use super::*;
use crate::account::{DebtCheck, check_debt};
use crate::checkout::{Confirm, Owed};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-debt-matrix-oracle.tsv");

/// The library's limit the recording ran with (`noissuescharge` = 5).
const LIMIT: Money = Money(500);

/// Koha's `DEBT` answer: nothing, a confirmation (`needsconfirmation`), or a refusal
/// (`issuingimpossible`); and, for a confirmation, whether Elzevir asks for an exception.
fn answer(check: DebtCheck, owed: Money, policy: &CirculationPolicy) -> (&'static str, bool) {
    match check {
        DebtCheck::Clear => ("none", false),
        DebtCheck::Impossible(_) => ("impossible", false),
        DebtCheck::Confirm(_) => {
            let confirm = Confirm::Debt(Owed::against(owed, &policy.debt(), None));
            ("confirm", confirm.needs_exception())
        }
    }
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`DEBT`, with `IssuingInProcess` off).
#[test]
fn the_debt_rows_decide_as_koha_decides() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // The card's eight decisions with a debt, and the four with none.
    assert_eq!(lines.len(), 12);
    for fields in lines {
        let [allow, all, debt, koha] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            checkout_debt_limit: Some(MoneyLimit::from_cents(Some(LIMIT.0))),
            allow_fine_override: Some(allow == "1"),
            all_fines_need_override: Some(all == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let owed = Money(debt.parse().unwrap());
        let (decided, exception) = answer(check_debt(owed, &policy.debt()), owed, &policy);
        assert_eq!(decided, koha, "{fields:?}");
        // Only a debt over the limit that Koha lets the staff override needs an exception;
        // a debt under it is the plain confirmation Koha asks for.
        assert_eq!(
            exception,
            decided == "confirm" && owed > LIMIT,
            "{fields:?}"
        );
    }
}
