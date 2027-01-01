// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff profiles: named sets of permissions given to staff accounts
//! (docs/specs/operations/staff-profiles.md).

use std::collections::BTreeSet;

use elzevir_domain::catalog::BranchId;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;
use crate::staff::{Permission, StaffId};

/// Internal identifier of a staff profile.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct ProfileId(pub i64);

/// Longest profile name, in characters (item 2).
pub const MAX_PROFILE_NAME: usize = 80;

/// Most profiles an institution holds (item 2).
pub const MAX_PROFILES: usize = 100;

/// A profile name: trimmed, 1 to [`MAX_PROFILE_NAME`] characters, no control characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProfileName(String);

/// A name that cannot be a profile's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a profile name has 1 to 80 characters and no control characters")]
pub struct InvalidProfileName;

impl ProfileName {
    /// Checks and trims `name`.
    ///
    /// # Errors
    /// [`InvalidProfileName`] when it is empty, too long or has control characters.
    pub fn new(name: &str) -> Result<Self, InvalidProfileName> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_PROFILE_NAME
            || name.chars().any(char::is_control)
        {
            return Err(InvalidProfileName);
        }
        Ok(Self(name.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProfileName {
    type Error = InvalidProfileName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(&name)
    }
}

impl From<ProfileName> for String {
    fn from(name: ProfileName) -> Self {
        name.0
    }
}

/// A stored profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffProfile {
    /// Internal id.
    pub id: ProfileId,
    /// Name shown to the staff.
    pub name: String,
    /// What the accounts that follow it may do.
    pub permissions: BTreeSet<Permission>,
    /// How many accounts follow it.
    pub accounts: u32,
    /// Whether its accounts enter only with a second factor, while the library uses it
    /// (docs/specs/operations/second-factor.md, item 2).
    pub requires_second_factor: bool,
}

impl StaffProfile {
    /// The mark of what its form shows, without the accounts that follow it.
    #[must_use]
    pub fn mark(&self) -> ReadMark {
        ReadMark::of(&(&self.name, &self.permissions, self.requires_second_factor))
    }
}

/// Where the permissions of a staff account hold (docs/specs/operations/staff-profiles.md,
/// item 42).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reach {
    /// At every branch, the ones created later too: an account whose reach nobody narrowed.
    #[default]
    Everywhere,
    /// Only at these branches. Empty when each of them was deleted since: the account then
    /// operates nowhere until someone changes its reach, instead of everywhere by accident.
    Only(BTreeSet<BranchId>),
}

impl Reach {
    /// Whether an operation at `branch` is within the reach.
    #[must_use]
    pub fn covers(&self, branch: BranchId) -> bool {
        match self {
            Self::Everywhere => true,
            Self::Only(branches) => branches.contains(&branch),
        }
    }

    /// The home branches whose patrons an account with this reach and the permissions
    /// `granted` sees (item 42b). This is the whole rule: searches, records, lists and the
    /// writer all ask it.
    ///
    /// The groups of branches come after it ([`Self::with_groups`]).
    ///
    /// Koha: `Koha::Patron::libraries_where_can_see_patrons`.
    #[must_use]
    pub fn over_patrons(self, granted: &BTreeSet<Permission>) -> Self {
        if granted.contains(&Permission::SeeOtherBranchPatrons) {
            Self::Everywhere
        } else {
            self
        }
    }

    /// This reach and every branch of each of `groups` where it has a branch.
    #[must_use]
    pub fn with_groups<'a>(self, groups: impl IntoIterator<Item = &'a [BranchId]>) -> Self {
        let Self::Only(own) = self else {
            return self;
        };
        let mut all = own.clone();
        for group in groups {
            if group.iter().any(|branch| own.contains(branch)) {
                all.extend(group.iter().copied());
            }
        }
        Self::Only(all)
    }
}

