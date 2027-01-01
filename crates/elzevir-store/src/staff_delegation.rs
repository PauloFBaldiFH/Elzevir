// SPDX-License-Identifier: GPL-3.0-or-later
//! What an account that works at some branches only may do to the other accounts
//! (docs/specs/operations/staff-profiles.md, item 48b).
//!
//! In a network, who manages the accounts of one branch would otherwise manage everybody's:
//! a new password for the manager of another branch opens all that manager can do.

use std::collections::BTreeSet;

use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileId, ProfileRefusal, Reach};
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::staff_profiles::{Failed, permission, read_reach, refused};
use crate::writer::WriteTx;

/// The account that acts, when it works at some branches only.
struct Limited<'a> {
    connection: &'a Connection,
    staff: StaffId,
    branches: BTreeSet<BranchId>,
    permissions: BTreeSet<Permission>,
}

fn limited<'a>(tx: &'a WriteTx<'_>) -> Result<Option<Limited<'a>>, Failed> {
    // A command with no staff account behind it comes from the system.
    let Some(actor) = tx.actor() else {
        return Ok(None);
    };
    let connection = tx.connection();
    let Reach::Only(branches) = read_reach(connection, actor)? else {
        return Ok(None);
    };
    let staff = StaffId(actor);
    Ok(Some(Limited {
        connection,
        staff,
        branches,
        permissions: held(connection, OF_ACCOUNT, actor)?,
    }))
}

const OF_ACCOUNT: &str = "SELECT permission FROM staff_permissions WHERE staff_id = ?1";
const OF_PROFILE: &str = "SELECT permission FROM staff_profile_permissions WHERE profile_id = ?1";

fn held(connection: &Connection, sql: &str, id: i64) -> Result<BTreeSet<Permission>, StoreError> {
    let mut statement = connection.prepare_cached(sql)?;
    let names = statement.query_map(params![id], |row| row.get::<_, String>(0))?;
    names
        .map(|name| Ok(permission(&name?)?))
        .collect::<Result<_, StoreError>>()
}

impl Limited<'_> {
    /// Refuses permissions the account itself does not have.
    fn may_give(&self, permissions: &BTreeSet<Permission>) -> Result<(), Failed> {
        match permissions.difference(&self.permissions).next() {
            Some(missing) => Err(refused(ProfileRefusal::BeyondOwn(*missing))),
            None => Ok(()),
        }
    }

    fn within(&self, reach: &Reach) -> Result<(), Failed> {
        match reach {
            Reach::Only(branches) if !branches.is_empty() && branches.is_subset(&self.branches) => {
                Ok(())
            }
            Reach::Only(_) | Reach::Everywhere => Err(refused(ProfileRefusal::BeyondReach)),
        }
    }

    /// Refuses an account that works at a branch where this one does not, or that can do more:
    /// whoever sets the password of an account can do all that the account can.
    fn may_change(&self, staff: StaffId) -> Result<(), Failed> {
        if staff == self.staff {
            return Ok(());
        }
        self.within(&read_reach(self.connection, staff.0)?)?;
        self.may_give(&held(self.connection, OF_ACCOUNT, staff.0)?)
    }

    fn may_give_profile(&self, profile: ProfileId) -> Result<(), Failed> {
        self.may_give(&held(self.connection, OF_PROFILE, profile.0)?)
    }

    /// Every account that follows `profile`, which a change to it changes too.
    fn may_change_profile(&self, profile: ProfileId) -> Result<(), Failed> {
        self.may_give_profile(profile)?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT staff_id FROM staff_profile_members WHERE profile_id = ?1")
            .map_err(StoreError::from)?;
        let followers = statement
            .query_map(params![profile.0], |row| row.get(0).map(StaffId))
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(StoreError::from)?;
        followers
            .into_iter()
            .try_for_each(|staff| self.may_change(staff))
    }
}

/// Refuses `command` when the account that sends it works at some branches only and the
/// command goes beyond them, or beyond its own permissions.
pub(crate) fn guard(tx: &WriteTx<'_>, command: &ProfileCommand) -> Result<(), Failed> {
    // One's own password widens nothing (item 15b).
    if matches!(command, ProfileCommand::ChangeOwnPassword { .. }) {
        return Ok(());
    }
    let Some(actor) = limited(tx)? else {
        return Ok(());
    };
    match command {
        ProfileCommand::Save {
            profile,
            permissions,
            ..
        } => {
            if let Some(profile) = profile {
                actor.may_change_profile(*profile)?;
            }
            actor.may_give(permissions)
        }
        ProfileCommand::Remove(profile) => actor.may_change_profile(*profile),
        ProfileCommand::Give { staff, profile } => {
            actor.may_change(*staff)?;
            actor.may_give_profile(*profile)
        }
        ProfileCommand::Open { profile, .. } => actor.may_give_profile(*profile),
        ProfileCommand::SetReach { staff, reach } => {
            actor.may_change(*staff)?;
            actor.within(reach)
        }
        ProfileCommand::SetPassword { staff, .. }
        | ProfileCommand::SetActive { staff, .. }
        | ProfileCommand::SetEmergency { staff, .. } => actor.may_change(*staff),
        ProfileCommand::ChangeOwnPassword { .. } => Ok(()),
    }
}

/// Refuses a change of `staff` that lets somebody enter by the account, or keeps them out,
/// when it is beyond the account that acts: the links of the institution's login
/// (institutional-login.md, items 18 and 19).
pub(crate) fn guard_account(tx: &WriteTx<'_>, staff: StaffId) -> Result<(), Failed> {
    limited(tx)?.map_or(Ok(()), |actor| actor.may_change(staff))
}

/// Refuses an account of another system opened with a profile or at branches beyond the account
/// that acts (staff-api.md, item 3).
pub(crate) fn guard_new(tx: &WriteTx<'_>, profile: ProfileId, reach: &Reach) -> Result<(), Failed> {
    let Some(actor) = limited(tx)? else {
        return Ok(());
    };
    actor.within(reach)?;
    actor.may_give_profile(profile)
}

/// The reach of an account opened by who works at some branches only: the same branches.
pub(crate) fn of_a_new_account(tx: &WriteTx<'_>) -> Result<Reach, Failed> {
    Ok(limited(tx)?.map_or(Reach::Everywhere, |actor| Reach::Only(actor.branches)))
}

/// Refuses a report branch granted to, or taken from, an account beyond the reach of the one
/// that acts, or a branch where it does not work (item 34).
pub(crate) fn guard_report_branch(
    tx: &WriteTx<'_>,
    staff: StaffId,
    branch: BranchId,
) -> Result<(), Failed> {
    let Some(actor) = limited(tx)? else {
        return Ok(());
    };
    actor.may_change(staff)?;
    if actor.branches.contains(&branch) {
        Ok(())
    } else {
        Err(refused(ProfileRefusal::BeyondReach))
    }
}
