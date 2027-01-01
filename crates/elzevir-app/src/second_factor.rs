// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of the staff accounts: a code that an app of the phone makes
//! (docs/specs/operations/second-factor.md).

use std::fmt;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::staff::{Permission, StaffId};

/// How many recovery codes an account gets at once (item 7).
pub const RECOVERY_CODES: usize = 10;
/// With this many left or fewer, the person is told to make new ones (item 15).
pub const FEW_RECOVERY_CODES: u32 = 2;
/// How long a key that was drawn waits for its first code, and a sign-in for its code
/// (items 6 and 9).
pub const WAITS_FOR_CODE: SignedDuration = SignedDuration::from_mins(10);
/// How long each code of the app is shown, in seconds (item 5).
pub const STEP_SECONDS: i64 = 30;
/// The digits of a code of the app (item 5).
pub const CODE_DIGITS: usize = 6;
/// The bytes of a key, which are those of the digest it is used with (RFC 4226, section 4).
pub const KEY_BYTES: usize = 20;

/// The letters of the standard's Base32 (RFC 4648, section 6).
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The key shared with the app of one person. It never shows itself in debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct CodeKey(Zeroizing<[u8; KEY_BYTES]>);

impl CodeKey {
    /// The key of these bytes, which come from chance.
    #[must_use]
    pub fn new(bytes: [u8; KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Its bytes, to make a code or to be sealed.
    #[must_use]
    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    /// The key in letters and digits, as the apps take it.
    #[must_use]
    pub fn in_letters(&self) -> Zeroizing<String> {
        Zeroizing::new(in_letters(self.0.as_slice()))
    }

    /// The address inside the square that the phone reads, for `login` at `library`.
    #[must_use]
    pub fn address(&self, library: &str, login: &str) -> Zeroizing<String> {
        // A colon parts the two names in the label.
        let library = percent_encoded(&library.replace(':', " "));
        let login = percent_encoded(&login.replace(':', " "));
        Zeroizing::new(format!(
            "otpauth://totp/{library}:{login}?secret={}&issuer={library}",
            self.in_letters().as_str()
        ))
    }
}

impl fmt::Debug for CodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CodeKey(redacted)")
    }
}

/// `bytes` in the letters of Base32, without padding.
fn in_letters(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(5) * 8);
    for chunk in bytes.chunks(5) {
        let mut group = [0_u8; 8];
        for (place, byte) in group.iter_mut().skip(3).zip(chunk) {
            *place = *byte;
        }
        let value = u64::from_be_bytes(group);
        let letters = (chunk.len() * 8).div_ceil(5);
        for letter in 0..letters {
            let index = (value >> (35 - 5 * letter)) & 0b1_1111;
            let letter = usize::try_from(index)
                .ok()
                .and_then(|index| LETTERS.get(index));
            text.extend(letter.map(|letter| char::from(*letter)));
        }
    }
    text
}

/// `text` as part of an address: only what RFC 3986 never asks to escape stays as it is.
fn percent_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// A key as the database has it: closed with the key of the installation, for one account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SealedKey(String);

impl SealedKey {
    /// What the seal, or the database, wrote.
    #[must_use]
    pub const fn new(text: String) -> Self {
        Self(text)
    }

    /// The text to keep, or to open.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SealedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedKey(..)")
    }
}

/// A recovery code, shown once (item 7).
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryCode(Zeroizing<String>);

impl RecoveryCode {
    /// The letters of a recovery code: 80 bits, which nobody tries out.
    const LETTERS: usize = 16;

    /// The code of these bytes, which come from chance.
    #[must_use]
    pub fn new(bytes: [u8; 10]) -> Self {
        Self(Zeroizing::new(in_letters(&bytes)))
    }

    /// The code in `typed`, in capitals or not, with or without its hyphens and spaces;
    /// `None` when it cannot be one.
    #[must_use]
    pub fn typed(typed: &str) -> Option<Self> {
        let mut code = Zeroizing::new(String::with_capacity(Self::LETTERS));
        for letter in typed.chars() {
            match letter.to_ascii_uppercase() {
                ' ' | '-' => {}
                letter @ ('A'..='Z' | '2'..='7') if code.len() < Self::LETTERS => code.push(letter),
                _ => return None,
            }
        }
        (code.len() == Self::LETTERS).then_some(Self(code))
    }

    /// The code in four groups, as it is shown.
    #[must_use]
    pub fn shown(&self) -> String {
        let letters: Vec<char> = self.0.chars().collect();
        let groups: Vec<String> = letters
            .chunks(4)
            .map(|four| four.iter().collect())
            .collect();
        groups.join("-")
    }

    /// Its digest, which the database keeps. The code is random and long, so it needs no salt.
    #[must_use]
    pub fn digest(&self) -> RecoveryDigest {
        RecoveryDigest(format!("{:x}", Sha256::digest(self.0.as_bytes())))
    }
}