/// The permissions of a profile that no person chose yet (item 44).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndecidedGrants {
    /// The profile.
    pub profile: ProfileId,
    /// Its name.
    pub name: String,
    /// The permissions, all of them in [`Permission::GIVEN_KNOWINGLY`].
    pub permissions: BTreeSet<Permission>,
}

/// A staff account as the profiles page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffMember {
    /// Internal id.
    pub id: StaffId,
    /// Login name.
    pub login: String,
    /// The profile it follows; `None` keeps its own permissions (item 3).
    pub profile: Option<ProfileId>,
    /// Its permissions now.
    pub permissions: BTreeSet<Permission>,
    /// Whether it may log in (item 14).
    pub active: bool,
    /// Whether it is marked as emergency access (item 62).
    pub emergency: bool,
}

impl StaffMember {
    /// Whether the library can count on this account when the institution's sign-in fails:
    /// marked, enabled, and still managing the staff accounts (item 63).
    #[must_use]
    pub fn is_way_in(&self) -> bool {
        self.emergency && self.active && keeps_an_administrator([&self.permissions].into_iter())
    }
}

/// A change to the profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileCommand {
    /// Creates a profile, or renames and sets the permissions of an existing one.
    Save {
        /// The profile to change; `None` creates one.
        profile: Option<ProfileId>,
        /// Its name.
        name: ProfileName,
        /// Its permissions.
        permissions: BTreeSet<Permission>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
        /// Whether it requires a second factor
        /// (docs/specs/operations/second-factor.md, item 2); `None` leaves it as it is.
        #[serde(default)]
        second_factor: Option<bool>,
    },
    /// Removes a profile no account follows.
    Remove(ProfileId),
    /// Makes an account follow a profile, replacing its permissions.
    Give {
        /// The account.
        staff: StaffId,
        /// The profile.
        profile: ProfileId,
    },
    /// Creates an account that follows a profile (item 13).
    Open {
        /// Its login; see [`crate::staff::valid_login`].
        login: String,
        /// Argon2id hash of its first password (PHC string); never in the audit log.
        password_hash: String,
        /// The profile it follows.
        profile: ProfileId,
    },
    /// Replaces an account's password (item 15).
    SetPassword {
        /// The account.
        staff: StaffId,
        /// Argon2id hash of the new password (PHC string); never in the audit log.
        password_hash: String,
    },
    /// Replaces the password of the account that sends the command, which needs no permission
    /// over the accounts (item 15b).
    ChangeOwnPassword {
        /// The account; the writer refuses any other than the one that sends it.
        staff: StaffId,
        /// Argon2id hash of the new password (PHC string); never in the audit log.
        password_hash: String,
    },
    /// Disables or enables an account (item 14).
    SetActive {
        /// The account.
        staff: StaffId,
        /// Whether it may log in.
        active: bool,
    },
    /// Sets the branches where an account's permissions hold (item 42a).
    SetReach {
        /// The account.
        staff: StaffId,
        /// Its new reach.
        reach: Reach,
    },
    /// Marks an account as emergency access, or takes the mark away (item 62).
    SetEmergency {
        /// The account.
        staff: StaffId,
        /// Whether it is marked.
        emergency: bool,
    },
}

impl ProfileCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "staff.save_profile",
            Self::Remove(_) => "staff.remove_profile",
            Self::Give { .. } => "staff.give_profile",
            Self::Open { .. } => "staff.open_account",
            Self::SetPassword { .. } => "staff.set_password",
            Self::ChangeOwnPassword { .. } => "staff.change_own_password",
            Self::SetActive { .. } => "staff.set_active",
            Self::SetReach { .. } => "staff.set_reach",
            Self::SetEmergency { .. } => "staff.set_emergency",
        }
    }
}

