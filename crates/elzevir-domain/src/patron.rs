// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons and their categories: identities, the CPF and the enrolment period
//! (docs/specs/circulation/patrons.md).

use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// A patron of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PatronId(pub i64);

/// A patron category, created freely by the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PatronCategoryId(pub i64);

/// An additional patron field the library defined (docs/specs/circulation/patron-attributes.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PatronFieldId(pub i64);

/// One option of an additional patron field chosen from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PatronFieldOptionId(pub i64);

/// Most months an enrolment period may last.
pub const MAX_ENROLMENT_MONTHS: u16 = 999;

/// How long a patron of a category is enrolled for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Enrolment {
    /// This many months from the day of enrolment.
    Months(u16),
    /// Until this fixed day, whatever the day of enrolment.
    Until(Date),
}

impl Enrolment {
    /// The expiry date of a patron enrolled on `enrolled`. A month past the end of the
    /// shorter month stops at its last day (31 January + 1 month = end of February).
    /// `None` when the date falls outside the calendar.
    ///
    /// Koha: `Koha::Patron::Category::get_expiry_date`.
    #[must_use]
    pub fn expiry(self, enrolled: Date) -> Option<Date> {
        match self {
            // jiff clamps the day to the end of the month, as Koha's `end_of_month => 'limit'`.
            Self::Months(months) => enrolled.checked_add(i64::from(months).months()).ok(),
            Self::Until(day) => Some(day),
        }
    }
}

/// Where a renewed enrolment's new period starts (docs/specs/circulation/patrons.md,
/// item 27; Koha: `BorrowerRenewalPeriodBase`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrolmentRenewalBase {
    /// From today, Koha's default (`now`).
    #[default]
    Now,
    /// From the current expiry (`dateexpiry`).
    Expiry,
    /// From the later of today and the current expiry (`combination`).
    Combination,
}

impl EnrolmentRenewalBase {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Expiry => "dateexpiry",
            Self::Combination => "combination",
        }
    }

    /// The value of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::Now, Self::Expiry, Self::Combination]
            .into_iter()
            .find(|base| base.koha_name() == name)
    }
}

/// The expiry of an enrolment renewed on `today`, in a category of period `enrolment`,
/// whose enrolment ends on `expiry`; `None` when the date falls outside the calendar.
///
/// Koha: `Koha::Patron::renew_account`. Its `combination` compares now, with its time, to
/// the expiry at midnight, so on the expiry day it counts from today, the same day.
#[must_use]
pub fn renewed_expiry(
    base: EnrolmentRenewalBase,
    enrolment: Enrolment,
    expiry: Date,
    today: Date,
) -> Option<Date> {
    let from = match base {
        EnrolmentRenewalBase::Now => today,
        EnrolmentRenewalBase::Expiry => expiry,
        EnrolmentRenewalBase::Combination => today.max(expiry),
    };
    enrolment.expiry(from)
}

/// Whether a patron whose enrolment ends on `expiry` is expired on `today`.
///
/// Koha: `Koha::Patron::is_expired`.
#[must_use]
pub fn is_expired(expiry: Date, today: Date) -> bool {
    expiry < today
}

/// The longest card number the record holds, in characters (Koha: `borrowers.cardnumber`,
/// `varchar(32)`).
pub const LONGEST_CARD_NUMBER: u32 = 32;

/// How many characters the library's card numbers have
/// (docs/specs/circulation/patrons.md, items 53 to 57).
///
/// Koha: `CardnumberLength`, in `Koha::Policy::Patrons::Cardnumber::get_valid_length`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardLength {
    shortest: u32,
    longest: u32,
}

impl CardLength {
    /// From `shortest` to `longest`; zero sets no limit. As in Koha, a shortest above the
    /// longest gives way to it.
    #[must_use]
    pub const fn new(shortest: u32, longest: u32) -> Self {
        let longest = if longest == 0 || longest > LONGEST_CARD_NUMBER {
            LONGEST_CARD_NUMBER
        } else {
            longest
        };
        let shortest = if shortest == 0 { 1 } else { shortest };
        Self {
            shortest: if shortest > longest {
                longest
            } else {
                shortest
            },
            longest,
        }
    }

    /// The shortest and the longest number, both among those it takes.
    #[must_use]
    pub const fn range(self) -> (u32, u32) {
        (self.shortest, self.longest)
    }

    /// Whether a number of this length is one of the library's.
    #[must_use]
    pub fn takes(self, cardnumber: &str) -> bool {
        u32::try_from(cardnumber.chars().count())
            .is_ok_and(|length| (self.shortest..=self.longest).contains(&length))
    }

    /// A number the system gives, with the zeros that take it to the shortest length.
    #[must_use]
    pub fn filled(self, number: &str) -> String {
        let width = usize::try_from(self.shortest).unwrap_or_default();
        format!("{number:0>width$}")
    }
}

