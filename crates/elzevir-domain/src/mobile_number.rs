// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's mobile number, which the messages to the phone go to
//! (docs/specs/circulation/message-preferences.md, items 13 and 14).

use serde::{Deserialize, Serialize};

/// A number in E.164 form: `+`, then 8 to 15 digits, the first not zero.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MobileNumber(String);

/// Why a text is not a mobile number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a phone number the messages can go to")]
pub struct MobileNumberError;

/// How a typed number became the stored one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberKind {
    /// Already complete, as stored.
    Complete,
    /// Completed or corrected: country or area code added, trunk or carrier prefix
    /// taken out, or the ninth digit of a Brazilian mobile added.
    Corrected,
    /// A Brazilian landline: kept, since a chat account may use it.
    Landline,
}

/// The country and area a number typed without them belongs to: the library's
/// (`[messages]` of `elzevir.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberDefaults {
    /// The calling code, digits only; empty is Brazil's, 55.
    pub country: String,
    /// The area code added to a number without one; empty refuses such numbers.
    pub area: String,
}

impl Default for NumberDefaults {
    fn default() -> Self {
        Self {
            country: BRAZIL.to_owned(),
            area: String::new(),
        }
    }
}

const BRAZIL: &str = "55";

/// The Brazilian area codes (DDD) in use.
const DDD: [u8; 67] = [
    11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 24, 27, 28, 31, 32, 33, 34, 35, 37, 38, 41, 42, 43,
    44, 45, 46, 47, 48, 49, 51, 53, 54, 55, 61, 62, 63, 64, 65, 66, 67, 68, 69, 71, 73, 74, 75, 77,
    79, 81, 82, 83, 84, 85, 86, 87, 88, 89, 91, 92, 93, 94, 95, 96, 97, 98, 99,
];

fn is_ddd(digits: &str) -> bool {
    digits.len() == 2 && digits.parse().is_ok_and(|code: u8| DDD.contains(&code))
}

