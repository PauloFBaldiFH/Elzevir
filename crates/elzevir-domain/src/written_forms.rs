// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library writes dates, times and amounts (docs/specs/opac/written-forms.md).

use jiff::civil::{Date, DateTime, Time};
use serde::{Deserialize, Serialize};

use crate::acquisitions::amount::DecimalMark;
use crate::language::Language;

/// How a date is written (Koha: `dateformat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DateForm {
    /// As the language of the text does.
    #[default]
    Language,
    /// `31/12/2026`.
    DayMonthYear,
    /// `31.12.2026`.
    DayMonthYearDots,
    /// `12/31/2026`.
    MonthDayYear,
    /// `2026-12-31`.
    YearMonthDay,
}

impl DateForm {
    /// Every form, in the order the screen offers them.
    pub const ALL: [Self; 5] = [
        Self::Language,
        Self::DayMonthYear,
        Self::DayMonthYearDots,
        Self::MonthDayYear,
        Self::YearMonthDay,
    ];

    /// The name stored and posted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::DayMonthYear => "dmy",
            Self::DayMonthYearDots => "dmy_dots",
            Self::MonthDayYear => "mdy",
            Self::YearMonthDay => "ymd",
        }
    }

    /// The form of a name [`Self::as_str`] writes.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.as_str() == name)
    }

    /// The day in a text of `language`.
    #[must_use]
    pub fn write(self, language: Language, day: Date) -> String {
        let (year, month, date) = (day.year(), day.month(), day.day());
        match self {
            Self::Language => match language {
                Language::English => Self::YearMonthDay.write(language, day),
                Language::Portuguese => Self::DayMonthYear.write(language, day),
            },
            Self::DayMonthYear => format!("{date:02}/{month:02}/{year:04}"),
            Self::DayMonthYearDots => format!("{date:02}.{month:02}.{year:04}"),
            Self::MonthDayYear => format!("{month:02}/{date:02}/{year:04}"),
            Self::YearMonthDay => day.to_string(),
        }
    }
}

/// How a time of the day is written (Koha: `TimeFormat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TimeForm {
    /// `15:05`.
    #[default]
    Hours24,
    /// `03:05 PM`.
    Hours12,
}

impl TimeForm {
    /// Every form, in the order the screen offers them.
    pub const ALL: [Self; 2] = [Self::Hours24, Self::Hours12];

    /// The name stored and posted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hours24 => "24",
            Self::Hours12 => "12",
        }
    }

    /// The form of a name [`Self::as_str`] writes.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.as_str() == name)
    }

    /// The time to the minute.
    #[must_use]
    pub fn write(self, time: Time) -> String {
        let (hour, minute) = (time.hour(), time.minute());
        match self {
            Self::Hours24 => format!("{hour:02}:{minute:02}"),
            Self::Hours12 => {
                let half = if hour < 12 { "AM" } else { "PM" };
                let shown = match hour % 12 {
                    0 => 12,
                    shown => shown,
                };
                format!("{shown:02}:{minute:02} {half}")
            }
        }
    }
}

/// How an amount is written (Koha: `CurrencyFormat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AmountForm {
    /// As the language of the text does.
    #[default]
    Language,
    /// `1,234.56`.
    CommaPoint,
    /// `1.234,56`.
    PointComma,
    /// `1 234,56`, with a space that does not break the line.
    SpaceComma,
    /// `1'234.56`.
    ApostrophePoint,
}

impl AmountForm {
    /// Every form, in the order the screen offers them.
    pub const ALL: [Self; 5] = [
        Self::Language,
        Self::PointComma,
        Self::CommaPoint,
        Self::SpaceComma,
        Self::ApostrophePoint,
    ];

    /// The name stored and posted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::CommaPoint => "comma_point",
            Self::PointComma => "point_comma",
            Self::SpaceComma => "space_comma",
            Self::ApostrophePoint => "apostrophe_point",
        }
    }

    /// The form of a name [`Self::as_str`] writes.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.as_str() == name)
    }

    /// The form itself, the language's own when it is the language that decides.
    const fn in_language(self, language: Language) -> Self {
        match (self, language) {
            (Self::Language, Language::English) => Self::CommaPoint,
            (Self::Language, Language::Portuguese) => Self::PointComma,
            (form, _) => form,
        }
    }

    /// The mark before the cents, which whoever types an amount uses too.
    #[must_use]
    pub const fn decimal_mark(self, language: Language) -> DecimalMark {
        match self.in_language(language) {
            Self::PointComma | Self::SpaceComma => DecimalMark::Comma,
            Self::Language | Self::CommaPoint | Self::ApostrophePoint => DecimalMark::Point,
        }
    }

    /// What goes between the thousands.
    const fn grouping(self, language: Language) -> char {
        match self.in_language(language) {
            Self::PointComma => '.',
            Self::SpaceComma => '\u{a0}',
            Self::ApostrophePoint => '\'',
            Self::Language | Self::CommaPoint => ',',
        }
    }

    /// `cents` with two decimal places and the thousands grouped.
    #[must_use]
    pub fn write(self, language: Language, cents: i128) -> String {
        let sign = if cents < 0 { "-" } else { "" };
        let cents = cents.unsigned_abs();
        let whole = (cents / 100).to_string();
        let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                grouped.push(self.grouping(language));
            }
            grouped.push(digit);
        }
        let mark = self.decimal_mark(language).character();
        format!("{sign}{grouped}{mark}{:02}", cents % 100)
    }
}