/// Why a change to the profiles was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileRefusal {
    /// Another profile has this name, without regard to case.
    #[error("profile name `{0}` is already in use")]
    NameTaken(String),
    /// The institution already holds [`MAX_PROFILES`] profiles.
    #[error("the institution already holds {MAX_PROFILES} profiles")]
    TooMany,
    /// Accounts follow the profile.
    #[error("{0} accounts follow this profile")]
    InUse(u32),
    /// Someone else changed it since the form was opened.
    #[error("someone else changed it since it was read")]
    Stale,
    /// The profile does not exist.
    #[error("unknown profile")]
    UnknownProfile,
    /// The account does not exist.
    #[error("unknown staff account")]
    UnknownAccount,
    /// Another account has this login.
    #[error("login `{0}` is already in use")]
    LoginTaken(String),
    /// No account would keep both staff interface and staff accounts (item 6).
    #[error("no account would keep the management of staff accounts")]
    LastAdministrator,
    /// No enabled account that manages staff accounts would keep the mark of emergency
    /// access (item 64).
    #[error("no account would keep the emergency access")]
    LastEmergency,
    /// The account is disabled, or does not manage staff accounts, so it would let nobody
    /// back in (item 63).
    #[error("an emergency account is enabled and manages staff accounts")]
    NotAWayIn,
    /// The account is of another system: it has no password, and opens no page
    /// (docs/specs/operations/staff-api.md, item 2).
    #[error("the account is of another system")]
    OfASystem,
    /// An account may not grant a report branch to itself (item 34).
    #[error("an account does not grant report branches to itself")]
    OwnReportBranch,
    /// An account may not change its own reach (item 42a).
    #[error("an account does not change its own reach")]
    OwnReach,
    /// A reach limited to branches names at least one (item 42a).
    #[error("a reach limited to branches names at least one")]
    EmptyReach,
    /// The branch no longer exists (item 33).
    #[error("unknown branch")]
    UnknownBranch,
    /// The library chose that only who has the system permission changes the accounts and
    /// profiles that have it, or gives it (item 48a).
    #[error("only an account with the system permission changes one that has it")]
    SystemProtected,
    /// The account that asks works at some branches only, and the account or the profile
    /// reaches others (item 48b).
    #[error("the account or the profile reaches branches where the one that asks does not work")]
    BeyondReach,
    /// The account that asks works at some branches only, and does not have this permission of
    /// the account or the profile (item 48b).
    #[error("an account limited to branches gives and changes only the permissions it has")]
    BeyondOwn(Permission),
}

impl ProfileRefusal {
    /// The Fluent key of the message shown for this refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::NameTaken(_) => "staff-profile-name-taken",
            Self::TooMany => "staff-profile-too-many",
            Self::InUse(_) => "staff-profile-in-use",
            Self::Stale => "form-stale",
            Self::UnknownProfile | Self::UnknownAccount => "staff-profile-gone",
            Self::LoginTaken(_) => "staff-account-login-taken",
            Self::LastAdministrator => "staff-profile-last-administrator",
            Self::LastEmergency => "staff-emergency-last",
            Self::NotAWayIn => "staff-emergency-not-a-way-in",
            Self::OfASystem => "system-account-no-password",
            Self::OwnReportBranch => "staff-report-branch-own",
            Self::OwnReach => "staff-reach-own",
            Self::EmptyReach => "staff-reach-empty",
            Self::UnknownBranch => "staff-report-branch-gone",
            Self::SystemProtected => "staff-system-protected",
            Self::BeyondReach => "staff-beyond-reach",
            Self::BeyondOwn(_) => "staff-beyond-own",
        }
    }
}

/// One branch on a staff account's page, with whether the account reads its individual
/// circulation records (items 31 and 32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportBranch {
    /// The branch.
    pub id: BranchId,
    /// Its name.
    pub name: String,
    /// Whether the account holds it as a report branch.
    pub granted: bool,
}

