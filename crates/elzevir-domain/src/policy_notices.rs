// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about the overdue notices (docs/specs/circulation/notices.md).

use super::{CirculationPolicy, Resolved};
use crate::notice::{NoticeSettings, OverdueNoticeOf, OverdueRestrictionEnd};

impl CirculationPolicy {
    /// `circulation.closed_days.overdue_notice_calendar` (Koha: `OverdueNoticeCalendar`).
    #[must_use]
    pub const fn overdue_notice_calendar(&self) -> Resolved<bool> {
        self.overdue_notice_calendar
    }

    /// When a returned Item ends the restriction an overdue notice made (Koha:
    /// `AutoRemoveOverduesRestrictions`, `no`).
    #[must_use]
    pub const fn overdue_restriction_end(&self) -> Resolved<OverdueRestrictionEnd> {
        self.overdue_restriction_end
    }

    /// How overdue notices count days.
    ///
    /// Koha: `OverdueNoticeCalendar` off.
    #[must_use]
    pub const fn notice(&self) -> NoticeSettings {
        NoticeSettings {
            calendar: self.overdue_notice_calendar.value,
        }
    }

    /// The branch an overdue notice is of (Koha: `OverdueNoticeFrom`, the one of the
    /// checkout).
    #[must_use]
    pub const fn overdue_notice_of(&self) -> Resolved<OverdueNoticeOf> {
        self.overdue_notice_of
    }
}
