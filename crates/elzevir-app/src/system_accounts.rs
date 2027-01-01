// SPDX-License-Identifier: GPL-3.0-or-later
//! The accounts of other systems of the institution, their keys, and the record of what they
//! called (docs/specs/operations/staff-api.md, sections 1, 2 and 5).

use std::collections::BTreeSet;
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use base64::Engine as _;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::ToSpan as _;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::staff::{Permission, StaffId};
use crate::staff_profiles::{ProfileId, ProfileRefusal, Reach};

/// The keys an account has in force at once: one is changed for another without stopping the
/// other system (item 6).
pub const MOST_KEYS: usize = 2;
/// How many days before a key ends the library is warned (item 6).
pub const KEY_WARNING_DAYS: i32 = 30;
/// The longest text of what an account is for and of who answers for it, in characters.
pub const MAX_WORDS: usize = 200;
/// The most addresses an account is limited to (item 9).
pub const MAX_NETWORKS: usize = 20;
/// The last calls the page of an account shows at once (item 29).
pub const CALLS_PER_PAGE: usize = 50;

/// Internal identifier of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SystemKeyId(pub i64);

/// Text a person wrote about an account: trimmed, 1 to [`MAX_WORDS`] characters, in one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Words(String);

/// Text that is missing or too long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the text has 1 to {MAX_WORDS} characters in one line")]
pub struct InvalidWords;

impl Words {
    /// Checks and trims `text`.
    ///
    /// # Errors
    /// [`InvalidWords`] when it is empty, too long, or has control characters.
    pub fn new(text: &str) -> Result<Self, InvalidWords> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_WORDS || text.chars().any(char::is_control)
        {
            return Err(InvalidWords);
        }
        Ok(Self(text.to_owned()))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Words {
    type Error = InvalidWords;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(&text)
    }
}

impl From<Words> for String {
    fn from(words: Words) -> Self {
        words.0
    }
}

/// Addresses that share their first bits, or one address alone (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Network {
    first: IpAddr,
    bits: u8,
}

/// What does not read as a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not an address or a network")]
pub struct InvalidNetwork;

/// An address as a number, and how many bits it has. One of version 4 written as one of
/// version 6 is read as it is.
fn number(address: IpAddr) -> (u128, u8) {
    match address.to_canonical() {
        IpAddr::V4(address) => (u128::from(address.to_bits()), 32),
        IpAddr::V6(address) => (address.to_bits(), 128),
    }
}

/// `number`, of `width` bits, without the ones past the first `bits`.
fn masked(number: u128, bits: u8, width: u8) -> u128 {
    let past = u32::from(width.saturating_sub(bits));
    number
        .checked_shr(past)
        .and_then(|kept| kept.checked_shl(past))
        .unwrap_or(0)
}

impl Network {
    /// Whether `address` is one of these.
    #[must_use]
    pub fn has(&self, address: IpAddr) -> bool {
        let (first, width) = number(self.first);
        let (other, other_width) = number(address);
        width == other_width && masked(first, self.bits, width) == masked(other, self.bits, width)
    }
}

impl FromStr for Network {
    type Err = InvalidNetwork;

    /// Reads `192.0.2.7`, `192.0.2.0/24`, `2001:db8::/32`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (address, bits) = match text.trim().split_once('/') {
            Some((address, bits)) => (address, Some(bits)),
            None => (text.trim(), None),
        };
        let first: IpAddr = address.parse().map_err(|_| InvalidNetwork)?;
        let first = first.to_canonical();
        let (value, width) = number(first);
        let bits = match bits {
            Some(bits) => bits.parse().map_err(|_| InvalidNetwork)?,
            None => width,
        };
        // Bits past the network say that the person meant one address, or another network;
        // none at all would be every address, which is the empty list.
        if bits == 0 || bits > width || masked(value, bits, width) != value {
            return Err(InvalidNetwork);
        }
        Ok(Self { first, bits })
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bits == number(self.first).1 {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}/{}", self.first, self.bits)
        }
    }
}

impl TryFrom<String> for Network {
    type Error = InvalidNetwork;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Network> for String {
    fn from(network: Network) -> Self {
        network.to_string()
    }
}

/// What a person writes about an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    /// What the other system does with it.
    pub purpose: Words,
    /// Who answers for it at the institution.
    pub responsible: Words,
    /// Where it may call from; from anywhere when empty (item 9).
    pub networks: Vec<Network>,
}

