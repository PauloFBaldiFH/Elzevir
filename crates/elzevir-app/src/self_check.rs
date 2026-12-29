// SPDX-License-Identifier: GPL-3.0-or-later
//! What a self-check terminal reads beyond the circulation desk: an Item by its barcode,
//! the patron a hold is for, and whether a patron is blocked
//! (docs/specs/circulation/sip2.md, items 20, 25 and 27).

use elzevir_domain::account::{DebitType, DebtCheck, DebtSettings, check_debt};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::checkout::FamilyDebt;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;

use crate::circulation_rules::CirculationDeskError;
use crate::staff::StaffId;

/// An Item as a terminal sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of the Item, which the SIP2 status ranks"
)]
pub struct SelfCheckItem {
    /// The Item.
    pub id: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its barcode.
    pub barcode: String,
    /// The title of its Instance.
    pub title: String,
    /// The name of its home branch.
    pub home_branch: String,
    /// The name of its location in that branch, the one it goes back to while it only passes
    /// through another.
    pub location: Option<String>,
    /// The name of the branch holding it.
    pub holding_branch: String,
    /// The name of its collection.
    pub collection: Option<String>,
    /// Its call number.
    pub call_number: Option<String>,
    /// When it is due, while on loan.
    pub due: Option<Zoned>,
    /// It is lost.
    pub lost: bool,
    /// It is damaged.
    pub damaged: bool,
    /// The "not for loan" value (negative: on order).
    pub not_for_loan: i64,
    /// It travels between branches.
    pub in_transit: bool,
    /// The holds of its Instance.
    pub holds: usize,
    /// It is set aside for a hold (waiting or in transit to the pickup branch).
    pub set_aside: bool,
    /// The last day its waiting hold waits.
    pub waiting_until: Option<Date>,
}

/// The patron a hold is for, as a returned Item's response names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldPatron {
    /// The patron.
    pub id: PatronId,
    /// The card.
    pub cardnumber: String,
    /// The first name.
    pub first_name: Option<String>,
    /// The surname.
    pub surname: String,
    /// The e-mail address.
    pub email: Option<String>,
    /// The phone number.
    pub phone: Option<String>,
}

/// A charge that still has something to pay, as a terminal lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCharge {
    /// Why the patron owes it.
    pub kind: DebitType,
    /// What the staff wrote for the patron, on a charge made by hand.
    pub reason: Option<String>,
    /// The title of the Item it is about.
    pub title: Option<String>,
    /// What is left to pay.
    pub outstanding: Money,
}

/// What a self-check terminal reads.
pub trait SelfCheck: Send + Sync {
    /// The Item with `barcode`, and the holds that count on `today`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item(
        &self,
        barcode: &str,
        today: Date,
    ) -> Result<Option<SelfCheckItem>, CirculationDeskError>;

    /// When the Item is due, when the account of a terminal lent it to the patron at the branch,
    /// between the two moments, and nothing renewed the loan since
    /// (docs/specs/circulation/sip2.md, item 26b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn just_lent(
        &self,
        loan: (ItemId, PatronId),
        by: (StaffId, BranchId),
        between: (&Zoned, &Zoned),
    ) -> Result<Option<Zoned>, CirculationDeskError>;

    /// The patron of `hold`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_patron(&self, hold: HoldId) -> Result<Option<HoldPatron>, CirculationDeskError>;

    /// The charges of `patron` with something left to pay, oldest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn open_charges(&self, patron: PatronId) -> Result<Vec<OpenCharge>, CirculationDeskError>;

    /// The branch named `name`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn branch_named(&self, name: &str) -> Result<Option<BranchId>, CirculationDeskError>;

    /// The name of `branch`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn branch_name(&self, branch: BranchId) -> Result<Option<String>, CirculationDeskError>;
}

/// Why a patron may not borrow at a terminal, in the order Koha reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// A restriction holds (Koha: `debarred`).
    pub suspended: bool,
    /// The enrolment ended before today.
    pub expired: bool,
    /// Whose debt is over the limit, if any (Koha: `fine_blocked`).
    pub over_limit: Option<OverLimit>,
}

/// Whose debt blocks a patron at a terminal, as Koha's SIP2 server tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverLimit {
    /// Their own debt (`Patron blocked by fines`).
    Own,
    /// Their family's debt, this much (`... on related accounts`;
    /// docs/specs/circulation/guarantors.md, item 12).
    Related(Money),
    /// Their own debt and their guarantees', this much together (`... on guaranteed
    /// accounts`).
    Guaranteed(Money),
}