/// The accounts whose permissions a change replaced, with their new permissions, so that
/// their open sessions follow at once (item 7), and those whose sessions must end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileOutput {
    /// Each changed account and what it may do now.
    pub changed: Vec<(StaffId, BTreeSet<Permission>)>,
    /// Accounts disabled or given a new password (items 14 and 15).
    pub signed_out: Vec<StaffId>,
    /// The profile a save created, so that its History starts with its creation.
    pub created: Option<ProfileId>,
}

/// The profiles failed or refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] ProfileRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("staff profiles unavailable: {0}")]
    Unavailable(String),
}

/// The staff profiles and the accounts that follow them.
pub trait StaffProfiles: Send + Sync {
    /// Every profile, by name.
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn profiles(&self) -> Result<Vec<StaffProfile>, ProfileError>;

    /// Every staff account, by login.
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn members(&self) -> Result<Vec<StaffMember>, ProfileError>;

    /// The [`Permission::GIVEN_KNOWINGLY`] permissions that a profile holds and that its
    /// last save by a person did not name: a migration or the switch from Koha gave them
    /// (item 44). Only the profiles with some, by name.
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn undecided(&self) -> Result<Vec<UndecidedGrants>, ProfileError>;

    /// The branches where the permissions of `staff` hold (item 42).
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn reach(&self, staff: StaffId) -> Result<Reach, ProfileError>;

    /// The home branches whose patrons `staff` sees (item 42b).
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn patrons_seen(&self, staff: StaffId) -> Result<Reach, ProfileError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`ProfileError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: StaffId,
        command: ProfileCommand,
    ) -> Result<ProfileOutput, ProfileError>;

    /// The account `staff` and every branch of the institution, by name, each marked when
    /// the account holds it as a report branch; `None` when the account does not exist
    /// (item 32).
    ///
    /// # Errors
    /// [`ProfileError::Unavailable`] when storage fails.
    fn report_branches(
        &self,
        staff: StaffId,
    ) -> Result<Option<(StaffMember, Vec<ReportBranch>)>, ProfileError>;

    /// Grants or revokes report branch `branch` of the account `login` as `actor`, waiting
    /// for the writer (items 33 and 34).
    ///
    /// # Errors
    /// [`ProfileRefusal::OwnReportBranch`] when `actor` grants to itself,
    /// [`ProfileRefusal::UnknownBranch`] or [`ProfileRefusal::UnknownAccount`] when either is
    /// gone, and [`ProfileError::Busy`] or [`ProfileError::Unavailable`].
    fn set_report_branch(
        &self,
        actor: StaffId,
        login: &str,
        branch: BranchId,
        grant: bool,
    ) -> Result<(), ProfileError>;
}

/// Whether some account in `accounts` keeps both staff interface and staff accounts.
#[must_use]
pub fn keeps_an_administrator<'a>(
    mut accounts: impl Iterator<Item = &'a BTreeSet<Permission>>,
) -> bool {
    accounts.any(|permissions| {
        permissions.contains(&Permission::StaffInterface)
            && permissions.contains(&Permission::StaffAccounts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_name_is_trimmed_and_bounded() {
        assert_eq!(ProfileName::new("  Balcão ").unwrap().as_str(), "Balcão");
        assert_eq!(ProfileName::new("   "), Err(InvalidProfileName));
        assert_eq!(ProfileName::new("a\tb"), Err(InvalidProfileName));
        assert!(ProfileName::new(&"é".repeat(80)).is_ok());
        assert_eq!(ProfileName::new(&"é".repeat(81)), Err(InvalidProfileName));
    }

    #[test]
    fn an_administrator_needs_both_permissions() {
        let desk: BTreeSet<_> = [Permission::StaffInterface, Permission::OperateDesk].into();
        let away: BTreeSet<_> = [Permission::StaffAccounts].into();
        let admin: BTreeSet<_> = [Permission::StaffInterface, Permission::StaffAccounts].into();
        assert!(!keeps_an_administrator([&desk, &away].into_iter()));
        assert!(keeps_an_administrator([&desk, &admin].into_iter()));
    }
}