/// The library's choices of how dates, times and amounts are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct WrittenForms {
    /// The date.
    pub date: DateForm,
    /// The time of the day.
    pub time: TimeForm,
    /// The amount.
    pub amount: AmountForm,
}

impl WrittenForms {
    /// The day and the time of `at` in a text of `language`.
    #[must_use]
    pub fn moment(self, language: Language, at: DateTime) -> String {
        format!(
            "{} {}",
            self.date.write(language, at.date()),
            self.time.write(at.time())
        )
    }

    /// The day of `at`, with the time unless it is the end of the day, as a due date is
    /// told.
    ///
    /// Koha: `Koha::DateUtils::output_pref` with `as_due_date`.
    #[must_use]
    pub fn due(self, language: Language, at: DateTime) -> String {
        if (at.hour(), at.minute()) == (23, 59) {
            self.date.write(language, at.date())
        } else {
            self.moment(language, at)
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    #[test]
    fn each_date_form_is_koha_s_and_the_language_decides_until_somebody_does() {
        let day = date(2026, 3, 9);
        let written = |form: DateForm, language| form.write(language, day);
        for (form, text) in [
            (DateForm::DayMonthYear, "09/03/2026"),
            (DateForm::DayMonthYearDots, "09.03.2026"),
            (DateForm::MonthDayYear, "03/09/2026"),
            (DateForm::YearMonthDay, "2026-03-09"),
        ] {
            for language in Language::ALL {
                assert_eq!(written(form, language), text);
            }
        }
        assert_eq!(
            written(DateForm::Language, Language::Portuguese),
            "09/03/2026"
        );
        assert_eq!(written(DateForm::Language, Language::English), "2026-03-09");
    }

    #[test]
    fn the_twelve_hour_clock_has_no_hour_zero() {
        let twelve = |hour, minute| TimeForm::Hours12.write(time(hour, minute, 30, 0));
        assert_eq!(twelve(0, 5), "12:05 AM");
        assert_eq!(twelve(9, 0), "09:00 AM");
        assert_eq!(twelve(12, 0), "12:00 PM");
        assert_eq!(twelve(23, 59), "11:59 PM");
        assert_eq!(TimeForm::Hours24.write(time(0, 5, 0, 0)), "00:05");
    }

    #[test]
    fn an_amount_is_grouped_and_a_debt_keeps_its_sign() {
        let written = |form: AmountForm, cents| form.write(Language::Portuguese, cents);
        assert_eq!(written(AmountForm::Language, 123_456_789), "1.234.567,89");
        assert_eq!(written(AmountForm::CommaPoint, 123_456), "1,234.56");
        assert_eq!(written(AmountForm::SpaceComma, 123_456), "1\u{a0}234,56");
        assert_eq!(written(AmountForm::ApostrophePoint, -123_456), "-1'234.56");
        assert_eq!(written(AmountForm::PointComma, 5), "0,05");
        assert_eq!(
            AmountForm::Language.write(Language::English, 100_000),
            "1,000.00"
        );
        assert_eq!(
            AmountForm::CommaPoint.decimal_mark(Language::Portuguese),
            DecimalMark::Point
        );
    }

    #[test]
    fn a_due_date_at_the_end_of_the_day_says_no_time() {
        let forms = WrittenForms {
            time: TimeForm::Hours12,
            ..WrittenForms::default()
        };
        let due = |hour, minute| {
            forms.due(
                Language::Portuguese,
                date(2026, 3, 9).at(hour, minute, 0, 0),
            )
        };
        assert_eq!(due(23, 59), "09/03/2026");
        assert_eq!(due(18, 30), "09/03/2026 06:30 PM");
    }

    #[test]
    fn a_stored_name_reads_back_as_its_form() {
        assert!(
            DateForm::ALL
                .iter()
                .all(|form| DateForm::from_name(form.as_str()) == Some(*form))
        );
        assert!(
            TimeForm::ALL
                .iter()
                .all(|form| TimeForm::from_name(form.as_str()) == Some(*form))
        );
        assert!(
            AmountForm::ALL
                .iter()
                .all(|form| AmountForm::from_name(form.as_str()) == Some(*form))
        );
        assert_eq!(DateForm::from_name("metric"), None);
    }
}
