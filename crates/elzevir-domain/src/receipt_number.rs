// SPDX-License-Identifier: GPL-3.0-or-later
//! How the receipts of the credits of patrons are numbered
//! (docs/specs/circulation/receipts.md, section 2).

use jiff::civil::Date;

use crate::account::CreditType;
use crate::catalog::BranchId;
use crate::policy::{CirculationPolicy, Resolved};

/// How the library numbers its receipts (Koha: `AutoCreditNumber`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReceiptNumbering {
    /// The number of the line of the account, which the charges share.
    Line,
    /// 1, 2, 3, for the whole library (`incremental`).
    Continuous,
    /// The year and a count that starts again with it, `2026-0001` (`annual`).
    Yearly,
    /// The branch, the year, the month and a count that starts again with them,
    /// `CEN2026120001` (`branchyyyymmincr`).
    BranchMonthly,
}

impl ReceiptNumbering {
    /// The way of Koha's name, or of the registry's name for a Koha that numbers nothing;
    /// `const` so the registry's default resolves at compile time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"line" => Some(Self::Line),
            b"incremental" => Some(Self::Continuous),
            b"annual" => Some(Self::Yearly),
            b"branchyyyymmincr" => Some(Self::BranchMonthly),
            _ => None,
        }
    }

    /// The name it is saved by.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Continuous => "incremental",
            Self::Yearly => "annual",
            Self::BranchMonthly => "branchyyyymmincr",
        }
    }

    /// The series a credit of `day` made at the branch whose numbers start with `branch`
    /// ([`branch_prefix`]) belongs to, or
    /// `None` when it takes no number: the library numbers no receipts, or it numbers them
    /// by branch and the credit has none.
    ///
    /// Koha: `Koha::Account::Line::store`.
    #[must_use]
    pub fn series(self, branch: Option<&str>, day: Date) -> Option<ReceiptSeries> {
        match self {
            Self::Line => None,
            Self::Continuous => Some(ReceiptSeries(String::new())),
            Self::Yearly => Some(ReceiptSeries(format!("{}-", day.year()))),
            Self::BranchMonthly => {
                branch.map(|code| ReceiptSeries(format!("{code}{}{:02}", day.year(), day.month())))
            }
        }
    }
}

/// A sequence of numbers: what each of them starts with, empty for the continuous one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptSeries(String);

impl ReceiptSeries {
    /// What the numbers of the series start with.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.0
    }

    /// Whether it is the one of the whole library, with nothing before the count.
    #[must_use]
    pub fn is_continuous(&self) -> bool {
        self.0.is_empty()
    }

    /// The number of the receipt that comes `count`th in the series: at least four digits
    /// after a prefix, and more when they are needed.
    #[must_use]
    pub fn number(&self, count: u32) -> String {
        if self.is_continuous() {
            count.to_string()
        } else {
            format!("{}{count:04}", self.0)
        }
    }

    /// Which receipt of the series `number` is, or `None` when it is not of the series: how
    /// the numbers a Koha gave go on in the same count.
    #[must_use]
    pub fn count_of(&self, number: &str) -> Option<u32> {
        let count = number.strip_prefix(&self.0)?;
        let is_count = !count.is_empty() && count.bytes().all(|digit| digit.is_ascii_digit());
        if !is_count || (!self.is_continuous() && count.len() < 4) {
            return None;
        }
        count.parse().ok()
    }
}

/// What the numbers of a branch start with: the prefix the library gave it, which its
/// barcodes use too, or its own number and a dash.
#[must_use]
pub fn branch_prefix(own: Option<&str>, branch: BranchId) -> String {
    own.map_or_else(|| format!("{}-", branch.0), str::to_owned)
}

/// The types of credit the library numbers (Koha: `credit_number_enabled` of each credit
/// type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberedCredits(u16);

impl NumberedCredits {
    /// No type.
    pub const NONE: Self = Self(0);

    /// The set with `kind` added.
    #[must_use]
    pub const fn with(self, kind: CreditType) -> Self {
        Self(self.0 | 1 << kind as u16)
    }

    /// Whether credits of `kind` take a number.
    #[must_use]
    pub const fn contains(self, kind: CreditType) -> bool {
        self.0 & 1 << kind as u16 != 0
    }

