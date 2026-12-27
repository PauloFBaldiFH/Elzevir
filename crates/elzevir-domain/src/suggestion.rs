// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions: their statuses, what staff and readers may do with them, and the
//! reader's limits (docs/specs/acquisitions/suggestions.md, items 2, 9, 11, 15 and 24).

use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// A suggestion's place in the library's work (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionStatus {
    /// Sent by a reader or by staff and not yet looked at. Koha: `ASKED`.
    Pending,
    /// Looked at by staff. Koha: `CHECKED`.
    Checked,
    /// The library will buy it. Koha: `ACCEPTED`.
    Accepted,
    /// The library will not buy it. Koha: `REJECTED`.
    Rejected,
    /// An order line exists for it. Koha: `ORDERED`.
    Ordered,
    /// The ordered copy arrived. Koha: `AVAILABLE`.
    Available,
}

impl SuggestionStatus {
    /// Every status, in the worklist's order.
    pub const ALL: [Self; 6] = [
        Self::Pending,
        Self::Checked,
        Self::Accepted,
        Self::Rejected,
        Self::Ordered,
        Self::Available,
    ];

    /// The number that stands for it in a report. It never changes.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Pending => 1,
            Self::Checked => 2,
            Self::Accepted => 3,
            Self::Rejected => 4,
            Self::Ordered => 5,
            Self::Available => 6,
        }
    }

    /// The name stored in the database and used in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Checked => "checked",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Ordered => "ordered",
            Self::Available => "available",
        }
    }

    /// The status of a stored or posted name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == name)
    }

    /// The status of one of Koha's built-in `STATUS` values; `None` for a library's own
    /// `SUGGEST_STATUS` value (item 29).
    #[must_use]
    pub fn from_koha(code: &str) -> Option<Self> {
        Some(match code {
            "ASKED" => Self::Pending,
            "CHECKED" => Self::Checked,
            "ACCEPTED" => Self::Accepted,
            "REJECTED" => Self::Rejected,
            "ORDERED" => Self::Ordered,
            "AVAILABLE" => Self::Available,
            _ => return None,
        })
    }

    /// Whether staff may set this status by hand. Ordered and available follow an order
    /// line and its receipt, so a suggestion never claims an order that does not exist
    /// (item 15). Koha's staff form also offers them.
    #[must_use]
    pub const fn set_by_staff(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Checked | Self::Accepted | Self::Rejected
        )
    }

    /// Whether the reader may still delete their own suggestion: only before staff start
    /// working on it (item 11). Koha's `DelSuggestion` allows any status.
    #[must_use]
    pub const fn deletable_by_reader(self) -> bool {
        matches!(self, Self::Pending)
    }

    /// Whether a change to this status records its own day and staff account besides the
    /// managed ones (Koha `accepteddate`, `rejecteddate`).
    #[must_use]
    pub const fn dated(self) -> bool {
        matches!(self, Self::Accepted | Self::Rejected)
    }
}

/// A decision the reader hears about: the statuses whose change sends a notice (item 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionDecision {
    /// The library will buy it. Koha: letter `ACCEPTED`.
    Accepted,
    /// The library will not buy it. Koha: letter `REJECTED`.
    Rejected,
    /// It was ordered. Koha: letter `ORDERED`.
    Ordered,
    /// It arrived. Koha: letter `AVAILABLE`.
    Available,
}

impl SuggestionDecision {
    /// Every decision, in the order of the work.
    pub const ALL: [Self; 4] = [
        Self::Accepted,
        Self::Rejected,
        Self::Ordered,
        Self::Available,
    ];

    /// The status it is.
    #[must_use]
    pub const fn status(self) -> SuggestionStatus {
        match self {
            Self::Accepted => SuggestionStatus::Accepted,
            Self::Rejected => SuggestionStatus::Rejected,
            Self::Ordered => SuggestionStatus::Ordered,
            Self::Available => SuggestionStatus::Available,
        }
    }

    /// The name of the status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.status().as_str()
    }
}

/// The notice a change of status sends the reader (item 24).
///
/// Koha: `C4::Suggestions::ModSuggestion`, letters of the `suggestions` module named after
/// the new status; Koha has no letter for `CHECKED`, so nothing goes then.
#[must_use]
pub fn notice_for(from: SuggestionStatus, to: SuggestionStatus) -> Option<SuggestionDecision> {
    if from == to {
        return None;
    }
    SuggestionDecision::ALL
        .into_iter()
        .find(|decision| decision.status() == to)
}

