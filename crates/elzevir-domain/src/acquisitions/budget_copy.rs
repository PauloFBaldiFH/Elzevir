// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying a budget with its funds to close the year (docs/specs/acquisitions/budgets.md,
//! item 24): the copy's days, description and flags, and the amounts changed by a
//! percentage and cut down to a step.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::amount::{Amount, DecimalMark, MAX_AMOUNT, NumberRefusal, parse_scaled};
use super::budget::{Budget, BudgetRefusal};

/// The lowest change, -100.00% in hundredths: every amount becomes zero.
pub const MIN_CHANGE: i64 = -10_000;

/// The highest change, +1,000.00% in hundredths, as a fund's warning threshold.
pub const MAX_CHANGE: i64 = 100_000;

/// Hundredths of a percent in one whole: 100% is 10,000.
const WHOLE: i128 = 10_000;

/// A change of every amount by a percentage, optionally cut down to a multiple of a step
/// (Koha: `amount_change_percentage`, `amount_change_round_increment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawChange", into = "RawChange")]
pub struct AmountChange {
    percent: i64,
    step: Option<Amount>,
}

/// The change as it travels, checked on the way in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct RawChange {
    percent: i64,
    step: Option<Amount>,
}

impl TryFrom<RawChange> for AmountChange {
    type Error = CopyRefusal;

    fn try_from(raw: RawChange) -> Result<Self, Self::Error> {
        Self::new(raw.percent, raw.step)
    }
}

impl From<AmountChange> for RawChange {
    fn from(change: AmountChange) -> Self {
        Self {
            percent: change.percent,
            step: change.step,
        }
    }
}

impl AmountChange {
    /// A change of `percent` hundredths of a percent, cut down to multiples of `step`.
    ///
    /// # Errors
    /// [`CopyRefusal::Percent`] for zero or outside -100% to 1,000%, and
    /// [`CopyRefusal::Step`] for a step of zero.
    pub const fn new(percent: i64, step: Option<Amount>) -> Result<Self, CopyRefusal> {
        if percent == 0 || percent < MIN_CHANGE || percent > MAX_CHANGE {
            return Err(CopyRefusal::Percent);
        }
        if let Some(step) = step
            && step.millionths() == 0
        {
            return Err(CopyRefusal::Step);
        }
        Ok(Self { percent, step })
    }

    /// The change staff typed: a percentage with at most two decimal places, which may
    /// start with `-` or `+`, and a step; none when both are empty or the percentage is
    /// zero and there is no step.
    ///
    /// # Errors
    /// [`CopyRefusal::Percent`] or [`CopyRefusal::Step`] for what cannot be read or is
    /// out of range, and [`CopyRefusal::StepWithoutChange`] for a step without a
    /// percentage, which Koha ignores.
    pub fn parse(
        percent: &str,
        step: &str,
        mark: DecimalMark,
    ) -> Result<Option<Self>, CopyRefusal> {
        let percent = percent.trim();
        let step = step.trim();
        let step = if step.is_empty() {
            None
        } else {
            Some(Amount::parse(step, mark).map_err(|_| CopyRefusal::Step)?)
        };
        let hundredths = if percent.is_empty() {
            0
        } else {
            signed_hundredths(percent, mark).map_err(|_| CopyRefusal::Percent)?
        };
        match (hundredths, step) {
            (0, None) => Ok(None),
            (0, Some(_)) => Err(CopyRefusal::StepWithoutChange),
            (hundredths, step) => Self::new(hundredths, step).map(Some),
        }
    }

    /// The percentage in hundredths: 16% is 1,600.
    #[must_use]
    pub const fn percent(self) -> i64 {
        self.percent
    }

    /// The step amounts are cut down to, if any.
    #[must_use]
    pub const fn step(self) -> Option<Amount> {
        self.step
    }

    /// `amount` changed by the percentage: to the millionth, half away from zero, or,
    /// with a step, cut down to a multiple of it from the exact value.
    ///
    /// Koha: `C4::Budgets::CloneBudgetPeriod`, `C4::Budgets::_round`.
    ///
    /// # Errors
    /// [`CopyRefusal::TooLarge`] above the largest amount.
    pub fn apply(self, amount: Amount) -> Result<Amount, CopyRefusal> {
        // The percentage is at least -100%, so the factor is never negative.
        let scaled = i128::from(amount.millionths()) * (WHOLE + i128::from(self.percent));
        let changed = match self.step {
            Some(step) => {
                let step = i128::from(step.millionths());
                scaled / (WHOLE * step) * step
            }
            None => (scaled + WHOLE / 2) / WHOLE,
        };
        i64::try_from(changed)
            .ok()
            .filter(|changed| *changed <= MAX_AMOUNT)
            .and_then(|changed| Amount::from_millionths(changed).ok())
            .ok_or(CopyRefusal::TooLarge)
    }
}