    /// The types of the set, in the order of the codes.
    pub fn iter(self) -> impl Iterator<Item = CreditType> {
        CreditType::ALL
            .into_iter()
            .filter(move |kind| self.contains(*kind))
    }

    /// The set of the `codes`, one each; a code that is no type is left out. `const` so the
    /// registry's default resolves at compile time.
    #[must_use]
    pub const fn from_codes(codes: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = codes;
        while let [code, others @ ..] = rest {
            let mut kinds: &[CreditType] = &CreditType::ALL;
            while let [kind, more @ ..] = kinds {
                if same(kind.code().as_bytes(), code.as_bytes()) {
                    set = set.with(*kind);
                }
                kinds = more;
            }
            rest = others;
        }
        set
    }

    /// The set of a saved text, codes joined by commas; a code that is no type is left out.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        text.split(',')
            .filter_map(CreditType::from_code)
            .fold(Self::NONE, Self::with)
    }
}

const fn same(mut one: &[u8], mut other: &[u8]) -> bool {
    while let ([first, rest @ ..], [second, more @ ..]) = (one, other) {
        if *first != *second {
            return false;
        }
        one = rest;
        other = more;
    }
    one.is_empty() && other.is_empty()
}

impl CirculationPolicy {
    /// How the receipts are numbered (receipts.md, item 7).
    #[must_use]
    pub const fn receipt_numbering(&self) -> Resolved<ReceiptNumbering> {
        self.receipt_numbering
    }

    /// Which credits take a number of their own (item 8 there).
    #[must_use]
    pub const fn numbered_credits(&self) -> Resolved<NumberedCredits> {
        self.numbered_credits
    }

    /// Whether the receipt opens by itself after a payment at the desk (item 13 there).
    #[must_use]
    pub const fn open_receipt_after_payment(&self) -> Resolved<bool> {
        self.open_receipt_after_payment
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const DAY: Date = date(2026, 12, 7);

    #[test]
    fn each_way_writes_the_numbers_koha_writes() {
        let of = |way: ReceiptNumbering| way.series(Some("CEN"), DAY).unwrap();
        assert_eq!(of(ReceiptNumbering::Continuous).number(12), "12");
        assert_eq!(of(ReceiptNumbering::Yearly).number(12), "2026-0012");
        assert_eq!(
            of(ReceiptNumbering::BranchMonthly).number(12),
            "CEN2026120012"
        );
        assert_eq!(ReceiptNumbering::Line.series(Some("CEN"), DAY), None);
        assert_eq!(ReceiptNumbering::BranchMonthly.series(None, DAY), None);
        let january = ReceiptNumbering::BranchMonthly.series(Some("3-"), date(2027, 1, 2));
        assert_eq!(january.unwrap().number(1), "3-2027010001");
    }

    #[test]
    fn a_number_is_read_back_in_its_own_series_only() {
        let yearly = ReceiptNumbering::Yearly.series(None, DAY).unwrap();
        let monthly = ReceiptNumbering::BranchMonthly
            .series(Some("CEN"), DAY)
            .unwrap();
        let continuous = ReceiptNumbering::Continuous.series(None, DAY).unwrap();
        for count in [1, 9999, 10_000, 123_456] {
            for series in [&yearly, &monthly, &continuous] {
                assert_eq!(series.count_of(&series.number(count)), Some(count));
            }
        }
        assert_eq!(yearly.count_of("2025-0001"), None);
        assert_eq!(yearly.count_of("2026-001"), None);
        assert_eq!(yearly.count_of("2026-00x1"), None);
        assert_eq!(monthly.count_of("2026-0001"), None);
        assert_eq!(continuous.count_of("2026-0001"), None);
        assert_eq!(continuous.count_of(""), None);
        assert_eq!(continuous.count_of("12026120001"), None);
    }

    #[test]
    fn the_types_chosen_are_kept_by_their_codes() {
        let set = NumberedCredits::from_codes(&["PAYMENT", "PAY", "WRITEOFF"]);
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [CreditType::Payment, CreditType::Writeoff]
        );
        assert_eq!(NumberedCredits::from_text("WRITEOFF,RAFFLE,PAYMENT"), set);
        assert_eq!(NumberedCredits::from_text(""), NumberedCredits::NONE);
        assert!(
            CreditType::ALL
                .into_iter()
                .all(|kind| { NumberedCredits::NONE.with(kind).iter().eq([kind]) })
        );
    }
}