/// The reader's limits, from `[suggestions]` in `elzevir.toml` (item 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionLimits {
    /// How many pending suggestions a reader may have. Koha: `MaxOpenSuggestions`.
    pub max_open: Option<u32>,
    /// How many suggestions a reader may make in a number of days: `(count, days)`, days
    /// at least 1. Koha: `MaxTotalSuggestions` with `NumberOfSuggestionDays`.
    pub max_total: Option<(u32, u32)>,
}

/// One of the reader's suggestions, as the limits read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnSuggestion {
    /// The day it was made, in the library's time zone.
    pub suggested_on: Date,
    /// Where it stands.
    pub status: SuggestionStatus,
}

/// Why a reader may not suggest now (item 9, checks 2 and 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LimitRefusal {
    /// The reader made `limit` suggestions in the period.
    #[error("the reader reached {limit} suggestions in {days} days")]
    TooManyInPeriod {
        /// `max_total`'s count.
        limit: u32,
        /// `max_total`'s days.
        days: u32,
    },
    /// The reader has `limit` pending suggestions.
    #[error("the reader has {limit} pending suggestions")]
    TooManyOpen {
        /// `max_open`.
        limit: u32,
    },
}

/// The first day whose suggestions count towards a period of `days` ending `today`: today
/// and the `days - 1` days before it (item 9, check 2).
///
/// Koha compares the stored day with the moment `NumberOfSuggestionDays` ago, so the first
/// day of its period counts only at midnight; whole days give the same answer for every
/// suggestion made after midnight.
#[must_use]
pub fn period_start(today: Date, days: u32) -> Date {
    let back = i64::from(days.max(1)) - 1;
    today.checked_sub(back.days()).unwrap_or(Date::MIN)
}

/// Whether the reader may make one more suggestion today, the period first and then the
/// open ones, in Koha's order.
///
/// Koha: `opac/opac-suggestions.pl`, `cud-add_confirm`.
///
/// # Errors
/// The first limit reached.
pub fn check_limits(
    limits: SuggestionLimits,
    today: Date,
    own: &[OwnSuggestion],
) -> Result<(), LimitRefusal> {
    if let Some((limit, days)) = limits.max_total {
        let from = period_start(today, days);
        let made = own
            .iter()
            .filter(|suggestion| suggestion.suggested_on >= from)
            .count();
        if made >= usize::try_from(limit).unwrap_or(usize::MAX) {
            return Err(LimitRefusal::TooManyInPeriod { limit, days });
        }
    }
    if let Some(limit) = limits.max_open {
        let open = own
            .iter()
            .filter(|suggestion| suggestion.status == SuggestionStatus::Pending)
            .count();
        if open >= usize::try_from(limit).unwrap_or(usize::MAX) {
            return Err(LimitRefusal::TooManyOpen { limit });
        }
    }
    Ok(())
}

/// What the reader's form does with a field (docs/specs/acquisitions/suggestions.md, item 4a).
///
/// Koha: `OPACSuggestionMandatoryFields` and `OPACSuggestionUnwantedFields`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FieldUse {
    /// It shows, and may stay empty.
    #[default]
    Optional,
    /// It shows, and must be filled.
    Required,
    /// It does not show.
    Hidden,
}

impl FieldUse {
    /// The name it is kept with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Optional => "optional",
            Self::Required => "required",
            Self::Hidden => "hidden",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Optional, Self::Required, Self::Hidden]
            .into_iter()
            .find(|field_use| field_use.name() == name)
    }
}

/// Who the server tells of each new suggestion (docs/specs/acquisitions/suggestions.md, item
/// 24b).
///
/// Koha: `EmailPurchaseSuggestions`, whose names these are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SuggestionMail {
    /// Nobody: the worklist shows it.
    #[default]
    Nobody,
    /// The branch where it is wanted.
    Branch,
    /// The library's own address, where answers to its messages go.
    Library,
    /// The address chosen for the suggestions.
    Address,
}

impl SuggestionMail {
    const ALL: [Self; 4] = [Self::Nobody, Self::Branch, Self::Library, Self::Address];

    /// The name it is kept with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nobody => "none",
            Self::Branch => "BranchEmailAddress",
            Self::Library => "KohaAdminEmailAddress",
            Self::Address => "EmailAddressForSuggestions",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mail| mail.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use proptest::prelude::*;

    fn made(on: Date, status: SuggestionStatus) -> OwnSuggestion {
        OwnSuggestion {
            suggested_on: on,
            status,
        }
    }

    #[test]
    fn names_round_trip_and_koha_codes_map() {
        for status in SuggestionStatus::ALL {
            assert_eq!(SuggestionStatus::from_name(status.as_str()), Some(status));
        }
        assert_eq!(
            SuggestionStatus::from_koha("ASKED"),
            Some(SuggestionStatus::Pending)
        );
        assert_eq!(
            SuggestionStatus::from_koha("AVAILABLE"),
            Some(SuggestionStatus::Available)
        );
        assert_eq!(SuggestionStatus::from_koha("MYSTATUS"), None);
        assert_eq!(SuggestionStatus::from_name("ASKED"), None);
    }