/// Reads a percentage that may start with a sign, in hundredths.
fn signed_hundredths(text: &str, mark: DecimalMark) -> Result<i64, NumberRefusal> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    // One more than the highest magnitude lets an out-of-range value read as a number,
    // so that `AmountChange::new` names the range.
    parse_scaled(digits, 2, mark, MAX_CHANGE + 1).map(|hundredths| sign * hundredths)
}

/// What a copy does besides copying (item 24).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyOptions {
    /// Changes the total and every fund's amount.
    pub change: Option<AmountChange>,
    /// Sets every fund's amount to zero; the total still changes (Koha:
    /// `reset_all_budgets`).
    pub zero_funds: bool,
    /// Marks the original inactive (Koha: `mark_original_budget_as_inactive`).
    pub retire_original: bool,
}

impl CopyOptions {
    /// The copy of `original` with its new days and description: active, locked when
    /// the original is, its total changed.
    ///
    /// Koha: `C4::Budgets::CloneBudgetPeriod`.
    ///
    /// # Errors
    /// [`CopyRefusal::Budget`] for a description or days item 8 refuses, and
    /// [`CopyRefusal::TooLarge`] for a total too large.
    pub fn budget(
        &self,
        original: &Budget,
        description: String,
        first_day: Date,
        last_day: Date,
    ) -> Result<Budget, CopyRefusal> {
        Budget {
            description,
            first_day,
            last_day,
            total: self.total(original.total)?,
            active: true,
            locked: original.locked,
        }
        .checked()
        .map_err(CopyRefusal::Budget)
    }

    /// The copy's total: the original's, changed by the percentage.
    ///
    /// # Errors
    /// [`CopyRefusal::TooLarge`] above the largest amount.
    pub fn total(&self, total: Option<Amount>) -> Result<Option<Amount>, CopyRefusal> {
        match (total, self.change) {
            (Some(total), Some(change)) => change.apply(total).map(Some),
            (total, _) => Ok(total),
        }
    }

    /// A copied fund's amount: zero when asked, else the original's changed by the
    /// percentage.
    ///
    /// # Errors
    /// [`CopyRefusal::TooLarge`] above the largest amount.
    pub fn fund_amount(&self, amount: Amount) -> Result<Amount, CopyRefusal> {
        match self.change {
            _ if self.zero_funds => Ok(Amount::ZERO),
            Some(change) => change.apply(amount),
            None => Ok(amount),
        }
    }
}

/// Why a copy was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyRefusal {
    /// The percentage is zero, unreadable, or outside -100% to 1,000%.
    #[error("the percentage takes -100 to 1,000 with up to two decimal places")]
    Percent,
    /// The step is zero or unreadable.
    #[error("the step is an amount above zero")]
    Step,
    /// A step was given without a percentage.
    #[error("a step needs a percentage")]
    StepWithoutChange,
    /// The new description or days are refused.
    #[error(transparent)]
    Budget(BudgetRefusal),
    /// A changed amount would pass the largest amount.
    #[error("a changed amount is too large")]
    TooLarge,
}

