// SPDX-License-Identifier: GPL-3.0-or-later
//! When the library may state that a patron owes nothing
//! (docs/specs/circulation/discharge.md).

use serde::{Deserialize, Serialize};

use crate::catalog::Money;

/// The two kinds of statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DischargeKind {
    /// True for its day; the patron goes on using the library.
    OnDate,
    /// The patron leaves the library: Koha's only kind.
    Closing,
}

impl DischargeKind {
    /// The name in storage.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OnDate => "on_date",
            Self::Closing => "closing",
        }
    }

    /// The kind stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::OnDate, Self::Closing]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// How many random bytes make a code: 80 bits.
pub const CODE_BYTES: usize = 10;

/// How many characters a code has.
const CODE_CHARS: usize = 16;

/// The characters of a code, 5 bits each: the digits, and the letters without I, L and O,
/// which look like digits, and without U, which looks like V.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The code printed on a statement, which anyone may check (item 20). It is drawn at
/// random: it says nothing of the patron or of the order of the statements.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DischargeCode(String);

impl DischargeCode {
    /// The code of these random bytes.
    #[must_use]
    pub fn from_random(bytes: [u8; CODE_BYTES]) -> Self {
        let bits = bytes
            .iter()
            .fold(0_u128, |bits, byte| (bits << 8) | u128::from(*byte));
        let code = (0..CODE_CHARS)
            .rev()
            .filter_map(|place| {
                let five = usize::try_from((bits >> (place * 5)) & 31).ok()?;
                ALPHABET.get(five).map(|letter| char::from(*letter))
            })
            .collect();
        Self(code)
    }

    /// The code somebody typed or stored, whatever its spaces, hyphens and case; `None` when
    /// it cannot be one.
    #[must_use]
    pub fn parse(typed: &str) -> Option<Self> {
        let mut code = String::with_capacity(CODE_CHARS);
        for letter in typed.chars() {
            if letter == '-' || letter.is_whitespace() {
                continue;
            }
            let letter = match letter.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            if code.len() == CODE_CHARS || !ALPHABET.iter().any(|own| char::from(*own) == letter) {
                return None;
            }
            code.push(letter);
        }
        (code.len() == CODE_CHARS).then_some(Self(code))
    }

    /// The code as stored, with no hyphens.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DischargeCode {
    /// In groups of four, as printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (place, letter) in self.0.chars().enumerate() {
            if place > 0 && place % 4 == 0 {
                f.write_str("-")?;
            }
            write!(f, "{letter}")?;
        }
        Ok(())
    }
}

/// The initials that the public page shows in place of the name (item 23b): the first letter
/// of each word, without the ones written in small letters, such as "da", unless all are.
#[must_use]
pub fn initials(name: &str) -> String {
    let first = |word: &str| word.chars().find(|letter| letter.is_alphanumeric());
    let letters: Vec<char> = name.split_whitespace().filter_map(first).collect();
    let capitals = letters.iter().any(|letter| !letter.is_lowercase());
    letters
        .into_iter()
        .filter(|letter| !(capitals && letter.is_lowercase()))
        .map(|letter| format!("{}.", letter.to_uppercase()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the statement asks of the patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DischargeFacts {
    /// How many loans are in progress, consultations in the library included.
    pub loans: usize,
    /// What the outstanding debits add up to; unused credits are not taken from it.
    pub owed: Money,
}

/// What stops the statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DischargeObstacle {
    /// This many loans are in progress.
    Loans(usize),
    /// The patron owes this much.
    Debt(Money),
}

/// Everything that stops the statement, the loans first; empty when it may be issued.
///
/// Koha: `Koha::Patron::Discharge::can_be_discharged`.
#[must_use]
pub fn discharge_obstacles(facts: &DischargeFacts) -> Vec<DischargeObstacle> {
    let loans = (facts.loans > 0).then_some(DischargeObstacle::Loans(facts.loans));
    let debt = (facts.owed > Money(0)).then_some(DischargeObstacle::Debt(facts.owed));
    loans.into_iter().chain(debt).collect()
}

#[cfg(test)]
#[path = "discharge_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_sixteen_letters_in_groups_that_nobody_misreads() {
        let code = DischargeCode::from_random([0, 1, 2, 3, 4, 5, 6, 7, 8, 0xff]);
        assert_eq!(code.to_string(), "000G-40R4-0M30-E27Z");
        assert_eq!(
            DischargeCode::from_random([0xff; CODE_BYTES]).as_str(),
            "Z".repeat(16)
        );
        for typed in [
            "000G-40R4-0M30-E27Z",
            " ooog 40r4 om3o e27z ",
            "000G40R40M30E27Z",
        ] {
            assert_eq!(DischargeCode::parse(typed), Some(code.clone()), "{typed}");
        }
        for typed in [
            "",
            "000G-40R4-0M30-E27",
            "000G-40R4-0M30-E27ZZ",
            "000G-40R4-0M30-E27U",
        ] {
            assert_eq!(DischargeCode::parse(typed), None, "{typed}");
        }
    }

    #[test]
    fn the_initials_do_not_tell_the_name() {
        for (name, expected) in [
            ("Maria da Silva", "M. S."),
            ("Ana Lúcia Sá e Souza", "A. L. S. S."),
            ("josé de souza", "J. D. S."),
            ("  Élio  (Zé) d'Ávila ", "É. Z."),
            ("李 小龍", "李. 小."),
            ("", ""),
        ] {
            assert_eq!(initials(name), expected, "{name}");
        }
    }

    proptest::proptest! {
        #[test]
        fn different_bytes_give_different_codes(one: [u8; CODE_BYTES], other: [u8; CODE_BYTES]) {
            let (a, b) = (DischargeCode::from_random(one), DischargeCode::from_random(other));
            proptest::prop_assert_eq!(one == other, a == b);
            proptest::prop_assert_eq!(DischargeCode::parse(&a.to_string()), Some(a));
        }
    }
}