impl fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryCode(redacted)")
    }
}

/// The digest of a recovery code.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecoveryDigest(String);

impl RecoveryDigest {
    /// The digest as it is stored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RecoveryDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryDigest(..)")
    }
}

/// The half minute a code is of, counted from 1970 (RFC 6238, section 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Step(pub i64);

impl Step {
    /// The one of `now`.
    #[must_use]
    pub fn at(now: Timestamp) -> Self {
        Self(now.as_second().div_euclid(STEP_SECONDS))
    }

    /// The ones whose codes count at `now`: its own, and the ones beside it (item 10).
    #[must_use]
    pub fn that_count(now: Timestamp) -> [Self; 3] {
        let Self(own) = Self::at(now);
        [Self(own), Self(own - 1), Self(own + 1)]
    }
}

/// The digits in `typed`, when it can be a code of the app. The apps show it with a space.
#[must_use]
pub fn code_typed(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
    (digits.len() == CODE_DIGITS && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// A change of the second factor of an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecondFactorCommand {
    /// Turns it on for the account that sends it, or changes the phone (items 6 and 8).
    TurnOn {
        /// The account.
        staff: StaffId,
        /// The key, closed.
        key: SealedKey,
        /// The digests of its recovery codes, which end any it had.
        codes: Vec<RecoveryDigest>,
        /// When.
        at: Timestamp,
    },
    /// Gives new recovery codes to the account that sends it.
    NewCodes {
        /// The account.
        staff: StaffId,
        /// Their digests.
        codes: Vec<RecoveryDigest>,
    },
    /// Uses a recovery code of the account that sends it (item 15).
    Recover {
        /// The account.
        staff: StaffId,
        /// The digest of what was typed.
        code: RecoveryDigest,
    },
    /// Turns it off for the account that sends it.
    TurnOff(StaffId),
    /// Takes it away from another account, or from any on the server (items 16 and 17).
    Remove(StaffId),
}

impl SecondFactorCommand {
    /// Stable name, in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::TurnOn { .. } => "staff.second_factor_on",
            Self::NewCodes { .. } => "staff.second_factor_codes",
            Self::Recover { .. } => "staff.second_factor_recovered",
            Self::TurnOff(_) => "staff.second_factor_off",
            Self::Remove(_) => "staff.second_factor_removed",
        }
    }

    /// The account it is about.
    #[must_use]
    pub const fn staff(&self) -> StaffId {
        match self {
            Self::TurnOn { staff, .. }
            | Self::NewCodes { staff, .. }
            | Self::Recover { staff, .. }
            | Self::TurnOff(staff)
            | Self::Remove(staff) => *staff,
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum SecondFactorRefusal {
    /// The account is gone, or is disabled.
    #[error("the account is gone or disabled")]
    NoAccount,
    /// The account has none.
    #[error("the account has no second factor")]
    NotOn,
    /// The library uses none (item 1).
    #[error("the library uses no second factor")]
    NotUsed,
    /// It is required of the account (item 8).
    #[error("the second factor is required of the account")]
    Required,
    /// The recovery code is not one of the account, or was used.
    #[error("the recovery code does not count")]
    CodeEnded,
    /// The account has the system permission, and who changes it does not.
    #[error("only an account with the system permission changes one that has it")]
    SystemProtected,
    /// Who changes it works at some branches only, and the account reaches others
    /// (staff-profiles.md, item 48b).
    #[error("the account reaches branches where who changes it does not work")]
    BeyondReach,
    /// The same, and the account has this permission, which who changes it lacks.
    #[error("the account has the permission {0:?}, and who changes it does not")]
    BeyondOwn(Permission),
    /// An account takes its own away with a code, on its own page (item 16).
    #[error("an account turns off its own on its own page")]
    Own,
}

impl SecondFactorRefusal {
    /// The Fluent key of its words.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NoAccount => "second-factor-no-account",
            Self::NotOn => "second-factor-not-on",
            Self::NotUsed => "second-factor-not-used",
            Self::Required => "second-factor-is-required",
            Self::CodeEnded => "second-factor-wrong",
            Self::SystemProtected => "staff-system-protected",
            Self::BeyondReach => "staff-beyond-reach",
            Self::BeyondOwn(_) => "staff-beyond-own",
            Self::Own => "second-factor-own",
        }
    }
}

/// Why the second factors could not be read or changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SecondFactorError {
    /// A refusal to explain.
    #[error(transparent)]
    Refused(#[from] SecondFactorRefusal),
    /// The account may not.
    #[error("the account may not change it")]
    Denied,
    /// The database did not answer.
    #[error("the second factors are unavailable")]
    Unavailable,
}