/// How many whole years someone born on `born` has on `day`; who was born on 29 February
/// completes a year on 1 March when the year has no such day.
///
/// Koha: `Koha::Patron::get_age`.
#[must_use]
pub fn age_on(born: Date, day: Date) -> u32 {
    let had_birthday = (day.month(), day.day()) >= (born.month(), born.day());
    let years = i32::from(day.year()) - i32::from(born.year()) - i32::from(!had_birthday);
    u32::try_from(years).unwrap_or(0)
}

/// The greatest age at which the library registers someone; zero sets no limit
/// (docs/specs/circulation/patrons.md, items 63 to 67).
///
/// Koha: `PatronAgeRestriction` and `PatronSelfRegistrationAgeRestriction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgeLimit(u32);

impl AgeLimit {
    /// A limit of `years`, or none at zero.
    #[must_use]
    pub const fn new(years: u32) -> Self {
        Self(years)
    }

    /// The greatest age, or `None` without a limit.
    #[must_use]
    pub const fn years(self) -> Option<u32> {
        if self.0 == 0 { None } else { Some(self.0) }
    }

    /// Whether someone born on `born` is past the limit when registered on `enrolled`.
    #[must_use]
    pub fn refuses(self, born: Date, enrolled: Date) -> bool {
        self.years()
            .is_some_and(|years| age_on(born, enrolled) > years)
    }
}

/// How many days an enrolment that has not ended still lasts; `None` once it ended.
fn days_left(expiry: Date, today: Date) -> Option<u32> {
    let left = today.until(expiry).ok()?.get_days();
    u32::try_from(left).ok()
}

/// Whether the desk and the portal warn on `today` that an enrolment ending on `expiry`
/// is about to end, `days` being how many days before they start; zero never warns.
///
/// Koha: `Koha::Patron::is_going_to_expire`, which its callers ask only of an enrolment
/// that has not ended.
#[must_use]
pub fn enrolment_ends_soon(expiry: Date, today: Date, days: u32) -> bool {
    days > 0 && days_left(expiry, today).is_some_and(|left| left <= days)
}

/// Whether a SIP2 terminal says on `today` that an enrolment ending on `expiry` is about
/// to end: one day later than [`enrolment_ends_soon`], as Koha counts it there.
///
/// Koha: `C4::SIP::ILS::Patron::new`.
#[must_use]
pub fn terminal_tells_enrolment_end(expiry: Date, today: Date, days: u32) -> bool {
    days_left(expiry, today).is_some_and(|left| left < days)
}

/// A Brazilian taxpayer number: 11 digits whose last two check the first nine.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Cpf(String);

/// Why a text is not a CPF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CpfError {
    /// Not 11 digits once dots, dashes and spaces are taken out.
    #[error("a CPF has 11 digits")]
    Length,
    /// A character other than a digit, dot, dash or space.
    #[error("a CPF holds only digits, dots and a dash")]
    Character,
    /// The check digits do not match, or all digits are the same.
    #[error("the CPF check digits do not match")]
    CheckDigits,
}

impl Cpf {
    /// Reads a CPF typed with or without punctuation.
    ///
    /// # Errors
    ///
    /// [`CpfError`] when the text is not a valid CPF.
    pub fn parse(text: &str) -> Result<Self, CpfError> {
        let mut digits = Vec::with_capacity(11);
        for c in text.chars() {
            match c {
                '0'..='9' => digits.push(u32::from(c) - u32::from('0')),
                '.' | '-' | ' ' => {}
                _ => return Err(CpfError::Character),
            }
        }
        if digits.len() != 11 {
            return Err(CpfError::Length);
        }
        let first = digits.first().copied();
        if digits.iter().all(|d| Some(*d) == first) {
            return Err(CpfError::CheckDigits);
        }
        let ninth = check_digit(digits.iter().take(9));
        let tenth = check_digit(digits.iter().take(10));
        if digits.get(9) != Some(&ninth) || digits.get(10) != Some(&tenth) {
            return Err(CpfError::CheckDigits);
        }
        Ok(Self(
            digits
                .iter()
                .filter_map(|d| char::from_digit(*d, 10))
                .collect(),
        ))
    }

    /// The 11 digits, without punctuation, as stored.
    #[must_use]
    pub fn digits(&self) -> &str {
        &self.0
    }

    /// The CPF as shown on screen: only the middle six digits, `***.456.789-**`.
    #[must_use]
    pub fn masked(&self) -> String {
        let middle = self.0.get(3..9).unwrap_or_default();
        let (left, right) = middle.split_at(middle.len().min(3));
        format!("***.{left}.{right}-**")
    }

