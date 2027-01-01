// SPDX-License-Identifier: GPL-3.0-or-later
//! The formats an additional patron field may ask for: a closed list, with no expression to
//! write (docs/specs/circulation/patron-attributes.md, items 21 to 26).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron::Cpf;

/// The longest text a field keeps, in characters.
pub const LONGEST: u32 = 255;

/// How many characters a text has, from the shortest to the longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextLength {
    shortest: u32,
    longest: u32,
}

impl TextLength {
    /// Any text the field keeps.
    pub const ANY: Self = Self {
        shortest: 1,
        longest: LONGEST,
    };

    /// From `shortest` to `longest` characters; none when no text could have them.
    #[must_use]
    pub const fn new(shortest: u32, longest: u32) -> Option<Self> {
        if shortest == 0 || shortest > longest || longest > LONGEST {
            return None;
        }
        Some(Self { shortest, longest })
    }

    /// The shortest and the longest.
    #[must_use]
    pub const fn range(self) -> (u32, u32) {
        (self.shortest, self.longest)
    }

    fn takes(self, text: &str) -> bool {
        u32::try_from(text.chars().count())
            .is_ok_and(|length| (self.shortest..=self.longest).contains(&length))
    }
}

/// The days a date may be, each end included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateRange {
    earliest: Option<Date>,
    latest: Option<Date>,
}

impl DateRange {
    /// Any day.
    pub const ANY: Self = Self {
        earliest: None,
        latest: None,
    };

    /// From `earliest` to `latest`; none when no day is between them.
    #[must_use]
    pub fn new(earliest: Option<Date>, latest: Option<Date>) -> Option<Self> {
        let crossed = earliest
            .zip(latest)
            .is_some_and(|(earliest, latest)| earliest > latest);
        (!crossed).then_some(Self { earliest, latest })
    }

    /// The first and the last day.
    #[must_use]
    pub const fn ends(self) -> (Option<Date>, Option<Date>) {
        (self.earliest, self.latest)
    }

    /// Whether `day` is one of them.
    #[must_use]
    pub fn takes(self, day: Date) -> bool {
        self.earliest.is_none_or(|earliest| earliest <= day)
            && self.latest.is_none_or(|latest| day <= latest)
    }
}

/// What a text has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextFormat {
    /// Any characters.
    Free(TextLength),
    /// Only digits.
    Digits(TextLength),
    /// Only letters and digits, without spaces or marks.
    LettersAndDigits(TextLength),
    /// An e-mail address.
    Email,
    /// A CPF, with its check digits.
    Cpf,
    /// A CEP, the Brazilian postal code: eight digits.
    PostalCode,
    /// A telephone number: from 8 to 15 digits, with the marks people write.
    Phone,
}

impl Default for TextFormat {
    fn default() -> Self {
        Self::Free(TextLength::ANY)
    }
}

