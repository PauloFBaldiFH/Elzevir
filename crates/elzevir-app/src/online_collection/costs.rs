// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library paid for a package, by the vendor's invoices, and what each use of it
//! cost (docs/specs/acquisitions/electronic-resources.md, section 10).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::cost_per_use::{Paid, PaidMonths, cost_per_use, paid_for};
use elzevir_domain::acquisitions::counter::{Metric, Month};
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use serde::{Deserialize, Serialize};

use super::packages::PackageId;
use crate::invoices::InvoiceId;

/// The most invoices that pay for one package.
pub const MAX_PAYMENTS: u64 = 200;

/// The kinds of use that a cost is divided by: each text, or book, once in a session.
pub const COSTED: [Metric; 2] = [Metric::UniqueItemRequests, Metric::UniqueTitleRequests];

/// An invoice, or a part of one, that pays for a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PaymentId(pub i64);

/// A change of what pays for a package (item 58).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CostCommand {
    /// An invoice of the package's vendor pays for it.
    Add {
        /// The package.
        package: PackageId,
        /// The invoice.
        invoice: InvoiceId,
        /// Its number as the person read it, which the History says.
        number: String,
        /// How much of it; `None` for all that no other package has of it.
        amount: Option<Amount>,
        /// The months that it pays for.
        months: PaidMonths,
        /// How the library rounds the prices of an invoice, for its total.
        rounding: PriceRounding,
    },
    /// The invoice does not pay for the package any more. The invoice stays as it is.
    Remove {
        /// The package.
        package: PackageId,
        /// The payment.
        payment: PaymentId,
        /// The number of its invoice as the person read it.
        number: String,
    },
}

impl CostCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "online.add_payment",
            Self::Remove { .. } => "online.remove_payment",
        }
    }

    /// The package.
    #[must_use]
    pub const fn package(&self) -> PackageId {
        match self {
            Self::Add { package, .. } | Self::Remove { package, .. } => *package,
        }
    }
}

/// Why what pays for a package was not changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CostRefusal {
    /// There is no such package.
    #[error("no such package")]
    UnknownPackage,
    /// There is no such invoice.
    #[error("no such invoice")]
    UnknownInvoice,
    /// There is no such payment of the package.
    #[error("no such payment")]
    UnknownPayment,
    /// The invoice is of another vendor than the package.
    #[error("the invoice is of another vendor")]
    OtherVendor,
    /// The invoice pays for the package already.
    #[error("the invoice pays for the package already")]
    Twice,
    /// The months are out of order, or too many.
    #[error("the last month comes before the first, or they are more than ten years")]
    BadMonths,
    /// The invoice has less than was asked left.
    #[error("only {} of the invoice is left", .0.0)]
    OverInvoice(LeftOver),
    /// The package has all the payments it may have.
    #[error("a package has at most {MAX_PAYMENTS} payments")]
    TooMany,
    /// Who changes it may not see invoices.
    #[error("not permitted to see invoices")]
    InvoicesDenied,
}

/// What no package has of an invoice, in millionths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftOver(pub i128);

/// A payment as the page of the cost shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    /// Its number.
    pub id: PaymentId,
    /// The invoice.
    pub invoice: InvoiceId,
    /// The number the vendor gave the invoice.
    pub number: String,
    /// How much of it.
    pub amount: Amount,
    /// The months that it pays for.
    pub months: PaidMonths,
}

/// Which titles of the platform are counted as the package's (item 57).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CostedTitles {
    /// Those with a number of its list.
    Listed,
    /// All of the platform: the package has no list, and is the only one there.
    WholePlatform,
    /// None: it has no list, and is not the only one of the platform.
    #[default]
    NoList,
    /// None: it is on no platform.
    NoPlatform,
}

/// How much a package was used in one month, by one report and one kind of use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageUse {
    /// The report.
    pub report: String,
    /// What is counted: one of [`COSTED`].
    pub metric: Metric,
    /// The month.
    pub month: Month,
    /// How much.
    pub uses: u64,
}

/// What a package cost and how much it was used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageCost {
    /// What pays for it, the last months first.
    pub payments: Vec<Payment>,
    /// Which titles are counted.
    pub titles: CostedTitles,
    /// The months there are of each report in use.
    pub reported: BTreeMap<String, BTreeSet<Month>>,
    /// The uses, only of months with any.
    pub uses: Vec<PackageUse>,
}

/// A year of a report, with what each use cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearCost {
    /// The year.
    pub year: i16,
    /// The report.
    pub report: String,
    /// What is counted.
    pub metric: Metric,
    /// How many months of the year the report has.
    pub months: usize,
    /// How much was paid for those months.
    pub paid: Balance,
    /// How much it was used in them.
    pub uses: u64,
    /// What each use cost; `None` when there was none.
    pub each: Option<Balance>,
}

impl PackageCost {
    /// The years of each report and kind of use, the last year first (item 57). Reports are
    /// not summed, since two of them count the same uses.
    #[must_use]
    pub fn years(&self) -> Vec<YearCost> {
        let paid: Vec<Paid> = self
            .payments
            .iter()
            .map(|one| Paid {
                amount: Balance::from(one.amount),
                months: one.months,
            })
            .collect();
        let mut uses: BTreeMap<(i16, &str, Metric), u64> = BTreeMap::new();
        for one in &self.uses {
            let sum = uses
                .entry((-one.month.year, one.report.as_str(), one.metric))
                .or_default();
            *sum = sum.saturating_add(one.uses);
        }
        uses.into_iter()
            .map(|((year, report, metric), uses)| {
                let months: BTreeSet<Month> = self
                    .reported
                    .get(report)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|month| month.year == -year)
                    .collect();
                let paid = paid_for(&paid, &months);
                YearCost {
                    year: -year,
                    report: report.to_owned(),
                    metric,
                    months: months.len(),
                    paid,
                    uses,
                    each: cost_per_use(paid, uses),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_year_without_all_of_its_months_costs_only_those_it_has() {
        let month = |month| Month::new(2025, month).unwrap();
        let used = |report: &str, metric, one, uses| PackageUse {
            report: report.to_owned(),
            metric,
            month: month(one),
            uses,
        };
        let cost = PackageCost {
            payments: vec![Payment {
                id: PaymentId(1),
                invoice: InvoiceId(1),
                number: "NF 1".to_owned(),
                amount: Amount::from_millionths(1_200_000_000).unwrap(),
                months: PaidMonths {
                    from: month(1),
                    to: month(12),
                },
            }],
            titles: CostedTitles::Listed,
            reported: [
                ("TR_J1".to_owned(), (1..=12).map(month).collect()),
                ("TR_J3".to_owned(), (1..=3).map(month).collect()),
            ]
            .into(),
            uses: vec![
                used("TR_J1", Metric::UniqueItemRequests, 1, 100),
                used("TR_J1", Metric::UniqueItemRequests, 7, 300),
                used("TR_J3", Metric::UniqueItemRequests, 1, 100),
            ],
        };
        let found: Vec<(String, usize, i128, u64, Option<i128>)> = cost
            .years()
            .into_iter()
            .map(|one| {
                let each = one.each.map(Balance::cents);
                (one.report, one.months, one.paid.cents(), one.uses, each)
            })
            .collect();
        assert_eq!(
            found,
            [
                ("TR_J1".to_owned(), 12, 120_000, 400, Some(300)),
                ("TR_J3".to_owned(), 3, 30_000, 100, Some(300)),
            ]
        );
    }
}