    /// The whole CPF with its punctuation, `123.456.789-09`, for the explicit "Show CPF"
    /// (interface §18.4).
    #[must_use]
    pub fn formatted(&self) -> String {
        let part = |range: std::ops::Range<usize>| self.0.get(range).unwrap_or_default();
        format!(
            "{}.{}.{}-{}",
            part(0..3),
            part(3..6),
            part(6..9),
            part(9..11)
        )
    }
}

/// The check digit of `digits`: weights from `len + 1` down to 2, sum × 10 mod 11, and
/// 10 counts as 0.
fn check_digit<'a>(digits: impl ExactSizeIterator<Item = &'a u32>) -> u32 {
    let mut weight = u32::try_from(digits.len()).unwrap_or(0) + 1;
    let mut sum = 0;
    for digit in digits {
        sum += digit * weight;
        weight = weight.saturating_sub(1);
    }
    match sum * 10 % 11 {
        10 => 0,
        rest => rest,
    }
}

impl TryFrom<String> for Cpf {
    type Error = CpfError;

    fn try_from(text: String) -> Result<Self, CpfError> {
        Self::parse(&text)
    }
}

impl From<Cpf> for String {
    fn from(cpf: Cpf) -> Self {
        cpf.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renewal_counts_from_its_base() {
        let year = Enrolment::Months(12);
        let today = date(2026, 12, 5);
        let ahead = date(2027, 3, 31);
        let behind = date(2026, 1, 31);
        let renew = |base, expiry| renewed_expiry(base, year, expiry, today).unwrap();
        assert_eq!(renew(EnrolmentRenewalBase::Now, ahead), date(2027, 12, 5));
        assert_eq!(
            renew(EnrolmentRenewalBase::Expiry, ahead),
            date(2028, 3, 31)
        );
        assert_eq!(
            renew(EnrolmentRenewalBase::Expiry, behind),
            date(2027, 1, 31)
        );
        assert_eq!(
            renew(EnrolmentRenewalBase::Combination, ahead),
            date(2028, 3, 31)
        );
        assert_eq!(
            renew(EnrolmentRenewalBase::Combination, behind),
            date(2027, 12, 5)
        );
        assert_eq!(
            renew(EnrolmentRenewalBase::Combination, today),
            date(2027, 12, 5)
        );
        let month = Enrolment::Months(1);
        let end = date(2027, 1, 31);
        assert_eq!(
            renewed_expiry(EnrolmentRenewalBase::Expiry, month, end, today),
            Some(date(2027, 2, 28))
        );
        let fixed = Enrolment::Until(date(2027, 6, 30));
        for base in [EnrolmentRenewalBase::Now, EnrolmentRenewalBase::Expiry] {
            assert_eq!(
                renewed_expiry(base, fixed, ahead, today),
                Some(date(2027, 6, 30))
            );
        }
        assert_eq!(
            renewed_expiry(EnrolmentRenewalBase::Expiry, year, Date::MAX, today),
            None
        );
    }
    use jiff::civil::date;

    #[test]
    fn a_cpf_with_or_without_punctuation_keeps_its_digits() {
        let cpf = Cpf::parse("529.982.247-25").unwrap();
        assert_eq!(cpf.digits(), "52998224725");
        assert_eq!(Cpf::parse("52998224725").unwrap(), cpf);
        assert_eq!(cpf.masked(), "***.982.247-**");
        assert_eq!(cpf.formatted(), "529.982.247-25");
    }

    #[test]
    fn a_wrong_cpf_is_refused() {
        assert_eq!(Cpf::parse("529.982.247-26"), Err(CpfError::CheckDigits));
        assert_eq!(Cpf::parse("111.111.111-11"), Err(CpfError::CheckDigits));
        assert_eq!(Cpf::parse("5299822472"), Err(CpfError::Length));
        assert_eq!(Cpf::parse("529/982/247-25"), Err(CpfError::Character));
        // Check digit 10 counts as 0.
        assert!(Cpf::parse("000.000.006-04").is_ok());
    }

    #[test]
    fn months_stop_at_the_end_of_a_shorter_month() {
        assert_eq!(
            Enrolment::Months(1).expiry(date(2026, 1, 31)),
            Some(date(2026, 2, 28))
        );
        assert_eq!(
            Enrolment::Months(1).expiry(date(2028, 1, 31)),
            Some(date(2028, 2, 29))
        );
        assert_eq!(
            Enrolment::Months(12).expiry(date(2026, 11, 19)),
            Some(date(2027, 11, 19))
        );
        assert_eq!(
            Enrolment::Until(date(2026, 12, 31)).expiry(date(2026, 11, 19)),
            Some(date(2026, 12, 31))
        );
    }

    #[test]
    fn a_patron_expires_the_day_after_the_expiry_date() {
        assert!(!is_expired(date(2026, 11, 19), date(2026, 11, 19)));
        assert!(is_expired(date(2026, 11, 18), date(2026, 11, 19)));
    }
}
