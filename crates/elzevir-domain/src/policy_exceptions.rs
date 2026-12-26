// SPDX-License-Identifier: GPL-3.0-or-later
//! The exceptions of a choice for a branch or a patron category (ADR 0021, item 5;
//! docs/specs/operations/policy-choices.md, items 109 to 113).

use serde::{Deserialize, Serialize};

use super::{CirculationPolicy, MoneyLimit, Resolved, Source};
use crate::catalog::BranchId;
use crate::fine::FinesCalendar;
use crate::patron::PatronCategoryId;
use crate::suspension::SuspensionsCalendar;

/// Whom an exception is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyLevel {
    /// The operations whose rules a branch supplies
    /// (docs/specs/circulation/branch-rules.md).
    Branch(BranchId),
    /// The patrons of a category.
    Category(PatronCategoryId),
}

/// The value of an exception. Only the choices named here can have one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelValue {
    /// Of `circulation.debt.checkout_debt_limit`.
    CheckoutDebtLimit(MoneyLimit),
    /// Of `circulation.closed_days.fines_calendar`.
    FinesCalendar(FinesCalendar),
    /// Of `circulation.closed_days.charge_fines_on_closed_days`.
    ChargeFinesOnClosedDays(bool),
    /// Of `circulation.closed_days.suspensions_calendar`.
    SuspensionsCalendar(SuspensionsCalendar),
}

/// An exception the institution saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelException {
    /// Whom it is for.
    pub level: PolicyLevel,
    /// Its value.
    pub value: LevelValue,
    /// The version of the row that saved it.
    pub row_version: i64,
}

impl CirculationPolicy {
    /// The policy for an operation whose rules `branch` supplies, for a patron of
    /// `category`: each value has the exception of the branch, else the one of the category,
    /// else what the institution has. The branch wins, as in the circulation rules
    /// (Koha: `Koha::CirculationRules::get_effective_rule`).
    #[must_use]
    pub fn at(
        mut self,
        exceptions: &[LevelException],
        branch: Option<BranchId>,
        category: Option<PatronCategoryId>,
    ) -> Self {
        let levels = [
            category.map(PolicyLevel::Category),
            branch.map(PolicyLevel::Branch),
        ];
        for level in levels.into_iter().flatten() {
            for exception in exceptions.iter().filter(|one| one.level == level) {
                self.take(*exception);
            }
        }
        self
    }

    /// Puts the value of `exception` in the place of the one in force.
    const fn take(&mut self, exception: LevelException) {
        let source = Source::Exception {
            level: exception.level,
            row_version: exception.row_version,
        };
        match exception.value {
            LevelValue::CheckoutDebtLimit(value) => {
                self.checkout_debt_limit = Resolved { value, source };
            }
            LevelValue::FinesCalendar(value) => self.fines_calendar = Resolved { value, source },
            LevelValue::ChargeFinesOnClosedDays(value) => {
                self.charge_fines_on_closed_days = Resolved { value, source };
            }
            LevelValue::SuspensionsCalendar(value) => {
                self.suspensions_calendar = Resolved { value, source };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Money;

    const CHILDREN: BranchId = BranchId(3);
    const TEACHER: PatronCategoryId = PatronCategoryId(7);

    const fn limit(level: PolicyLevel, cents: i64) -> LevelException {
        LevelException {
            level,
            value: LevelValue::CheckoutDebtLimit(MoneyLimit::Above(Money(cents))),
            row_version: 4,
        }
    }

    /// The table of the approved design: the branch wins over the category, and both over
    /// what the institution has.
    #[test]
    fn the_branch_wins_over_the_category_and_both_over_the_institution() {
        let saved = [
            limit(PolicyLevel::Branch(CHILDREN), 0),
            limit(PolicyLevel::Category(TEACHER), 5_000),
        ];
        let at = |branch, category| {
            CirculationPolicy::koha_defaults()
                .at(
                    &saved,
                    Some(BranchId(branch)),
                    Some(PatronCategoryId(category)),
                )
                .checkout_debt_limit()
        };
        let excepted = |level, cents| Resolved {
            value: MoneyLimit::Above(Money(cents)),
            source: Source::Exception {
                level,
                row_version: 4,
            },
        };
        assert_eq!(
            at(1, 1),
            CirculationPolicy::koha_defaults().checkout_debt_limit()
        );
        assert_eq!(at(1, 7), excepted(PolicyLevel::Category(TEACHER), 5_000));
        assert_eq!(at(3, 1), excepted(PolicyLevel::Branch(CHILDREN), 0));
        assert_eq!(at(3, 7), excepted(PolicyLevel::Branch(CHILDREN), 0));
    }

    /// A category's own limit wins over the library's, and an empty or zero one leaves the
    /// library's to decide, as recorded by `tools/koha-parity/category_debt_limit.pl`.
    ///
    /// Koha: `Koha::Patron::is_patron_inside_charge_limits`.
    #[test]
    fn a_category_limit_stops_where_koha_stops() {
        use elzevir_data::policy_choice::koha_amount;
        let recording = include_str!("../tests/data/koha-category-debt-limit-oracle.tsv");
        let mut cases = 0;
        for line in recording.lines().filter(|line| !line.starts_with('#')) {
            let fields: Vec<&str> = line.split('\t').collect();
            let [column, preference, debt, answer] = fields[..] else {
                panic!("{line}");
            };
            let row = super::super::CirculationRow {
                checkout_debt_limit: Some(MoneyLimit::from_cents(koha_amount(preference).unwrap())),
                ..super::super::CirculationRow::EMPTY
            };
            let saved: Vec<LevelException> = match column {
                "null" | "0" => Vec::new(),
                amount => vec![limit(
                    PolicyLevel::Category(TEACHER),
                    koha_amount(amount).unwrap().unwrap(),
                )],
            };
            let policy = CirculationPolicy::resolve(
                &super::super::CirculationFile::default(),
                &row,
            )
            .at(&saved, Some(CHILDREN), Some(TEACHER));
            let debt = Money(debt.parse().unwrap());
            let over = policy
                .checkout_debt_limit()
                .value
                .amount()
                .is_some_and(|limit| debt > limit);
            assert_eq!(over, answer == "over", "{line}");
            cases += 1;
        }
        assert_eq!(cases, 84);
    }

    #[test]
    fn an_exception_changes_its_own_choice_only() {
        let institution = CirculationPolicy::koha_defaults();
        let exceptions = [
            LevelValue::FinesCalendar(FinesCalendar::Ignore),
            LevelValue::ChargeFinesOnClosedDays(true),
            LevelValue::SuspensionsCalendar(SuspensionsCalendar::Ignore),
        ]
        .map(|value| LevelException {
            level: PolicyLevel::Branch(CHILDREN),
            value,
            row_version: 1,
        });
        let there = institution.at(&exceptions, Some(CHILDREN), None);
        assert_eq!(there.fine().calendar, FinesCalendar::Ignore);
        assert!(there.fine().charge_on_closed_days);
        assert_eq!(there.suspension().calendar, SuspensionsCalendar::Ignore);
        assert_eq!(there.debt(), institution.debt());
        assert_eq!(institution.at(&exceptions, None, None), institution);
        assert_eq!(
            institution.at(&[], Some(CHILDREN), Some(TEACHER)),
            institution
        );
    }
}
