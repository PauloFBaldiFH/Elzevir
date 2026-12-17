// SPDX-License-Identifier: GPL-3.0-or-later
//! Which order lines are late and which can be claimed
//! (docs/specs/acquisitions/late-orders.md, items 1 to 3 and 9): one pure rule, with "today"
//! given in the library's time zone.

use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::order_line::LineStatus;

/// The longest delay, in days (item 2; Koha's form takes up to three digits).
pub const MAX_DELAY: u16 = 999;

/// How many days ago a basket must have been closed for its lines to be late (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Delay(u16);

impl Delay {
    /// The delay of `days`, or `None` above [`MAX_DELAY`].
    #[must_use]
    pub const fn days(days: u16) -> Option<Self> {
        if days > MAX_DELAY {
            None
        } else {
            Some(Self(days))
        }
    }

    /// The delay typed in a form: empty is 0, as Koha's page reads an empty field; anything
    /// but a whole number from 0 to 999 is `None`.
    ///
    /// Koha: `acqui/lateorders.pl` (`$input->param('delay') // 0`, `/^\d{1,3}$/`)
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Self(0));
        }
        if text.len() > 3 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        text.parse().ok().and_then(Self::days)
    }

    /// The number of days.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// The optional first and last expected days a late line must fall between (item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Window {
    /// The first day, included.
    pub from: Option<Date>,
    /// The last day, included.
    pub to: Option<Date>,
}

/// Why a filter is refused (items 2 and 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum FilterRefusal {
    /// The first day comes after the last.
    #[error("the first expected day comes after the last")]
    WindowReversed,
}

impl Window {
    /// The window, or why it is refused: a first day after the last.
    ///
    /// # Errors
    /// [`FilterRefusal::WindowReversed`].
    pub fn new(from: Option<Date>, to: Option<Date>) -> Result<Self, FilterRefusal> {
        match (from, to) {
            (Some(from), Some(to)) if from > to => Err(FilterRefusal::WindowReversed),
            _ => Ok(Self { from, to }),
        }
    }

    /// Whether `expected` falls in the window on `today`: with only a first day, today is
    /// the last, as Koha adds it; with neither, every day does.
    ///
    /// Koha: `Koha::Acquisition::Orders::filter_by_lates` (`estimated_from`,
    /// `estimated_to`)
    #[must_use]
    pub fn holds(self, expected: Date, today: Date) -> bool {
        let last = match (self.from, self.to) {
            (_, Some(to)) => Some(to),
            (Some(_), None) => Some(today),
            (None, None) => None,
        };
        self.from.is_none_or(|from| expected >= from) && last.is_none_or(|last| expected <= last)
    }
}

/// What the rule reads of a line (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineWait {
    /// The day its basket was closed, `None` while it is open.
    pub closed_on: Option<Date>,
    /// The line's status.
    pub status: LineStatus,
    /// Copies ordered.
    pub quantity: u32,
    /// Copies received.
    pub received: u32,
    /// The expected delivery date typed on the line.
    pub delivery_on: Option<Date>,
    /// The vendor's delivery time in days, if it has one.
    pub delivery_days: Option<u16>,
}

impl LineWait {
    /// Whether the line can be claimed: in a closed basket, ordered or partly received, with
    /// fewer copies received than ordered (items 1.1 to 1.3 and 9). A standing basket is
    /// never closed, so its lines never are.
    ///
    /// Koha: `Koha::Acquisition::Orders::filter_by_active` with `basketno.closedate` not
    /// null and `datecancellationprinted` null
    #[must_use]
    pub fn claimable(&self) -> bool {
        self.closed_on.is_some()
            && matches!(
                self.status,
                LineStatus::Ordered | LineStatus::PartlyReceived
            )
            && self.received < self.quantity
    }

    /// The expected delivery date: the line's own, or its basket's closing day plus the
    /// vendor's delivery time, or plus 0 without one; `None` while the basket is open
    /// (item 3).
    ///
    /// Koha: `DATE_ADD(closedate, INTERVAL COALESCE(deliverytime, 0) DAY)`
    #[must_use]
    pub fn expected_on(&self) -> Option<Date> {
        if self.delivery_on.is_some() {
            return self.delivery_on;
        }
        let closed_on = self.closed_on?;
        closed_on
            .checked_add(i64::from(self.delivery_days.unwrap_or(0)).days())
            .ok()
    }

    /// How many days ago the basket was closed, counted from `today` (item 4).
    ///
    /// Koha: `Koha::Acquisition::Basket::days_late`
    #[must_use]
    pub fn days_since_closed(&self, today: Date) -> Option<i32> {
        let closed_on = self.closed_on?;
        Some(today.since(closed_on).ok()?.get_days())
    }