impl TextFormat {
    /// The name the forms post and the store keeps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Free(_) => "text",
            Self::Digits(_) => "digits",
            Self::LettersAndDigits(_) => "letters-digits",
            Self::Email => "email",
            Self::Cpf => "cpf",
            Self::PostalCode => "postal-code",
            Self::Phone => "phone",
        }
    }

    /// The format called `name`, with this `length` where the format has one.
    #[must_use]
    pub fn from_name(name: &str, length: TextLength) -> Option<Self> {
        [
            Self::Free(length),
            Self::Digits(length),
            Self::LettersAndDigits(length),
            Self::Email,
            Self::Cpf,
            Self::PostalCode,
            Self::Phone,
        ]
        .into_iter()
        .find(|format| format.name() == name)
    }

    /// The length it asks for; none where the format says it.
    #[must_use]
    pub const fn length(self) -> Option<TextLength> {
        match self {
            Self::Free(length) | Self::Digits(length) | Self::LettersAndDigits(length) => {
                Some(length)
            }
            Self::Email | Self::Cpf | Self::PostalCode | Self::Phone => None,
        }
    }

    /// `typed` as the field keeps it, always written the same way, so that two patrons with
    /// one CPF or CEP hold the same value; none when it does not fit the format.
    #[must_use]
    pub fn written(self, typed: &str) -> Option<String> {
        let typed = typed.trim();
        let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
        let only = |also: &str| {
            typed
                .chars()
                .all(|letter| letter.is_ascii_digit() || also.contains(letter))
        };
        let same = |fits: bool| fits.then(|| typed.to_owned());
        match self {
            Self::Free(length) => same(length.takes(typed)),
            Self::Digits(length) => same(only("") && length.takes(typed)),
            Self::LettersAndDigits(length) => {
                same(typed.chars().all(char::is_alphanumeric) && length.takes(typed))
            }
            Self::Email => same(crate::acquisitions::vendor::is_email(typed)),
            Self::Cpf => Cpf::parse(typed).ok().map(|cpf| cpf.formatted()),
            Self::PostalCode => {
                let digits = digits(typed);
                let (region, rest) = digits.split_at_checked(5)?;
                (only("-. ") && digits.len() == 8).then(|| format!("{region}-{rest}"))
            }
            Self::Phone => same(
                only("+-.() ")
                    && (8..=15).contains(&digits(typed).len())
                    && TextLength::ANY.takes(typed),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use proptest::prelude::*;

    fn length(shortest: u32, longest: u32) -> TextLength {
        TextLength::new(shortest, longest).unwrap()
    }

    #[test]
    fn a_range_that_nothing_fits_is_none() {
        for (shortest, longest) in [(0, 5), (6, 5), (1, 256)] {
            assert_eq!(TextLength::new(shortest, longest), None);
        }
        let (first, last) = (date(2026, 1, 1), date(2026, 12, 31));
        assert_eq!(DateRange::new(Some(last), Some(first)), None);
        let year = DateRange::new(Some(first), Some(last)).unwrap();
        assert!(year.takes(first) && year.takes(last));
        assert!(!year.takes(date(2025, 12, 31)) && !year.takes(date(2027, 1, 1)));
        let since = DateRange::new(Some(first), None).unwrap();
        assert!(since.takes(date(2099, 1, 1)) && DateRange::default().takes(first));
    }

    #[test]
    fn each_format_takes_its_texts_and_writes_them_one_way() {
        use TextFormat as F;
        let cases = [
            (F::default(), " 2º B ", Some("2º B")),
            (F::Free(length(1, 3)), "abcd", None),
            (F::Digits(length(5, 10)), "00123", Some("00123")),
            (F::Digits(length(5, 10)), "1234", None),
            (F::Digits(length(1, 10)), "12 3", None),
            (F::Digits(length(1, 10)), "١٢٣", None),
            (F::LettersAndDigits(length(1, 10)), "7ºB", Some("7ºB")),
            (F::LettersAndDigits(length(1, 10)), "É2", Some("É2")),
            (F::LettersAndDigits(length(1, 10)), "A-2", None),
            (F::Email, "bia@example.org", Some("bia@example.org")),
            (F::Email, "bia", None),
            (F::Cpf, "52998224725", Some("529.982.247-25")),
            (F::Cpf, "529.982.247-25", Some("529.982.247-25")),
            (F::Cpf, "52998224724", None),
            (F::PostalCode, "45.000000", Some("45000-000")),
            (F::PostalCode, "45000-000", Some("45000-000")),
            (F::PostalCode, "4500-000", None),
            (F::PostalCode, "CEP 45000000", None),
            (F::PostalCode, "é", None),
            (F::Phone, "+55 (77) 3333-4444", Some("+55 (77) 3333-4444")),
            (F::Phone, "3333-444", None),
            (F::Phone, "3333-4444 ramal 2", None),
        ];
        for (format, typed, kept) in cases {
            assert_eq!(format.written(typed).as_deref(), kept, "{format:?} {typed}");
        }
    }

    proptest! {
        #[test]
        fn what_is_written_is_taken_again_as_it_is(typed in "\\PC{0,40}|[0-9.() -]{1,20}") {
            let any = TextLength::ANY;
            for name in ["text", "digits", "letters-digits", "email", "cpf", "postal-code", "phone"] {
                let format = TextFormat::from_name(name, any).unwrap();
                prop_assert_eq!(format.name(), name);
                if let Some(written) = format.written(&typed) {
                    prop_assert_eq!(format.written(&written), Some(written));
                }
            }
        }
    }
}