/// What the library asks of an account that proved who it is (items 1, 2 and 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Nothing more.
    Nothing,
    /// A code, of who turned it on.
    OfWhoTurnedItOn,
    /// A code of everybody, and who has none turns it on before entering.
    Always,
}

/// The second factor of an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondFactor {
    /// The key, closed.
    pub key: SealedKey,
    /// Since when.
    pub since: Timestamp,
    /// How many recovery codes were not used yet.
    pub codes_left: u32,
}

/// What an account has, and what is asked of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// What the library asks.
    pub asked: Asked,
    /// The same, of who came by the institution's sign-in.
    pub asked_after_institution: Asked,
    /// What the account has, turned on.
    pub on: Option<SecondFactor>,
}

/// Port: the second factors of the staff accounts.
pub trait SecondFactors: Send + Sync {
    /// Where `staff` stands.
    ///
    /// # Errors
    ///
    /// [`SecondFactorError::Unavailable`].
    fn standing(&self, staff: StaffId) -> Result<Standing, SecondFactorError>;

    /// Runs `command` for `by`, or for the system.
    ///
    /// # Errors
    ///
    /// See [`SecondFactorError`].
    fn change_second_factor(
        &self,
        by: Option<StaffId>,
        command: SecondFactorCommand,
    ) -> Result<(), SecondFactorError>;
}

/// Chance, or the key of the installation, is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the key of the installation is unavailable")]
pub struct KeysUnavailable;

/// Port: what makes the keys, closes them, and says which code is of now.
pub trait CodeKeys: Send + Sync {
    /// A new key.
    ///
    /// # Errors
    ///
    /// [`KeysUnavailable`].
    fn draw(&self) -> Result<CodeKey, KeysUnavailable>;

    /// [`RECOVERY_CODES`] new recovery codes.
    ///
    /// # Errors
    ///
    /// [`KeysUnavailable`].
    fn draw_recovery(&self) -> Result<Vec<RecoveryCode>, KeysUnavailable>;

    /// Closes `key` for `staff` alone, with the key of the installation, which is made when
    /// there is none.
    ///
    /// # Errors
    ///
    /// [`KeysUnavailable`].
    fn seal(&self, staff: StaffId, key: &CodeKey) -> Result<SealedKey, KeysUnavailable>;

    /// Opens what was closed for `staff`.
    ///
    /// # Errors
    ///
    /// [`KeysUnavailable`], also when it was closed with another key (item 20).
    fn open(&self, staff: StaffId, sealed: &SealedKey) -> Result<CodeKey, KeysUnavailable>;

    /// The half minute whose code is `typed`, among those that count at `now`.
    fn step_of(&self, key: &CodeKey, typed: &str, now: Timestamp) -> Option<Step>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_those_of_the_standard() {
        // RFC 4648, section 10, without the padding.
        for (bytes, text) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(in_letters(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn the_address_names_the_library_and_the_login() {
        let key = CodeKey::new(*b"12345678901234567890");
        assert_eq!(
            key.address("Biblioteca: São João", "ana").as_str(),
            "otpauth://totp/Biblioteca%20%20S%C3%A3o%20Jo%C3%A3o:ana\
             ?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ\
             &issuer=Biblioteca%20%20S%C3%A3o%20Jo%C3%A3o"
        );
        assert_eq!(format!("{key:?}"), "CodeKey(redacted)");
    }

    #[test]
    fn a_recovery_code_is_read_as_people_write_it() {
        let code = RecoveryCode::new([0, 1, 2, 3, 4, 5, 6, 7, 8, 255]);
        let shown = code.shown();
        assert_eq!(shown.len(), 19);
        assert_eq!(shown.matches('-').count(), 3);
        for typed in [
            shown.clone(),
            shown.to_lowercase(),
            shown.replace('-', ""),
            format!(" {} ", shown.replace('-', " ")),
        ] {
            let typed = RecoveryCode::typed(&typed).unwrap();
            assert_eq!(typed.digest().as_str(), code.digest().as_str());
        }
        for wrong in ["", "123456", &format!("{shown}A"), &shown.replace('-', ".")] {
            assert!(RecoveryCode::typed(wrong).is_none(), "{wrong}");
        }
        assert!(!format!("{code:?} {:?}", code.digest()).contains(shown.get(..4).unwrap()));
    }

    #[test]
    fn a_code_of_the_app_has_six_digits_with_or_without_the_space() {
        assert_eq!(code_typed(" 123 456").as_deref(), Some("123456"));
        for wrong in ["12345", "1234567", "12345a", "١٢٣٤٥٦", ""] {
            assert_eq!(code_typed(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_codes_that_count_are_of_now_and_of_the_two_beside_it() {
        let now = Timestamp::from_second(59).unwrap();
        assert_eq!(Step::that_count(now), [Step(1), Step(0), Step(2)]);
    }
}
