// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of what a hold may ask for, and of the days it gives
//! (docs/specs/circulation/holds.md, items 3b and 9a; volume-holds.md, kits.md and recall.md).

use jiff::civil::Date;

use super::{CirculationPolicy, HoldPlacer, Resolved};
use crate::hold_days::{HoldDaysRules, RequiredHoldDays, counted_until};

impl CirculationPolicy {
    /// Whether a hold may ask for one volume of a title (Koha: `EnableItemGroupHolds`, off;
    /// docs/specs/circulation/volume-holds.md, item 2).
    #[must_use]
    pub const fn hold_by_volume(&self) -> Resolved<bool> {
        self.hold_by_volume
    }

    /// Whether an Item kept in a kit takes holds, which wait until it leaves the kit, as in Koha
    /// (docs/specs/circulation/kits.md, item 17a).
    #[must_use]
    pub const fn hold_item_in_kit(&self) -> Resolved<bool> {
        self.hold_item_in_kit
    }

    /// Whether a recall puts its hold before the others of its queue, as Koha does
    /// (docs/specs/circulation/recall.md, items 8 and 9).
    #[must_use]
    pub const fn recall_goes_first(&self) -> Resolved<bool> {
        self.recall_goes_first
    }

    /// Whether patrons may too, where the staff may (Koha: `OPACAllowHoldDateInFuture`, off).
    #[must_use]
    pub const fn patrons_choose_later_day(&self) -> Resolved<bool> {
        self.patrons_choose_later_day
    }

    /// The days a patron must give (Koha: `OPACMandatoryHoldDates`, none).
    #[must_use]
    pub const fn required_hold_days(&self) -> Resolved<RequiredHoldDays> {
        self.required_hold_days
    }

    /// How many days before its first day a hold already counts at check-in, at the checkout
    /// to its own patron and on the list of holds to pull (Koha: `ConfirmFutureHolds`, 0).
    #[must_use]
    pub const fn count_holds_days_ahead(&self) -> Resolved<u32> {
        self.count_holds_days_ahead
    }

    /// Whether a hold on the very Item also stops its renewal that many days ahead (Koha:
    /// `FutureHoldsBlockRenewals`, off).
    #[must_use]
    pub const fn later_day_blocks_renewal(&self) -> Resolved<bool> {
        self.later_day_blocks_renewal
    }

    /// What `placer` may and must say about the days of a hold
    /// (docs/specs/circulation/holds.md, items 3b and 9a).
    #[must_use]
    pub const fn hold_days(&self, placer: HoldPlacer) -> HoldDaysRules {
        let staff = self.holds_for_later_day.value;
        match placer {
            // A terminal has no field for a later first day, and nowhere to ask for one.
            HoldPlacer::Staff | HoldPlacer::Terminal => HoldDaysRules {
                may_start_later: staff,
                start_required: false,
                end_required: false,
            },
            HoldPlacer::Patron => {
                let may_start_later = staff && self.patrons_choose_later_day.value;
                let required = self.required_hold_days.value;
                HoldDaysRules {
                    may_start_later,
                    start_required: may_start_later
                        && matches!(required, RequiredHoldDays::Start | RequiredHoldDays::Both),
                    end_required: matches!(
                        required,
                        RequiredHoldDays::End | RequiredHoldDays::Both
                    ),
                }
            }
        }
    }

    /// The last first day a hold may have to count at the desk on `today`.
    #[must_use]
    pub fn holds_counted_until(&self, today: Date) -> Date {
        counted_until(today, self.count_holds_days_ahead.value)
    }

    /// The same for a hold on the very Item being renewed. A hold on any Item of the record
    /// counts from its first day on, whatever this choice, as in Koha.
    #[must_use]
    pub fn renewal_holds_until(&self, today: Date) -> Date {
        if self.later_day_blocks_renewal.value {
            self.holds_counted_until(today)
        } else {
            today
        }
    }
}