/// Whether `origin` may use an account limited to `networks`. An address the listener does
/// not know is none of them.
#[must_use]
pub fn may_call_from(networks: &[Network], origin: Option<IpAddr>) -> bool {
    networks.is_empty()
        || origin.is_some_and(|origin| networks.iter().any(|network| network.has(origin)))
}

/// How long a new key is valid (item 6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeyLife {
    /// 90 days.
    Days90,
    /// One year, where the page starts.
    #[default]
    Year,
    /// Two years.
    TwoYears,
}

impl KeyLife {
    /// Every one, in order.
    pub const ALL: [Self; 3] = [Self::Days90, Self::Year, Self::TwoYears];

    /// Its stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Days90 => "90-days",
            Self::Year => "1-year",
            Self::TwoYears => "2-years",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|life| life.as_str() == name)
    }

    /// The first day a key made on `today` no longer opens.
    #[must_use]
    pub fn until(self, today: Date) -> Date {
        today.saturating_add(match self {
            Self::Days90 => 90.days(),
            Self::Year => 1.year(),
            Self::TwoYears => 2.years(),
        })
    }
}

/// A key that was just made, as it is kept: never with its secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewKey {
    /// What the other system names itself with.
    pub identifier: String,
    /// SHA-256 of the secret, in hexadecimal; never in the audit log.
    #[serde(skip_serializing, default)]
    pub secret_hash: String,
    /// The day it was made.
    pub made_on: Date,
    /// The first day it no longer opens.
    pub until: Date,
}

/// The identifier and the secret inside `Authorization: Basic` (RFC 6749, section 2.3.1).
#[must_use]
pub fn from_basic(header: &str) -> Option<(String, String)> {
    let (scheme, coded) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(coded.trim())
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (identifier, secret) = text.split_once(':')?;
    Some((identifier.to_owned(), secret.to_owned()))
}

/// A change to the accounts of other systems. Their profile, their reach, and whether they are
/// enabled change as those of any account ([`crate::staff_profiles::ProfileCommand`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemAccountCommand {
    /// Creates one.
    Open {
        /// Its name, which the History shows; see [`crate::staff::valid_login`].
        login: String,
        /// What a person writes about it.
        described: Described,
        /// The profile it follows.
        profile: ProfileId,
        /// Where its permissions hold, always chosen (item 3).
        reach: Reach,
    },
    /// Changes what is written about it and where it may call from.
    Describe {
        /// The account.
        staff: StaffId,
        /// The version the change was made over.
        row_version: i64,
        /// What a person writes about it.
        described: Described,
    },
    /// Gives it a key.
    AddKey {
        /// The account.
        staff: StaffId,
        /// The key.
        key: NewKey,
    },
    /// Ends a key, which opens nothing from the next call on.
    EndKey {
        /// The account.
        staff: StaffId,
        /// The identifier of the key.
        identifier: String,
    },
}

impl SystemAccountCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "staff_api.open_account",
            Self::Describe { .. } => "staff_api.describe_account",
            Self::AddKey { .. } => "staff_api.add_key",
            Self::EndKey { .. } => "staff_api.end_key",
        }
    }

    /// The identifier of the key it is about, for the line of the History.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::AddKey { key, .. } => Some(&key.identifier),
            Self::EndKey { identifier, .. } => Some(identifier),
            Self::Open { .. } | Self::Describe { .. } => None,
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SystemAccountRefusal {
    /// One that any account may meet.
    #[error(transparent)]
    Account(#[from] ProfileRefusal),
    /// The account is not one of another system, or is not there.
    #[error("unknown account of another system")]
    UnknownAccount,
    /// Somebody else changed it meanwhile.
    #[error("the account was changed meanwhile")]
    Changed,
    /// It has as many keys as it may (item 6).
    #[error("the account already has {MOST_KEYS} keys")]
    ManyKeys,
    /// The key is not there, or has ended.
    #[error("unknown key")]
    UnknownKey,
}

/// A key, as the page of the account shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemKey {
    /// Internal id.
    pub id: SystemKeyId,
    /// What the other system names itself with.
    pub identifier: String,
    /// The day it was made.
    pub made_on: Date,
    /// The first day it no longer opens.
    pub until: Date,
    /// When it was last used.
    pub last_used: Option<Timestamp>,
}

