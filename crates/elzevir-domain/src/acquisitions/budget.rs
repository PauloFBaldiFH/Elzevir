// SPDX-License-Identifier: GPL-3.0-or-later
//! A budget: the money of a period, such as "2027", divided into funds
//! (docs/specs/acquisitions/budgets.md, items 8, 10 and 13). Koha calls it a budget
//! period (`aqbudgetperiods`).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::amount::Amount;

/// The longest description, in characters.
pub const MAX_DESCRIPTION: usize = 200;

/// Internal identifier of a budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BudgetId(pub i64);

/// A budget as the library keeps it (item 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    /// What staff call it, 1 to 200 characters, such as "Books 2027".
    pub description: String,
    /// Its first day.
    pub first_day: Date,
    /// Its last day, not before the first.
    pub last_day: Date,
    /// The money it has, if it says; its top funds cannot be given more together.
    pub total: Option<Amount>,
    /// Whether its funds are offered for new order lines.
    pub active: bool,
    /// Whether its funds and their amounts are frozen.
    pub locked: bool,
}

impl Budget {
    /// The budget as staff filled it in, checked: the description is trimmed, and a
    /// total of zero means none, as Koha's `check_parent_total.pl` reads it.
    ///
    /// # Errors
    /// [`BudgetRefusal::DescriptionLength`] or [`BudgetRefusal::LastBeforeFirst`].
    pub fn checked(mut self) -> Result<Self, BudgetRefusal> {
        let description = self.description.trim();
        let length = description.chars().count();
        if !(1..=MAX_DESCRIPTION).contains(&length) || description.chars().any(char::is_control) {
            return Err(BudgetRefusal::DescriptionLength { length });
        }
        self.description = description.to_owned();
        if self.last_day < self.first_day {
            return Err(BudgetRefusal::LastBeforeFirst);
        }
        self.total = self.total.filter(|total| *total != Amount::ZERO);
        Ok(self)
    }

    /// Whether `total` still covers what its top funds were given, `given` (item 10):
    /// lowering a budget's total below them is refused, as giving them more is.
    ///
    /// # Errors
    /// [`BudgetRefusal::BelowFunds`] with what the top funds were given.
    pub fn check_total(total: Option<Amount>, given: i128) -> Result<(), BudgetRefusal> {
        match total {
            Some(total) if i128::from(total.millionths()) < given => {
                Err(BudgetRefusal::BelowFunds {
                    given: Amount::clamped(given),
                })
            }
            _ => Ok(()),
        }
    }
}

/// Why a budget was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BudgetRefusal {
    /// The description is empty, longer than 200 characters or holds control
    /// characters.
    #[error("the description has {length} characters; it takes 1 to 200")]
    DescriptionLength {
        /// Characters given, after trimming.
        length: usize,
    },
    /// The last day comes before the first.
    #[error("the last day comes before the first")]
    LastBeforeFirst,
    /// The total is less than what its top funds were given.
    #[error("the top funds were given {given}, more than the total")]
    BelowFunds {
        /// What the top funds were given together.
        given: Amount,
    },
    /// The budget has funds, so it cannot be deleted (item 13; Koha:
    /// `failed_delete_funds_exist`).
    #[error("the budget has funds")]
    HasFunds,
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn budget(description: &str, total: i64) -> Budget {
        Budget {
            description: description.to_owned(),
            first_day: date(2027, 1, 1),
            last_day: date(2027, 12, 31),
            total: Some(Amount::from_millionths(total).unwrap()),
            active: true,
            locked: false,
        }
    }

    #[test]
    fn a_budget_has_a_description_and_days_in_order() {
        let checked = budget("  Livros 2027 ", 5).checked().unwrap();
        assert_eq!(checked.description, "Livros 2027");
        assert_eq!(
            budget(" ", 5).checked(),
            Err(BudgetRefusal::DescriptionLength { length: 0 })
        );
        assert_eq!(
            budget(&"a".repeat(201), 5).checked(),
            Err(BudgetRefusal::DescriptionLength { length: 201 })
        );
        assert!(budget(&"a".repeat(200), 5).checked().is_ok());
        assert!(budget("a\u{7}b", 5).checked().is_err());
        let mut one_day = budget("2027", 5);
        one_day.last_day = one_day.first_day;
        assert!(one_day.clone().checked().is_ok());
        one_day.last_day = date(2026, 12, 31);
        assert_eq!(one_day.checked(), Err(BudgetRefusal::LastBeforeFirst));
    }

    #[test]
    fn a_total_of_zero_is_no_total() {
        assert_eq!(budget("2027", 0).checked().unwrap().total, None);
    }

    #[test]
    fn the_total_covers_the_top_funds() {
        // Item 10: top funds given 1,000.00 fit a total of 1,000.00; 1,200.00 do not.
        let total = Some(Amount::from_millionths(1_000_000_000).unwrap());
        assert_eq!(Budget::check_total(total, 1_000_000_000), Ok(()));
        assert_eq!(
            Budget::check_total(total, 1_200_000_000),
            Err(BudgetRefusal::BelowFunds {
                given: Amount::from_millionths(1_200_000_000).unwrap()
            })
        );
        assert_eq!(Budget::check_total(None, 1_200_000_000), Ok(()));
    }
}
