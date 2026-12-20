// SPDX-License-Identifier: GPL-3.0-or-later
//! The single policy resolution (ADR 0021, item 1; docs/specs/operations/policy-choices.md).
//!
//! Every operation that applies circulation policy takes its option structures from one
//! [`CirculationPolicy`], and builds none of them itself: the structures cannot be built
//! outside this crate (`#[non_exhaustive]`), and outside tests they have no `Default`. So
//! the desk, the OPAC, the API, SIP2 and the periodic run cannot drift apart by building
//! their own.
//!
//! The values are Koha's defaults, which Elzevir applies today. The choice registry decides
//! which of them the library may change, and later slices of `W1-8a` resolve those from the
//! institution row and the file.

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::Date;

use crate::account::DebtSettings;
use crate::calendar::Calendar;
use crate::catalog::Money;
use crate::checkin::CheckinSettings;
use crate::checkout::{CheckoutSettings, LostItemCheckout};
use crate::due_date::{ConsiderLibraryHours, DueDateContext, LibraryHours, LoanRule};
use crate::fine::{FineSettings, FinesCalendar};
use crate::hold::HoldSettings;
use crate::notice::NoticeSettings;
use crate::renewal::{
    DEFAULT_FINE_LIMIT, NoRenewalBeforePrecision, OverduesBlockRenewing, RenewalSettings,
};
use crate::suspension::{SuspensionSettings, SuspensionsCalendar};

/// Who places a hold, which decides whether the patron's debt is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldPlacer {
    /// The staff desk, for a patron.
    Staff,
    /// The patron, in the OPAC or through the API.
    Patron,
}

/// The circulation policy in force for one operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CirculationPolicy {
    return_before_expiry: bool,
}

/// The value a new Koha installation has for a yes-or-no choice of the registry.
const fn koha_boolean(choice: ChoiceKey) -> bool {
    match choice.info().value {
        ChoiceType::Boolean { koha_default } => koha_default,
    }
}

impl CirculationPolicy {
    /// The policy of a new Koha installation: every choice at the default of the registry.
    #[must_use]
    pub const fn koha_defaults() -> Self {
        Self {
            return_before_expiry: koha_boolean(ChoiceKey::ReturnBeforeExpiry),
        }
    }

    /// How a patron's debt limits checkouts and fines.
    ///
    /// Koha: `noissuescharge` 5, `AllowFineOverride` off, `AllFinesNeedOverride` on,
    /// `MaxFine` empty.
    #[must_use]
    pub const fn debt(&self) -> DebtSettings {
        DebtSettings {
            limit: Some(Money(500)),
            allow_override: false,
            all_need_override: true,
            max_fine: None,
        }
    }

    /// What a checkout checks.
    ///
    /// Koha: `AllowTooManyOverride` on, `AllowNotForLoanOverride` off, `IssueLostItem`
    /// `alert`, `AutoReturnCheckedOutItems` off.
    #[must_use]
    pub const fn checkout(&self) -> CheckoutSettings {
        CheckoutSettings {
            allow_too_many_override: true,
            allow_not_for_loan_override: false,
            lost_item: LostItemCheckout::Alert,
            auto_return_checked_out: false,
            debt: self.debt(),
        }
    }

    /// What a renewal checks.
    ///
    /// Koha: `OverduesBlockRenewing` `allow`, `NoRenewalBeforePrecision` `exact_time`,
    /// `FineNoRenewals` 100.
    #[must_use]
    pub const fn renewal(&self) -> RenewalSettings {
        RenewalSettings {
            overdues: OverduesBlockRenewing::Allow,
            precision: NoRenewalBeforePrecision::ExactTime,
            fine_limit: Some(DEFAULT_FINE_LIMIT),
        }
    }

    /// What placing a hold checks. Koha's staff desk (`reserve/placerequest.pl`) does not
    /// look at the debt; the OPAC and the REST API do (`Koha::Patron::can_place_holds`).
    ///
    /// Koha: `maxoutstanding` 5, `maxreserves` 50.
    #[must_use]
    pub const fn hold(&self, placer: HoldPlacer) -> HoldSettings {
        HoldSettings {
            max_outstanding: match placer {
                HoldPlacer::Staff => None,
                HoldPlacer::Patron => Some(Money(500)),
            },
            max_reserves: Some(50),
        }
    }