impl SystemKey {
    /// Whether it ends within [`KEY_WARNING_DAYS`].
    #[must_use]
    pub fn ends_soon(&self, today: Date) -> bool {
        self.until <= today.saturating_add(KEY_WARNING_DAYS.days())
    }
}

/// An account of another system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemAccount {
    /// Internal id.
    pub id: StaffId,
    /// Its name.
    pub login: String,
    /// What a person wrote about it.
    pub described: Described,
    /// The version of that.
    pub row_version: i64,
    /// The profile it follows, and its name.
    pub profile: Option<(ProfileId, String)>,
    /// What it may do.
    pub permissions: BTreeSet<Permission>,
    /// Where its permissions hold.
    pub reach: Reach,
    /// Whether it may call.
    pub active: bool,
    /// Its keys in force, the newest first.
    pub keys: Vec<SystemKey>,
}

/// Whoever holds a key that was named, to check the secret and the address.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyHolder {
    /// The account.
    pub staff: StaffId,
    /// The key.
    pub key: SystemKeyId,
    /// SHA-256 of its secret, in hexadecimal.
    pub secret_hash: String,
}

/// Who makes a call, read again at each one: a permission taken away is gone from the next
/// call on (staff-api.md, section 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The account.
    pub staff: StaffId,
    /// Its name.
    pub login: String,
    /// The key its token came from.
    pub key: SystemKeyId,
    /// What it may do.
    pub permissions: BTreeSet<Permission>,
    /// Where its permissions hold.
    pub reach: Reach,
    /// Where it may call from.
    pub networks: Vec<Network>,
}

/// One call, as the record keeps it (item 26): never a body, a name, or a number of a
/// document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    /// When it arrived.
    pub at: Timestamp,
    /// The account and its key; `None` when nothing said whose it was.
    pub caller: Option<(StaffId, SystemKeyId)>,
    /// The address of the connection, when the listener knows it.
    pub origin: Option<IpAddr>,
    /// The method.
    pub method: String,
    /// The address as the contract writes it.
    pub path: String,
    /// The status of the answer.
    pub status: u16,
    /// How long the answer took, in milliseconds.
    pub took_ms: u32,
    /// The patrons it opened.
    pub patrons: Vec<PatronId>,
    /// How many calls before it were answered `busy`, which are counted and not kept one by
    /// one.
    pub busy_before: u32,
}

/// The calls of an account, the latest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calls {
    /// This page of them.
    pub lines: Vec<CallLine>,
    /// How many there are.
    pub total: u64,
}

/// One call on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLine {
    /// The call.
    pub call: Call,
    /// The identifier of its key, also after it ended.
    pub key: Option<String>,
}

/// The accounts of other systems failed or refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SystemAccountError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] SystemAccountRefusal),
    /// The writer is busy; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("accounts of other systems unavailable: {0}")]
    Unavailable(String),
}

/// Port: the accounts of other systems.
pub trait SystemAccounts: Send + Sync {
    /// Every one, by name, with the keys in force on `today`.
    ///
    /// # Errors
    /// [`SystemAccountError::Unavailable`] when storage fails.
    fn accounts(&self, today: Date) -> Result<Vec<SystemAccount>, SystemAccountError>;

    /// Who has the key `identifier`, when it is in force on `today` and its account may call.
    ///
    /// # Errors
    /// [`SystemAccountError::Unavailable`] when storage fails.
    fn holder(
        &self,
        identifier: &str,
        today: Date,
    ) -> Result<Option<KeyHolder>, SystemAccountError>;

    /// The account as it is now, when `key` is in force on `today` and the account may call.
    ///
    /// # Errors
    /// [`SystemAccountError::Unavailable`] when storage fails.
    fn caller(
        &self,
        staff: StaffId,
        key: SystemKeyId,
        today: Date,
    ) -> Result<Option<Caller>, SystemAccountError>;