#[cfg(test)]
#[path = "budget_copy_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, DecimalMark::Point).unwrap()
    }

    fn change(percent: &str, step: &str) -> AmountChange {
        AmountChange::parse(percent, step, DecimalMark::Point)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn ten_percent_with_a_step_of_fifty_cuts_down_as_the_spec_says() {
        // Edge case 9.
        let up = change("10", "50");
        assert_eq!(up.apply(amount("1000")), Ok(amount("1100")));
        assert_eq!(up.apply(amount("333.33")), Ok(amount("350")));
        assert_eq!(
            change("10", "0.05").apply(amount("333.33")),
            Ok(amount("366.65"))
        );
        assert_eq!(
            change("10", "").apply(amount("333.33")),
            Ok(amount("366.663"))
        );
    }

    #[test]
    fn a_change_rounds_half_a_millionth_away_from_zero_and_a_step_always_down() {
        assert_eq!(
            change("33.33", "").apply(amount("0.005")),
            Ok(amount("0.006667"))
        );
        assert_eq!(
            change("-12.5", "0.01").apply(amount("10.5")),
            Ok(amount("9.18"))
        );
        assert_eq!(change("-100", "").apply(amount("123.45")), Ok(Amount::ZERO));
        // Exactly a multiple stays: 10.50 + 10% is 11.55, five cents times 231.
        assert_eq!(
            change("10", "0.05").apply(amount("10.5")),
            Ok(amount("11.55"))
        );
    }

    #[test]
    fn the_percentage_takes_a_sign_and_two_decimals_within_its_range() {
        let parse =
            |percent: &str, step: &str| AmountChange::parse(percent, step, DecimalMark::Comma);
        assert_eq!(parse("-12,5", "").unwrap().unwrap().percent(), -1_250);
        assert_eq!(
            parse("+16", "5").unwrap().unwrap().step(),
            Some(amount("5"))
        );
        assert_eq!(parse("1.000", "").unwrap().unwrap().percent(), MAX_CHANGE);
        assert_eq!(parse("", ""), Ok(None));
        assert_eq!(parse("0", ""), Ok(None));
        assert_eq!(parse("0", "5"), Err(CopyRefusal::StepWithoutChange));
        assert_eq!(parse("", "5"), Err(CopyRefusal::StepWithoutChange));
        assert_eq!(parse("-100,01", ""), Err(CopyRefusal::Percent));
        assert_eq!(parse("1.000,01", ""), Err(CopyRefusal::Percent));
        assert_eq!(parse("1,234", ""), Err(CopyRefusal::Percent));
        assert_eq!(parse("dez", ""), Err(CopyRefusal::Percent));
        assert_eq!(parse("10", "0"), Err(CopyRefusal::Step));
        assert_eq!(parse("10", "-5"), Err(CopyRefusal::Step));
    }

    proptest::proptest! {
        /// With a step, a changed amount is a multiple of the step, never above the
        /// exact change, and amounts cut one by one never add up to more than their sum
        /// cut: funds within their parent and the total stay within them.
        #[test]
        fn a_step_cuts_down_to_a_multiple_and_keeps_parts_within_their_whole(
            parts in proptest::collection::vec(0i64..10_000_000_000, 1..6),
            percent in MIN_CHANGE..=MAX_CHANGE,
            step in 1i64..100_000_000,
        ) {
            proptest::prop_assume!(percent != 0);
            let step = Amount::from_millionths(step).unwrap();
            let change = AmountChange::new(percent, Some(step)).unwrap();
            let whole = Amount::from_millionths(parts.iter().sum()).unwrap();
            let mut cut_parts = 0;
            for part in &parts {
                let cut = change.apply(Amount::from_millionths(*part).unwrap()).unwrap();
                let exact = i128::from(*part) * (WHOLE + i128::from(percent));
                proptest::prop_assert_eq!(cut.millionths() % step.millionths(), 0);
                proptest::prop_assert!(i128::from(cut.millionths()) * WHOLE <= exact);
                cut_parts += cut.millionths();
            }
            proptest::prop_assert!(cut_parts <= change.apply(whole).unwrap().millionths());
        }
    }

    #[test]
    fn a_change_past_the_largest_amount_is_refused() {
        let largest = Amount::from_millionths(MAX_AMOUNT).unwrap();
        assert_eq!(change("1", "").apply(largest), Err(CopyRefusal::TooLarge));
        assert_eq!(change("-1", "").apply(largest).map(|_| ()), Ok(()));
    }

    #[test]
    fn a_change_read_back_is_checked() {
        let checked: Result<AmountChange, _> =
            serde_json::from_str(r#"{"percent":-10001,"step":null}"#);
        assert!(checked.is_err());
        let back: AmountChange =
            serde_json::from_str(r#"{"percent":1600,"step":5000000}"#).unwrap();
        assert_eq!(back, change("16", "5"));
    }

    #[test]
    fn the_copy_is_active_keeps_the_lock_and_zero_funds_still_change_the_total() {
        let original = Budget {
            description: "Livros 2027".to_owned(),
            first_day: date(2027, 1, 1),
            last_day: date(2027, 12, 31),
            total: Some(amount("1000")),
            active: false,
            locked: true,
        };
        let options = CopyOptions {
            change: Some(change("16", "5")),
            zero_funds: true,
            retire_original: false,
        };
        let copy = options
            .budget(
                &original,
                " Livros 2028 ".to_owned(),
                date(2028, 1, 1),
                date(2028, 12, 31),
            )
            .unwrap();
        assert_eq!(copy.description, "Livros 2028");
        assert_eq!(copy.total, Some(amount("1160")));
        assert!(copy.active && copy.locked);
        assert_eq!(options.fund_amount(amount("333.33")), Ok(Amount::ZERO));
        assert_eq!(
            options.budget(
                &original,
                "x".to_owned(),
                date(2028, 2, 1),
                date(2028, 1, 1)
            ),
            Err(CopyRefusal::Budget(BudgetRefusal::LastBeforeFirst))
        );
        let none = CopyOptions::default();
        assert_eq!(none.total(None), Ok(None));
        assert_eq!(none.fund_amount(amount("1.5")), Ok(amount("1.5")));
    }
}