    #[test]
    fn only_orders_set_ordered_and_available() {
        assert!(SuggestionStatus::Checked.set_by_staff());
        assert!(SuggestionStatus::Pending.set_by_staff());
        assert!(!SuggestionStatus::Ordered.set_by_staff());
        assert!(!SuggestionStatus::Available.set_by_staff());
        assert!(SuggestionStatus::Pending.deletable_by_reader());
        assert!(!SuggestionStatus::Checked.deletable_by_reader());
    }

    #[test]
    fn a_notice_goes_only_on_a_change_to_a_decision() {
        use SuggestionStatus::{Accepted, Available, Checked, Ordered, Pending, Rejected};
        assert_eq!(
            notice_for(Pending, Accepted),
            Some(SuggestionDecision::Accepted)
        );
        assert_eq!(
            notice_for(Accepted, Rejected),
            Some(SuggestionDecision::Rejected)
        );
        assert_eq!(
            notice_for(Accepted, Ordered),
            Some(SuggestionDecision::Ordered)
        );
        assert_eq!(
            notice_for(Ordered, Available),
            Some(SuggestionDecision::Available)
        );
        assert_eq!(notice_for(Available, Available), None);
        assert_eq!(notice_for(Accepted, Accepted), None);
        assert_eq!(notice_for(Pending, Checked), None);
        assert_eq!(notice_for(Checked, Pending), None);
    }

    #[test]
    fn the_period_counts_today_and_the_days_before() {
        let today = date(2026, 12, 6);
        assert_eq!(period_start(today, 1), today);
        assert_eq!(period_start(today, 7), date(2026, 11, 30));
        assert_eq!(period_start(today, 0), today);
        // Edge case 1: two today refuse a third today; tomorrow is a new period.
        let limits = SuggestionLimits {
            max_open: None,
            max_total: Some((2, 1)),
        };
        let own = [
            made(today, SuggestionStatus::Pending),
            made(today, SuggestionStatus::Rejected),
        ];
        assert_eq!(
            check_limits(limits, today, &own),
            Err(LimitRefusal::TooManyInPeriod { limit: 2, days: 1 })
        );
        assert_eq!(check_limits(limits, date(2026, 12, 7), &own), Ok(()));
    }

    #[test]
    fn only_pending_suggestions_are_open() {
        let today = date(2026, 12, 6);
        let limits = SuggestionLimits {
            max_open: Some(1),
            max_total: None,
        };
        // Edge case 2: one pending and one accepted refuse; once checked, accepted.
        let mut own = [
            made(date(2026, 1, 2), SuggestionStatus::Pending),
            made(date(2026, 1, 3), SuggestionStatus::Accepted),
        ];
        assert_eq!(
            check_limits(limits, today, &own),
            Err(LimitRefusal::TooManyOpen { limit: 1 })
        );
        own[0].status = SuggestionStatus::Checked;
        assert_eq!(check_limits(limits, today, &own), Ok(()));
    }

    #[test]
    fn the_period_is_checked_before_the_open_ones() {
        let today = date(2026, 12, 6);
        let limits = SuggestionLimits {
            max_open: Some(1),
            max_total: Some((1, 30)),
        };
        let own = [made(today, SuggestionStatus::Pending)];
        assert_eq!(
            check_limits(limits, today, &own),
            Err(LimitRefusal::TooManyInPeriod { limit: 1, days: 30 })
        );
    }

    proptest! {
        #[test]
        fn no_limits_never_refuse(
            days in proptest::collection::vec((0i16..400, 0usize..6), 0..40),
        ) {
            let today = date(2026, 12, 6);
            let own: Vec<_> = days
                .iter()
                .map(|(back, status)| made(
                    today.checked_sub(i64::from(*back).days()).unwrap(),
                    SuggestionStatus::ALL[*status],
                ))
                .collect();
            prop_assert_eq!(check_limits(SuggestionLimits::default(), today, &own), Ok(()));
        }

        #[test]
        fn a_reader_under_both_limits_may_suggest(
            open in 0u32..5,
            total in 0u32..5,
            days in 1u32..60,
        ) {
            let today = date(2026, 12, 6);
            let own: Vec<_> = (0..open.min(total))
                .map(|_| made(today, SuggestionStatus::Pending))
                .collect();
            let limits = SuggestionLimits {
                max_open: Some(open + 1),
                max_total: Some((total + 1, days)),
            };
            prop_assert_eq!(check_limits(limits, today, &own), Ok(()));
        }
    }
}