    /// What a check-in checks.
    ///
    /// Koha: `BlockReturnOfWithdrawnItems` on, `BlockReturnOfLostItems` off, `AutomaticItemReturn` on.
    #[must_use]
    pub const fn checkin(&self) -> CheckinSettings {
        CheckinSettings {
            block_withdrawn: true,
            block_lost: false,
            automatic_return: true,
        }
    }

    /// How overdue fines are counted.
    ///
    /// Koha: `CalculateFinesOnReturn` on, `finesCalendar` `noFinesWhenClosed`,
    /// `FinesIncludeGracePeriod` on, `ChargeFinesOnClosedDays` off.
    #[must_use]
    pub const fn fine(&self) -> FineSettings {
        FineSettings {
            on_return: true,
            calendar: FinesCalendar::NoFinesWhenClosed,
            include_grace: true,
            charge_on_closed_days: false,
        }
    }

    /// How suspensions for late returns are counted.
    ///
    /// Koha: `SuspensionsCalendar` `noSuspensionsWhenClosed`, `finesCalendar`
    /// `noFinesWhenClosed`, `CumulativeRestrictionPeriods` off.
    #[must_use]
    pub const fn suspension(&self) -> SuspensionSettings {
        SuspensionSettings {
            calendar: SuspensionsCalendar::NoSuspensionsWhenClosed,
            fines_calendar: FinesCalendar::NoFinesWhenClosed,
            cumulative: false,
        }
    }

    /// How overdue notices count days.
    ///
    /// Koha: `OverdueNoticeCalendar` off.
    #[must_use]
    pub const fn notice(&self) -> NoticeSettings {
        NoticeSettings { calendar: false }
    }

    /// What computing a due date reads besides the rule, the calendar and the patron.
    ///
    /// Koha: `ConsiderLibraryHoursInCirculation` is not applied (Elzevir keeps no opening
    /// hours yet), `ReturnBeforeExpiry` from the registry.
    #[must_use]
    pub const fn due_date<'a>(
        &self,
        rule: &'a LoanRule,
        calendar: &'a Calendar,
        patron_expiry: Option<Date>,
    ) -> DueDateContext<'a> {
        DueDateContext {
            rule,
            calendar,
            hours: &NO_HOURS,
            consider_hours: ConsiderLibraryHours::Ignore,
            return_before_expiry: self.return_before_expiry,
            patron_expiry,
        }
    }
}

/// Opening hours are not kept yet, so no day has any.
static NO_HOURS: LibraryHours = LibraryHours([None; 7]);

#[cfg(test)]
mod tests {
    use super::*;

    /// The values are those every structure had as its `Default` before the single
    /// resolution: moving the assembly changes no value (ADR 0021, item 1).
    #[test]
    fn the_koha_defaults_are_the_values_the_operations_used() {
        let policy = CirculationPolicy::koha_defaults();
        assert_eq!(policy.checkout().debt, policy.debt());
        assert_eq!(policy.debt().limit, Some(Money(500)));
        assert!(policy.debt().all_need_override);
        assert_eq!(policy.renewal().fine_limit, Some(Money(10_000)));
        assert_eq!(
            policy.hold(HoldPlacer::Patron).max_outstanding,
            Some(Money(500))
        );
        assert_eq!(policy.hold(HoldPlacer::Staff).max_outstanding, None);
        assert_eq!(policy.hold(HoldPlacer::Staff).max_reserves, Some(50));
        assert!(policy.checkin().block_withdrawn);
        assert!(policy.fine().on_return);
        assert!(!policy.suspension().cumulative);
        assert!(!policy.notice().calendar);
    }

    #[test]
    fn the_due_date_takes_return_before_expiry_from_the_registry() {
        let rule = LoanRule {
            issue_length: 14,
            renewal_period: None,
            unit: crate::due_date::LengthUnit::Days,
            days_mode: crate::due_date::DaysMode::Days,
            hard_due_date: None,
        };
        let calendar = Calendar::always_open();
        let context = CirculationPolicy::koha_defaults().due_date(&rule, &calendar, None);
        assert!(!context.return_before_expiry);
        assert_eq!(context.consider_hours, ConsiderLibraryHours::Ignore);
        assert_eq!(*context.hours, LibraryHours::default());
    }
}