    /// Applies `command` as `actor`, waiting for the writer. The answer names the account.
    ///
    /// # Errors
    /// [`SystemAccountError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: StaffId,
        command: SystemAccountCommand,
    ) -> Result<StaffId, SystemAccountError>;

    /// Keeps one call, waiting for the writer: an answer leaves only after it is on record.
    ///
    /// # Errors
    /// [`SystemAccountError`] when it could not be kept.
    fn record(&self, call: Call) -> Result<(), SystemAccountError>;

    /// The calls of `staff`, [`CALLS_PER_PAGE`] from the page `page`, counted from one; only
    /// the refused ones when `refused`.
    ///
    /// # Errors
    /// [`SystemAccountError::Unavailable`] when storage fails.
    fn calls(
        &self,
        staff: StaffId,
        refused: bool,
        page: usize,
    ) -> Result<Calls, SystemAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(text: &str) -> Network {
        text.parse().unwrap()
    }

    #[test]
    fn a_network_has_the_addresses_that_share_its_first_bits() {
        let campus = network("192.0.2.0/24");
        assert!(campus.has("192.0.2.200".parse().unwrap()));
        assert!(campus.has("::ffff:192.0.2.200".parse().unwrap()));
        assert!(!campus.has("192.0.3.1".parse().unwrap()));
        assert!(!campus.has("2001:db8::1".parse().unwrap()));
        assert_eq!(campus.to_string(), "192.0.2.0/24");

        let one = network(" 192.0.2.7 ");
        assert!(one.has("192.0.2.7".parse().unwrap()));
        assert!(!one.has("192.0.2.8".parse().unwrap()));
        assert_eq!(one.to_string(), "192.0.2.7");

        let six = network("2001:db8::/32");
        assert!(six.has("2001:db8:5::1".parse().unwrap()));
        assert!(!six.has("2001:db9::1".parse().unwrap()));
        assert_eq!(network("::1").to_string(), "::1");
    }

    #[test]
    fn what_is_not_one_network_is_refused() {
        for text in [
            "",
            "here",
            "192.0.2",
            "192.0.2.7/24",
            "192.0.2.0/33",
            "0.0.0.0/0",
            "2001:db8::/129",
        ] {
            assert_eq!(text.parse::<Network>(), Err(InvalidNetwork), "{text}");
        }
    }

    #[test]
    fn an_account_with_a_list_is_not_called_from_an_address_nobody_knows() {
        let list = [network("192.0.2.0/24")];
        assert!(may_call_from(&[], None));
        assert!(may_call_from(&list, "192.0.2.1".parse().ok()));
        assert!(!may_call_from(&list, "198.51.100.1".parse().ok()));
        assert!(!may_call_from(&list, None));
    }

    #[test]
    fn a_key_warns_in_its_last_thirty_days() {
        let made_on = jiff::civil::date(2026, 1, 31);
        assert_eq!(
            KeyLife::Days90.until(made_on),
            jiff::civil::date(2026, 5, 1)
        );
        let until = KeyLife::Year.until(made_on);
        assert_eq!(until, jiff::civil::date(2027, 1, 31));
        let key = SystemKey {
            id: SystemKeyId(1),
            identifier: "k".to_owned(),
            made_on,
            until,
            last_used: None,
        };
        assert!(!key.ends_soon(jiff::civil::date(2026, 12, 31)));
        assert!(key.ends_soon(jiff::civil::date(2027, 1, 1)));
    }

    #[test]
    fn a_key_is_read_from_the_header_of_the_standard() {
        let read = from_basic("Basic ZWx6LTE6c2VjcmV0OngK");
        assert_eq!(read, Some(("elz-1".to_owned(), "secret:x\n".to_owned())));
        assert_eq!(
            from_basic("basic ZWx6LTE6"),
            Some(("elz-1".to_owned(), String::new()))
        );
        for wrong in ["Basic", "Basic ?", "Basic ZWx6", "Bearer ZWx6LTE6c2VjcmV0"] {
            assert_eq!(from_basic(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_secret_never_reaches_the_audit_log() {
        let command = SystemAccountCommand::AddKey {
            staff: StaffId(3),
            key: NewKey {
                identifier: "elz-1".to_owned(),
                secret_hash: "digest".to_owned(),
                made_on: jiff::civil::date(2026, 1, 1),
                until: jiff::civil::date(2027, 1, 1),
            },
        };
        assert!(!serde_json::to_string(&command).unwrap().contains("digest"));
    }
}
