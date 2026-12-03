// SPDX-License-Identifier: GPL-3.0-or-later
//! The automatic renewals Koha made on a copy of the library, against those the Elzevir
//! makes on the same copy after the switch
//! (docs/specs/circulation/automatic-renewal.md, items 21 to 23). Only Koha's numbers and
//! codes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::koha_due_notices::KohaDueNotice;

/// Koha's letter of a result notice.
///
/// Koha: `misc/cronjobs/automatic_renewals.pl`, letters `AUTO_RENEWALS` and
/// `AUTO_RENEWALS_DGST`.
#[must_use]
pub const fn renewal_letter_code(digest: bool) -> &'static str {
    if digest {
        "AUTO_RENEWALS_DGST"
    } else {
        "AUTO_RENEWALS"
    }
}

/// A loan marked for automatic renewal after the run, by Koha's numbers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KohaRenewedLoan {
    /// The Item lent, by `itemnumber`.
    pub itemnumber: u64,
    /// The patron.
    pub borrowernumber: u64,
    /// `issues.auto_renew_error`, by Koha's name; `None` after a renewal that was not the
    /// last.
    pub result: Option<String>,
    /// `issues.date_due`, `YYYY-MM-DD HH:MM:SS` in the library's zone.
    pub due: String,
    /// `issues.renewals_count`.
    pub renewals: u32,
}

/// What `tools/koha-parity/auto_renewals.py` records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAutoRenewalRun {
    /// When Koha's run started, `YYYY-MM-DD HH:MM:SS` in the library's zone.
    pub run_at: String,
    /// The loans marked for automatic renewal after the run.
    pub loans: Vec<KohaRenewedLoan>,
    /// The e-mail result notices Koha queued.
    pub notices: Vec<KohaDueNotice>,
    /// Result notices by SMS or phone, which the Elzevir does not send; counted only.
    #[serde(default)]
    pub not_by_email: usize,
}

/// How one loan compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenewedLoanCheck {
    /// The same patron, result, due date and renewals.
    Same(KohaRenewedLoan),
    /// The Item is lent on both sides, otherwise.
    Differs {
        /// Koha's.
        koha: KohaRenewedLoan,
        /// The Elzevir's.
        elzevir: KohaRenewedLoan,
    },
    /// Only Koha has the loan marked.
    OnlyKoha(KohaRenewedLoan),
    /// Only the Elzevir has the loan marked.
    OnlyElzevir(KohaRenewedLoan),
}

impl RenewedLoanCheck {
    /// Whether both sides agree.
    #[must_use]
    pub const fn agrees(&self) -> bool {
        matches!(self, Self::Same(_))
    }
}

/// Pairs the loans by Item: an Item is lent once on each side.
#[must_use]
pub fn compare_renewed_loans(
    koha: &[KohaRenewedLoan],
    elzevir: &[KohaRenewedLoan],
) -> Vec<RenewedLoanCheck> {
    let mut sides: BTreeMap<u64, (Option<KohaRenewedLoan>, Option<KohaRenewedLoan>)> =
        BTreeMap::new();
    for loan in koha {
        sides.entry(loan.itemnumber).or_default().0 = Some(loan.clone());
    }
    for loan in elzevir {
        sides.entry(loan.itemnumber).or_default().1 = Some(loan.clone());
    }
    sides
        .into_values()
        .filter_map(|pair| match pair {
            (Some(koha), Some(elzevir)) if koha == elzevir => Some(RenewedLoanCheck::Same(koha)),
            (Some(koha), Some(elzevir)) => Some(RenewedLoanCheck::Differs { koha, elzevir }),
            (Some(koha), None) => Some(RenewedLoanCheck::OnlyKoha(koha)),
            (None, Some(elzevir)) => Some(RenewedLoanCheck::OnlyElzevir(elzevir)),
            (None, None) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loan(itemnumber: u64, result: Option<&str>, due: &str, renewals: u32) -> KohaRenewedLoan {
        KohaRenewedLoan {
            itemnumber,
            borrowernumber: 1,
            result: result.map(str::to_owned),
            due: due.to_owned(),
            renewals,
        }
    }

    #[test]
    fn loans_pair_by_item_and_compare_whole() {
        let koha = [
            loan(1, None, "2026-12-17 23:59:00", 1),
            loan(2, Some("on_reserve"), "2026-12-05 23:59:00", 0),
            loan(3, Some("auto_too_soon"), "2026-12-13 23:59:00", 0),
        ];
        let elzevir = [
            loan(2, Some("on_reserve"), "2026-12-05 23:59:00", 0),
            loan(1, None, "2026-12-18 23:59:00", 1),
            loan(4, None, "2026-12-17 23:59:00", 1),
        ];
        let checks = compare_renewed_loans(&koha, &elzevir);
        assert_eq!(
            checks,
            [
                RenewedLoanCheck::Differs {
                    koha: koha[0].clone(),
                    elzevir: elzevir[1].clone(),
                },
                RenewedLoanCheck::Same(koha[1].clone()),
                RenewedLoanCheck::OnlyKoha(koha[2].clone()),
                RenewedLoanCheck::OnlyElzevir(elzevir[2].clone()),
            ]
        );
    }

    #[test]
    fn the_letters_follow_the_digest() {
        assert_eq!(renewal_letter_code(false), "AUTO_RENEWALS");
        assert_eq!(renewal_letter_code(true), "AUTO_RENEWALS_DGST");
    }
}
