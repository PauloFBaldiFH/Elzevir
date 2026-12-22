// SPDX-License-Identifier: GPL-3.0-or-later
//! Days of the week on which a scheduled backup runs.

use crate::Messages;
use jiff::civil::Weekday;
use serde::{Deserialize, Serialize};

const NAMES: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
const LABELS: [&str; 7] = [
    "day-1", "day-2", "day-3", "day-4", "day-5", "day-6", "day-7",
];
const EVERY: u8 = 0b111_1111;

/// One or more days of the week. A schedule without a day cannot be represented: pausing
/// is the absence of a schedule.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<&'static str>")]
pub struct Weekdays(u8);

/// The list has no day, a repeated day or a word that is not a day.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("days must be one or more different days of the week, from monday to sunday")]
pub struct InvalidWeekdays;

impl Default for Weekdays {
    fn default() -> Self {
        Self(EVERY)
    }
}

impl TryFrom<Vec<String>> for Weekdays {
    type Error = InvalidWeekdays;

    fn try_from(names: Vec<String>) -> Result<Self, InvalidWeekdays> {
        let mut days = 0;
        for name in names {
            let index = NAMES
                .iter()
                .position(|known| *known == name)
                .ok_or(InvalidWeekdays)?;
            if days & (1 << index) != 0 {
                return Err(InvalidWeekdays);
            }
            days |= 1 << index;
        }
        if days == 0 {
            return Err(InvalidWeekdays);
        }
        Ok(Self(days))
    }
}

impl From<Weekdays> for Vec<&'static str> {
    fn from(days: Weekdays) -> Self {
        days.indexes()
            .filter_map(|index| NAMES.get(index).copied())
            .collect()
    }
}

impl Weekdays {
    /// Whether this is every day of the week.
    #[must_use]
    pub const fn is_every(&self) -> bool {
        self.0 == EVERY
    }

    /// Whether the schedule runs on this day.
    #[must_use]
    pub fn contains(self, day: Weekday) -> bool {
        self.0 & (1 << day.to_monday_zero_offset()) != 0
    }

    /// The days as the digits a form edits, with 1 for Monday.
    pub(crate) fn digits(self) -> String {
        self.indexes()
            .map(|index| char::from(b'1'.saturating_add(u8::try_from(index).unwrap_or(0))))
            .collect()
    }

    /// Reads what [`Self::digits`] wrote. The form cannot leave it empty.
    pub(crate) fn from_digits(digits: &str) -> Option<Self> {
        let mut days = 0;
        for digit in digits.bytes() {
            days |= 1_u8 << digit.checked_sub(b'1').filter(|index| *index < 7)?;
        }
        (days != 0).then_some(Self(days))
    }

    /// Marks or clears one day. The last marked day stays, because no day means no schedule.
    pub(crate) fn toggled(self, digit: &str) -> Self {
        let Some(day) = Self::from_digits(digit) else {
            return self;
        };
        let days = self.0 ^ day.0;
        if days == 0 { self } else { Self(days) }
    }

    /// The days in as few words as fit a card.
    pub(crate) fn summary(self, m: &Messages) -> String {
        let count = self.0.count_ones();
        let run = self.0 >> self.0.trailing_zeros();
        if self.is_every() {
            m.get("days-every")
        } else if count >= 3 && run.trailing_ones() == count {
            let mut days = self.indexes();
            let name = |index: Option<usize>| {
                index
                    .and_then(|index| LABELS.get(index))
                    .map(|key| m.get(key))
                    .unwrap_or_default()
            };
            let first = name(days.next());
            m.values(
                "days-range",
                &[("first", first), ("last", name(days.last()))],
            )
        } else if count > 3 {
            m.values("days-count", &[("count", count.to_string())])
        } else {
            self.list(m)
        }
    }

    /// The days and the time of a schedule, as a card shows them.
    pub(crate) fn cadence(self, daily: &str, m: &Messages) -> String {
        format!("{} · {}", self.summary(m), crate::dashboard::text(daily))
    }

    /// Every day by name.
    pub(crate) fn list(self, m: &Messages) -> String {
        if self.is_every() {
            return m.get("days-every");
        }
        self.indexes()
            .filter_map(|index| LABELS.get(index))
            .map(|key| m.get(key))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn indexes(self) -> impl Iterator<Item = usize> {
        (0..7).filter(move |index| self.0 & (1 << index) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(names: &[&str]) -> Result<Weekdays, InvalidWeekdays> {
        names
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .try_into()
    }

    #[test]
    fn a_list_without_a_day_with_a_repeated_or_an_unknown_day_is_refused() {
        for names in [&[][..], &["friday", "friday"], &["sexta"], &["Friday"]] {
            assert_eq!(days(names), Err(InvalidWeekdays), "{names:?}");
        }
        let chosen = days(&["friday", "monday"]).unwrap();
        assert!(chosen.contains(Weekday::Monday) && chosen.contains(Weekday::Friday));
        assert!(!chosen.contains(Weekday::Sunday));
        assert_eq!(Vec::from(chosen), ["monday", "friday"]);
        assert_eq!(Weekdays::from_digits(&chosen.digits()), Some(chosen));
    }

    #[test]
    fn a_form_marks_and_clears_days_but_keeps_the_last_one() {
        let friday = Weekdays::from_digits("5").unwrap();
        assert_eq!(friday.toggled("5"), friday);
        assert_eq!(friday.toggled("1").digits(), "15");
        assert_eq!(friday.toggled("1").toggled("5").digits(), "1");
        assert_eq!(Weekdays::default().toggled("7").digits(), "123456");
        assert_eq!(friday.toggled("8"), friday);
        assert_eq!(Weekdays::from_digits(""), None);
        assert_eq!(Weekdays::from_digits("0"), None);
    }

    #[test]
    fn days_read_in_few_words_in_both_languages() {
        for (lang, expected) in [
            (
                "en",
                ["Every day", "Mon to Fri", "Mon, Wed, Fri", "4 days a week"],
            ),
            (
                "pt-BR",
                [
                    "Todos os dias",
                    "Seg a Sex",
                    "Seg, Qua, Sex",
                    "4 dias por semana",
                ],
            ),
        ] {
            let m = Messages::new(lang).unwrap();
            for (digits, words) in ["1234567", "12345", "135", "1246"].iter().zip(expected) {
                let days = Weekdays::from_digits(digits).unwrap();
                assert_eq!(days.summary(&m), words);
            }
        }
    }
}