impl Standing {
    /// A patron's standing: `restricted` when a restriction holds today, the last day of
    /// the enrolment and what they owe.
    ///
    /// The own debt counts first; then the family debt where the patron's category sets
    /// its limit, else the guarantees' debt.
    ///
    /// Koha: `C4::SIP::ILS::Patron::new` (`charge_ok`, `debarred`, `expired`,
    /// `fine_blocked`).
    #[must_use]
    pub fn of(
        restricted: bool,
        (expires, today): (Date, Date),
        (owed, family): (Money, FamilyDebt),
        debt: &DebtSettings,
    ) -> Self {
        // A terminal cannot confirm: only a debt over the limit counts.
        let mut strict = *debt;
        strict.allow_override.value = false;
        strict.all_need_override.value = false;
        let over = |owed: Money, limit: Option<Money>| {
            let mut settings = strict;
            settings.limit.value = limit;
            matches!(check_debt(owed, &settings), DebtCheck::Impossible(_))
        };
        let over_limit = if over(owed, strict.limit.value) {
            Some(OverLimit::Own)
        } else if let Some(family) = family.family {
            over(family.owed, family.limit_in_force()).then_some(OverLimit::Related(family.owed))
        } else if let Some(guarantees) = family.guarantees {
            over(guarantees.owed, guarantees.limit_in_force())
                .then_some(OverLimit::Guaranteed(Money(owed.0 + guarantees.owed.0)))
        } else {
            None
        };
        Self {
            suspended: restricted,
            expired: expires < today,
            over_limit,
        }
    }

    /// Whether the patron may borrow, renew and place holds.
    #[must_use]
    pub const fn blocked(self) -> bool {
        self.suspended || self.expired || self.over_limit.is_some()
    }
}

/// `money` as Perl writes a number: units, a point and the cents without trailing zeros
/// (`12.5`, `5`, `0`, `-1.25`).
#[must_use]
pub fn perl_number(money: Money) -> String {
    let sign = if money.0 < 0 { "-" } else { "" };
    let cents = money.0.unsigned_abs();
    let (units, rest) = (cents / 100, cents % 100);
    match rest {
        0 => format!("{sign}{units}"),
        rest if rest % 10 == 0 => format!("{sign}{units}.{}", rest / 10),
        rest => format!("{sign}{units}.{rest:02}"),
    }
}

/// `money` with two decimals (`12.50`), as Koha's `sprintf '%.02f'`.
#[must_use]
pub fn two_decimals(money: Money) -> String {
    let sign = if money.0 < 0 { "-" } else { "" };
    let cents = money.0.unsigned_abs();
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::checkout::LimitedDebt;
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_patron_is_blocked_by_a_restriction_an_old_enrolment_or_a_debt_over_the_limit() {
        let today = date(2026, 11, 26);
        let debt = elzevir_domain::policy::CirculationPolicy::koha_defaults().debt();
        let alone = |owed| (Money(owed), FamilyDebt::default());
        let clear = Standing::of(false, (today, today), alone(500), &debt);
        assert!(!clear.blocked());
        assert!(Standing::of(false, (date(2026, 11, 25), today), alone(0), &debt).expired);
        assert_eq!(
            Standing::of(false, (today, today), alone(501), &debt).over_limit,
            Some(OverLimit::Own)
        );
        assert!(Standing::of(true, (today, today), alone(0), &debt).blocked());
        let mut lenient = debt;
        lenient.allow_override.value = true;
        assert_eq!(
            Standing::of(false, (today, today), alone(501), &lenient).over_limit,
            Some(OverLimit::Own)
        );
    }

    #[test]
    fn the_family_debt_blocks_after_the_own_and_before_the_guarantees() {
        let today = date(2026, 11, 26);
        let debt = elzevir_domain::policy::CirculationPolicy::koha_defaults().debt();
        let limited = |owed, limit| {
            Some(LimitedDebt {
                owed: Money(owed),
                limit: Money(limit),
            })
        };
        let standing = |owed, guarantees, family| {
            Standing::of(
                false,
                (today, today),
                (Money(owed), FamilyDebt { guarantees, family }),
                &debt,
            )
            .over_limit
        };
        // Koha's `elsif`: the own debt first, the family where its limit is set, else the
        // guarantees, whose debt adds to the own in the message.
        assert_eq!(
            standing(600, limited(900, 500), limited(900, 500)),
            Some(OverLimit::Own)
        );
        assert_eq!(
            standing(100, limited(900, 500), limited(1200, 1000)),
            Some(OverLimit::Related(Money(1200)))
        );
        assert_eq!(standing(100, limited(900, 500), limited(800, 1000)), None);
        assert_eq!(
            standing(100, limited(900, 500), None),
            Some(OverLimit::Guaranteed(Money(1000)))
        );
        assert_eq!(standing(100, limited(400, 500), None), None);
    }

    #[test]
    fn money_is_written_as_perl_writes_numbers() {
        assert_eq!(perl_number(Money(1250)), "12.5");
        assert_eq!(perl_number(Money(500)), "5");
        assert_eq!(perl_number(Money(0)), "0");
        assert_eq!(perl_number(Money(-125)), "-1.25");
        assert_eq!(perl_number(Money(1205)), "12.05");
        assert_eq!(two_decimals(Money(1250)), "12.50");
        assert_eq!(two_decimals(Money(-5)), "-0.05");
    }
}
