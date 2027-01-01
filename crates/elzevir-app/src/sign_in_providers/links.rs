// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of a provider is which staff account
//! (docs/specs/operations/institutional-login.md, section 4).

use std::fmt;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{ProviderError, ProviderId};
use crate::staff::{Permission, StaffAccount, StaffId};

/// How long an invitation is valid (item 18).
pub const INVITATION_LASTS: SignedDuration = SignedDuration::from_hours(7 * 24);
/// The longest a session opened by a provider lasts, used or not (item 22).
pub const SESSION_AT_MOST: std::time::Duration = std::time::Duration::from_hours(12);

/// The digest of an invitation's secret. The secret is in the address given to the person,
/// and nowhere else.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InvitationDigest(String);

impl InvitationDigest {
    /// The digest of `secret`, which is random and long, so it needs no salt.
    #[must_use]
    pub fn of(secret: &str) -> Self {
        let digest = Sha256::digest(secret.as_bytes());
        Self(format!("{digest:x}"))
    }

    /// The digest as it is stored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for InvitationDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InvitationDigest(..)")
    }
}

/// A provider as a link names it. The name goes to the History, which outlives the provider;
/// a provider renamed meanwhile is refused as changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedProvider {
    /// Its number.
    pub id: ProviderId,
    /// Its name.
    pub name: String,
}

/// What lets a person link an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkedBy {
    /// They were signed in to it, and typed its password (item 17).
    Themselves,
    /// They had this invitation, which ends with the link (item 18).
    Invitation(InvitationDigest),
}

/// A change of the links of the staff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkCommand {
    /// Makes an invitation for an account, in place of any it had.
    Invite {
        /// The account.
        staff: StaffId,
        /// What the address given to the person will match.
        digest: InvitationDigest,
        /// Until when.
        until: Timestamp,
    },
    /// Takes the invitation of an account back.
    TakeBack(StaffId),
    /// Links the account that sends it.
    Link {
        /// The account.
        staff: StaffId,
        /// The provider.
        provider: NamedProvider,
        /// The number of the person there.
        subject: String,
        /// What lets them.
        by: LinkedBy,
        /// When.
        at: Timestamp,
    },
    /// Undoes the link of any account.
    Unlink {
        /// The account.
        staff: StaffId,
        /// The provider.
        provider: NamedProvider,
    },
    /// Undoes a link of the account that sends it.
    UnlinkOwn {
        /// The account.
        staff: StaffId,
        /// The provider.
        provider: NamedProvider,
    },
}

impl LinkCommand {
    /// Stable name, in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Invite { .. } => "staff.invite_to_link",
            Self::TakeBack(_) => "staff.take_invitation_back",
            Self::Link { .. } => "staff.link_sign_in",
            Self::Unlink { .. } | Self::UnlinkOwn { .. } => "staff.unlink_sign_in",
        }
    }

    /// The account it is about.
    #[must_use]
    pub const fn staff(&self) -> StaffId {
        match self {
            Self::Invite { staff, .. }
            | Self::TakeBack(staff)
            | Self::Link { staff, .. }
            | Self::Unlink { staff, .. }
            | Self::UnlinkOwn { staff, .. } => *staff,
        }
    }

    /// The provider it is about, when it is about one.
    #[must_use]
    pub const fn provider(&self) -> Option<&NamedProvider> {
        match self {
            Self::Link { provider, .. }
            | Self::Unlink { provider, .. }
            | Self::UnlinkOwn { provider, .. } => Some(provider),
            Self::Invite { .. } | Self::TakeBack(_) => None,
        }
    }
}

/// Why a change of the links was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum LinkRefusal {
    /// The account is gone, or is disabled.
    #[error("the account is gone or disabled")]
    NoAccount,
    /// The provider is gone, was renamed, or does not sign the staff in.
    #[error("the provider changed")]
    ProviderChanged,
    /// The invitation was used, taken back, replaced, or is past its time.
    #[error("the invitation is not valid")]
    InvitationEnded,
    /// The person is linked to another account.
    #[error("the person is linked to another account")]
    PersonTaken,
    /// The account has another person at this provider.
    #[error("the account is linked to another person")]
    AccountTaken,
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
    /// It is the only way the account enters by, so it is undone by whoever keeps the accounts
    /// (item 35).
    #[error("the account enters by nothing else")]
    OnlyWay,
}

impl LinkRefusal {
    /// The Fluent key of its words.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NoAccount => "staff-link-no-account",
            Self::ProviderChanged => "staff-link-provider-changed",
            Self::InvitationEnded => "staff-link-invitation-ended",
            Self::PersonTaken => "staff-link-person-taken",
            Self::AccountTaken => "staff-link-account-taken",
            Self::SystemProtected => "staff-system-protected",
            Self::BeyondReach => "staff-beyond-reach",
            Self::BeyondOwn(_) => "staff-beyond-own",
            Self::OnlyWay => "staff-link-only-way",
        }
    }
}

/// Why the links could not be read or changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// A refusal to explain.
    #[error(transparent)]
    Refused(#[from] LinkRefusal),
    /// The account may not.
    #[error("the account may not change the links")]
    Denied,
    /// The database did not answer.
    #[error("the links are unavailable")]
    Unavailable,
}

/// A provider as an account sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountProvider {
    /// Its number and its name.
    pub provider: NamedProvider,
    /// Whether it signs the staff in now.
    pub offered: bool,
    /// Since when the account is linked there.
    pub linked_at: Option<Timestamp>,
}

/// The ways an account enters by the institution's sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountLinks {
    /// The providers that sign the staff in or where the account is linked, by name.
    pub providers: Vec<AccountProvider>,
    /// Until when the invitation of the account is valid, when it has one.
    pub invited_until: Option<Timestamp>,
}

/// Port: the links of the staff.
pub trait StaffLinks: Send + Sync {
    /// The account linked to `subject` of `provider`, enabled or not.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn linked(
        &self,
        provider: ProviderId,
        subject: &str,
    ) -> Result<Option<StaffAccount>, ProviderError>;

    /// The links of `staff` and its invitation at `now`.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn of_account(&self, staff: StaffId, now: Timestamp) -> Result<AccountLinks, ProviderError>;

    /// The account that an invitation valid at `now` is for.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn invited(
        &self,
        digest: &InvitationDigest,
        now: Timestamp,
    ) -> Result<Option<(StaffId, String)>, ProviderError>;

    /// How many accounts are linked at `provider`.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn linked_at(&self, provider: ProviderId) -> Result<u32, ProviderError>;

    /// The providers that `staff` enters by instead of the password kept here: those offered
    /// to the staff where the account is linked, while the library accepts nothing else
    /// (item 33). None when its password opens.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn instead_of_password(&self, staff: StaffId) -> Result<Vec<ProviderId>, ProviderError>;

    /// Runs `command` for `staff`.
    ///
    /// # Errors
    ///
    /// See [`LinkError`].
    fn change_link(&self, staff: StaffId, command: LinkCommand) -> Result<(), LinkError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_of_an_invitation_is_sha_256_and_never_shows_itself() {
        let digest = InvitationDigest::of("abc");
        assert_eq!(
            digest.as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(format!("{digest:?}"), "InvitationDigest(..)");
    }
}
