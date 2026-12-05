// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron choosing a new password from a link sent by e-mail
//! (docs/specs/opac/patron-account.md, items 28 to 34).
//!
//! Koha: `opac/opac-password-recovery.pl` and `Koha::Patron::Password::Recovery`.

use std::fmt::Write as _;

use elzevir_domain::patron::{Cpf, PatronId};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::patron_account::PatronAccountError;
use crate::patrons::MAX_EMAIL;

/// How long a link works (Koha: `Koha::Patron::Password::Recovery`, 2 days for patrons).
pub const LINK_LIFE: SignedDuration = SignedDuration::from_hours(48);
/// How long after a request another one sends nothing (item 30).
pub const QUIET_AFTER_REQUEST: SignedDuration = SignedDuration::from_mins(15);
/// Longest key a link may carry; a real one is 64 hexadecimal characters (item 31).
pub const MAX_KEY_TEXT: usize = 64;

/// A write of password recovery. Neither keeps the key: only its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecoveryCommand {
    /// A new link for `patron`, in place of an earlier one (item 31).
    Start {
        /// The patron.
        patron: PatronId,
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
        /// When the patron asked.
        at: Timestamp,
    },
    /// The patron chose a new password with the key (item 32).
    Finish {
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
        /// The Argon2id hash of the new password.
        password_hash: String,
        /// When the patron sent it; a key past its time does nothing.
        at: Timestamp,
    },
    /// Takes back a link whose mail did not go (item 31).
    Withdraw {
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
    },
}

impl RecoveryCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Start { .. } => "patrons.start_password_recovery",
            Self::Finish { .. } => "patrons.recover_password",
            Self::Withdraw { .. } => "patrons.withdraw_password_recovery",
        }
    }
}

/// What a recovery write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutput {
    /// The link is kept.
    Started,
    /// The password changed for this patron, or `None` for a key that does not work.
    Finished(Option<PatronId>),
    /// The link is gone.
    Withdrawn,
}

/// What the patron typed to ask for a link (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryKey {
    /// A library card number.
    Card(String),
    /// An e-mail address, compared without case.
    Email(String),
}

impl RecoveryKey {
    /// An address when the text has `@`, else a card number; `None` when blank or too long.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_EMAIL {
            return None;
        }
        Some(if text.contains('@') {
            Self::Email(text.to_lowercase())
        } else {
            Self::Card(text.to_owned())
        })
    }

    /// The text the request limit counts (item 30).
    #[must_use]
    pub fn counted(&self) -> &str {
        match self {
            Self::Card(text) | Self::Email(text) => text,
        }
    }
}

/// A patron a request matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryTarget {
    /// The patron.
    pub id: PatronId,
    /// Library card number.
    pub cardnumber: String,
    /// The patron's e-mail address.
    pub email: Option<String>,
    /// When the patron's current link was asked for, if they have one.
    pub asked_at: Option<Timestamp>,
}

/// Where a link goes: the only patron the request matched, by their e-mail address, unless
/// they have none or asked less than [`QUIET_AFTER_REQUEST`] ago (item 30).
///
/// Koha: `opac-password-recovery.pl`, which also refuses an address several patrons share.
#[must_use]
pub fn recipient(targets: &[RecoveryTarget], now: Timestamp) -> Option<&RecoveryTarget> {
    let [target] = targets else {
        return None;
    };
    let email = target.email.as_deref().map(str::trim)?;
    if email.is_empty() {
        return None;
    }
    let quiet = target
        .asked_at
        .is_some_and(|asked| now.duration_since(asked) < QUIET_AFTER_REQUEST);
    (!quiet).then_some(target)
}

/// The patron a working key belongs to, with what the password rule compares (item 32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryLink {
    /// The patron.
    pub patron: PatronId,
    /// Library card number.
    pub cardnumber: String,
    /// The patron's CPF.
    pub cpf: Option<Cpf>,
}

/// SHA-256 of a key, in lowercase hexadecimal: what the server keeps (item 31).
#[must_use]
pub fn key_hash(key: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(key.as_bytes()) {
        // Writing to a String cannot fail, so the result carries nothing.
        write!(hex, "{byte:02x}").unwrap_or_default();
    }
    hex
}

/// The links as the OPAC reads and writes them.
pub trait PasswordRecoveries: Send + Sync {
    /// The patrons, not anonymized, with this card number or e-mail address.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn targets(&self, key: &RecoveryKey) -> Result<Vec<RecoveryTarget>, PatronAccountError>;

    /// The patron of the key whose hash is `key_hash`, if it still works at `now`.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn link(
        &self,
        key_hash: &str,
        now: Timestamp,
    ) -> Result<Option<RecoveryLink>, PatronAccountError>;

    /// Writes through the writer; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn apply(&self, command: RecoveryCommand) -> Result<RecoveryOutput, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(email: Option<&str>, asked_at: Option<Timestamp>) -> RecoveryTarget {
        RecoveryTarget {
            id: PatronId(1),
            cardnumber: "0042".to_owned(),
            email: email.map(str::to_owned),
            asked_at,
        }
    }

    #[test]
    fn a_link_goes_to_the_only_match_with_an_address_and_no_recent_request() {
        let now: Timestamp = "2026-12-05T12:00:00Z".parse().unwrap();
        let mail = Some("ana@example.org");
        assert!(recipient(&[target(mail, None)], now).is_some());
        assert!(recipient(&[], now).is_none());
        assert!(recipient(&[target(mail, None), target(mail, None)], now).is_none());
        assert!(recipient(&[target(None, None)], now).is_none());
        assert!(recipient(&[target(Some(" "), None)], now).is_none());
        let recent = now - SignedDuration::from_mins(14);
        assert!(recipient(&[target(mail, Some(recent))], now).is_none());
        let older = now - QUIET_AFTER_REQUEST;
        assert!(recipient(&[target(mail, Some(older))], now).is_some());
    }

    #[test]
    fn the_text_is_a_card_or_an_address_and_the_key_is_hashed() {
        assert_eq!(
            RecoveryKey::parse(" Ana@Example.org "),
            Some(RecoveryKey::Email("ana@example.org".to_owned()))
        );
        assert_eq!(
            RecoveryKey::parse("0042"),
            Some(RecoveryKey::Card("0042".to_owned()))
        );
        assert_eq!(RecoveryKey::parse("  "), None);
        assert_eq!(RecoveryKey::parse(&"x".repeat(MAX_EMAIL + 1)), None);
        assert_eq!(
            key_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