fn digits_of(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

impl MobileNumber {
    /// Reads a number as typed or as Koha has it, completed with `defaults`.
    ///
    /// Koha Nexus: `KohaEasy::Messaging::normalize_phone`, the rules of its driver for
    /// messages to the phone.
    ///
    /// # Errors
    ///
    /// [`MobileNumberError`] when no number can be made of the text.
    pub fn read(
        raw: &str,
        defaults: &NumberDefaults,
    ) -> Result<(Self, NumberKind), MobileNumberError> {
        let raw = raw.trim_start();
        let country = match digits_of(&defaults.country) {
            code if code.is_empty() => BRAZIL.to_owned(),
            code => code,
        };
        let area = digits_of(&defaults.area);
        let international = raw.starts_with('+') || raw.starts_with("00");
        let mut digits = digits_of(raw);
        if digits.is_empty() {
            return Err(MobileNumberError);
        }
        if raw.starts_with("00") {
            digits.replace_range(..2, "");
        }
        let given: String = raw
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '+')
            .collect();
        let number = if international && !digits.starts_with(BRAZIL) {
            if !(8..=15).contains(&digits.len()) || digits.starts_with('0') {
                return Err(MobileNumberError);
            }
            (format!("+{digits}"), None)
        } else if international || country == BRAZIL {
            brazilian(&digits, international, &area)?
        } else {
            let rest = digits
                .strip_prefix(country.as_str())
                .filter(|rest| rest.len() >= 7);
            let local = if let Some(rest) = rest {
                rest.to_owned()
            } else {
                let local = digits.trim_start_matches('0');
                if !area.is_empty() && local.len() <= 8 {
                    format!("{area}{local}")
                } else {
                    local.to_owned()
                }
            };
            let number = format!("+{country}{local}");
            if !(9..=16).contains(&number.len()) {
                return Err(MobileNumberError);
            }
            (number, None)
        };
        let (number, landline) = number;
        let kind = match landline {
            Some(()) => NumberKind::Landline,
            None if given == number => NumberKind::Complete,
            None => NumberKind::Corrected,
        };
        Ok((Self(number), kind))
    }

    /// The number as stored and dialled, `+5544998765432`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A Brazilian number: `+55`, a DDD, and 9 digits starting with 9 for a mobile or 8
/// starting with 2 to 5 for a landline (`Some(())`).
fn brazilian(
    digits: &str,
    international: bool,
    area: &str,
) -> Result<(String, Option<()>), MobileNumberError> {
    let with_country = (12..=13).contains(&digits.len())
        && digits.starts_with(BRAZIL)
        && digits.get(2..4).is_some_and(is_ddd);
    let skip = if international || with_country {
        2
    } else if digits.starts_with('0') && (13..=14).contains(&digits.len()) {
        // Trunk zero and carrier code.
        3
    } else {
        usize::from(digits.starts_with('0') && (11..=12).contains(&digits.len()))
    };
    let mut number = digits.get(skip..).unwrap_or_default().to_owned();
    if (8..=9).contains(&number.len()) {
        if !is_ddd(area) {
            return Err(MobileNumberError);
        }
        number.insert_str(0, area);
    }
    if !(10..=11).contains(&number.len()) {
        return Err(MobileNumberError);
    }
    let (ddd, local) = number.split_at(2);
    if !is_ddd(ddd) {
        return Err(MobileNumberError);
    }
    let first = local.chars().next().ok_or(MobileNumberError)?;
    let (local, landline) = match (local.len(), first) {
        (9, '9') => (local.to_owned(), None),
        (9, _) => return Err(MobileNumberError),
        // Mobile numbers have had nine digits since 2016.
        (_, '6'..='9') => (format!("9{local}"), None),
        (_, '2'..='5') => (local.to_owned(), Some(())),
        _ => return Err(MobileNumberError),
    };
    Ok((format!("+55{ddd}{local}"), landline))
}

impl TryFrom<String> for MobileNumber {
    type Error = MobileNumberError;

    /// Only the stored form: `+` and 8 to 15 digits, the first not zero.
    fn try_from(text: String) -> Result<Self, MobileNumberError> {
        let digits = text.strip_prefix('+').ok_or(MobileNumberError)?;
        let complete = (8..=15).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
            && !digits.starts_with('0');
        if complete {
            Ok(Self(text))
        } else {
            Err(MobileNumberError)
        }
    }
}

impl From<MobileNumber> for String {
    fn from(number: MobileNumber) -> Self {
        number.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(
        raw: &str,
        country: &str,
        area: &str,
    ) -> Result<(String, NumberKind), MobileNumberError> {
        let defaults = NumberDefaults {
            country: country.to_owned(),
            area: area.to_owned(),
        };
        MobileNumber::read(raw, &defaults).map(|(number, kind)| (number.0, kind))
    }

    #[expect(clippy::unnecessary_wraps, reason = "compared with what `read` gives")]
    fn ok(number: &str, kind: NumberKind) -> Result<(String, NumberKind), MobileNumberError> {
        Ok((number.to_owned(), kind))
    }

    #[test]
    fn brazilian_numbers_are_completed_as_koha_nexus_does() {
        use NumberKind::{Complete, Corrected, Landline};
        assert_eq!(
            read("+5544998765432", "55", ""),
            ok("+5544998765432", Complete)
        );
        assert_eq!(
            read("(44) 99876-5432", "55", ""),
            ok("+5544998765432", Corrected)
        );
        // The ninth digit, the area code, the trunk zero and the carrier code.
        assert_eq!(
            read("44 9876-5432", "55", ""),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("99876-5432", "55", "44"),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("044 99876-5432", "", ""),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("0 15 44 99876-5432", "55", ""),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("55 44 99876 5432", "55", ""),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("0055 44 99876 5432", "55", ""),
            ok("+5544998765432", Corrected)
        );
        assert_eq!(
            read("44 3524-1234", "55", ""),
            ok("+554435241234", Landline)
        );
        // No area code to add, an unknown DDD, a nine-digit landline.
        assert_eq!(read("99876-5432", "55", ""), Err(MobileNumberError));
        assert_eq!(read("20 99876-5432", "55", ""), Err(MobileNumberError));
        assert_eq!(read("44 39876-5432", "55", ""), Err(MobileNumberError));
        assert_eq!(read("sem número", "55", "44"), Err(MobileNumberError));
    }

    #[test]
    fn other_countries_keep_their_code() {
        assert_eq!(
            read("+351912345678", "55", ""),
            ok("+351912345678", NumberKind::Complete)
        );
        assert_eq!(read("+0351912345678", "55", ""), Err(MobileNumberError));
        assert_eq!(
            read("0912 345 678", "351", ""),
            ok("+351912345678", NumberKind::Corrected)
        );
        assert_eq!(
            read("351912345678", "351", ""),
            ok("+351912345678", NumberKind::Corrected)
        );
        assert_eq!(read("1234", "351", ""), Err(MobileNumberError));
    }

    #[test]
    fn only_the_stored_form_is_read_back() {
        assert!(MobileNumber::try_from("+5544998765432".to_owned()).is_ok());
        assert!(MobileNumber::try_from("5544998765432".to_owned()).is_err());
        assert!(MobileNumber::try_from("+0544998765432".to_owned()).is_err());
        assert!(MobileNumber::try_from("+55 44".to_owned()).is_err());
    }
}
