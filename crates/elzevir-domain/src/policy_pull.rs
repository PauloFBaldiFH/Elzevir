// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of who pulls the copy of a hold (docs/specs/circulation/holds-to-pull.md,
//! items 10 and 16 to 23), and when its journey is late (transfers.md, item 7).

use super::{CirculationPolicy, PullBy, Resolved};

impl CirculationPolicy {
    /// Which branches pull for a hold (every branch with a copy, Koha's list).
    #[must_use]
    pub const fn pull_by(&self) -> Resolved<PullBy> {
        self.pull_by
    }

    /// Whether the order in which the branches pull is shuffled for each title (Koha:
    /// `RandomizeHoldsQueueWeight`, no).
    #[must_use]
    pub const fn pull_shuffled(&self) -> Resolved<bool> {
        self.pull_shuffled
    }

    /// Whether a branch closed today is left out of those that pull (Koha:
    /// `HoldsQueueSkipClosed`, no).
    #[must_use]
    pub const fn pull_skips_closed(&self) -> Resolved<bool> {
        self.pull_skips_closed
    }

    /// Whether an Item whose waiting hold is cancelled on the list starts its transfer at
    /// once (Koha: `TransferWhenCancelAllWaitingHolds`, no; holds.md, item 35).
    #[must_use]
    pub const fn send_when_cancelled(&self) -> Resolved<bool> {
        self.send_when_cancelled
    }

    /// How many days a transfer travels before it counts as late (Koha:
    /// `TransfersMaxDaysWarning`, 3).
    #[must_use]
    pub const fn transfer_late_after_days(&self) -> Resolved<u32> {
        self.transfer_late_after_days
    }
}