    /// Whether the line is late on `today` for `delay` and `window` (item 1): claimable,
    /// its basket closed `delay` days ago or earlier, and its expected date in `window`.
    ///
    /// Koha: `Koha::Acquisition::Orders::filter_by_lates`
    #[must_use]
    pub fn is_late(&self, delay: Delay, window: Window, today: Date) -> bool {
        let Some(closed_on) = self.closed_on else {
            return false;
        };
        let Ok(latest) = today.checked_sub(i64::from(delay.get()).days()) else {
            return false;
        };
        self.claimable()
            && closed_on <= latest
            && self
                .expected_on()
                .is_some_and(|expected| window.holds(expected, today))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const TODAY: Date = date(2027, 3, 10);

    fn days_ago(days: i64) -> Date {
        TODAY.checked_sub(days.days()).unwrap()
    }

    /// An ordered line of a basket closed `closed` days ago, of a vendor that delivers in
    /// two days, as Koha's `filter_by_late` subtest builds them.
    fn line(closed: Option<i64>) -> LineWait {
        LineWait {
            closed_on: closed.map(days_ago),
            status: LineStatus::Ordered,
            quantity: 1,
            received: 0,
            delivery_on: None,
            delivery_days: Some(2),
        }
    }

    fn delay(days: u16) -> Delay {
        Delay::days(days).unwrap()
    }

    fn window(from: Option<i64>, to: Option<i64>) -> Window {
        Window::new(from.map(days_ago), to.map(days_ago)).unwrap()
    }

    /// Koha's `t/db_dependent/Koha/Acquisition/Order.t`, subtest `filter_by_late`: an open
    /// basket, baskets closed 1, 3 and 5 days ago, and a complete line in the last one.
    fn koha_lines() -> Vec<LineWait> {
        let complete = LineWait {
            status: LineStatus::Complete,
            ..line(Some(5))
        };
        vec![
            line(None),
            line(Some(1)),
            line(Some(3)),
            line(Some(5)),
            complete,
        ]
    }

    fn late(lines: &[LineWait], delay: Delay, window: Window) -> usize {
        lines
            .iter()
            .filter(|line| line.is_late(delay, window, TODAY))
            .count()
    }

    #[test]
    fn the_delay_gives_koha_s_counts() {
        let lines = koha_lines();
        for (days, expected) in [(0, 3), (1, 3), (3, 2), (4, 1), (5, 1), (6, 0)] {
            assert_eq!(
                late(&lines, delay(days), Window::default()),
                expected,
                "delay {days}"
            );
        }
    }

    #[test]
    fn the_window_gives_koha_s_counts() {
        let lines = koha_lines();
        let late = |from, to| late(&lines, Delay::default(), window(from, to));
        // Expected tomorrow, yesterday and three days ago; from-only windows end today.
        for (from, expected) in [(6, 2), (5, 2), (4, 2), (3, 2), (1, 1)] {
            assert_eq!(late(Some(from), None), expected, "from {from} days ago");
        }
        assert_eq!(late(Some(4), Some(3)), 1);
        assert_eq!(late(None, Some(2)), 1, "a last day alone has no first");
        assert_eq!(
            late(None, Some(-1)),
            3,
            "tomorrow's line counts up to tomorrow"
        );
    }

    #[test]
    fn a_line_s_own_date_wins_over_the_vendor_s_delivery_time() {
        // Koha's last scenario: a basket closed today, its line expected two days ago.
        let own = LineWait {
            delivery_on: Some(days_ago(2)),
            ..line(Some(0))
        };
        assert_eq!(own.expected_on(), Some(days_ago(2)));
        assert!(own.is_late(Delay::default(), window(Some(3), Some(2)), TODAY));
        assert!(
            !own.is_late(delay(1), Window::default(), TODAY),
            "closed today"
        );
        let without_time = LineWait {
            delivery_days: None,
            ..line(Some(4))
        };
        assert_eq!(without_time.expected_on(), Some(days_ago(4)));
    }

    #[test]
    fn only_waiting_lines_of_closed_baskets_are_claimable() {
        let waiting = line(Some(3));
        assert!(waiting.claimable());
        let partly = LineWait {
            status: LineStatus::PartlyReceived,
            quantity: 3,
            received: 1,
            ..waiting
        };
        assert!(partly.claimable());
        for status in [LineStatus::New, LineStatus::Complete, LineStatus::Cancelled] {
            assert!(!LineWait { status, ..waiting }.claimable(), "{status:?}");
        }
        let received = LineWait {
            received: 1,
            ..waiting
        };
        assert!(!received.claimable());
        assert!(!line(None).claimable(), "an open basket");
        assert_eq!(waiting.days_since_closed(TODAY), Some(3));
        assert_eq!(line(None).days_since_closed(TODAY), None);
    }

    #[test]
    fn the_delay_and_window_are_read_as_koha_reads_them() {
        assert_eq!(Delay::parse(""), Some(Delay::default()));
        assert_eq!(Delay::parse(" 30 "), Some(delay(30)));
        assert_eq!(Delay::parse("999"), Some(delay(999)));
        for text in ["1000", "-1", "dez", "1.5", "0030"] {
            assert_eq!(Delay::parse(text), None, "{text}");
        }
        assert_eq!(Delay::days(1_000), None);
        assert_eq!(
            Window::new(Some(TODAY), Some(days_ago(1))),
            Err(FilterRefusal::WindowReversed)
        );
        assert!(Window::new(Some(TODAY), Some(TODAY)).is_ok());
    }
}
