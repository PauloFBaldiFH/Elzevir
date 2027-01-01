// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff profiles on SQLite (docs/specs/operations/staff-profiles.md). `staff_permissions`
//! keeps what each account may do; a profile rewrites it for the accounts that follow it.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{
    MAX_PROFILES, ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileOutput,
    ProfileRefusal, Reach, ReportBranch, StaffMember, StaffProfile, StaffProfiles, UndecidedGrants,
    keeps_an_administrator,
};
use elzevir_app::transfers::TransferRefusal;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::staff_policy::StaffPolicy;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::next_id::next_id;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) type Failed = CommandFailed<WriteRefusal>;

pub(crate) fn refused(refusal: ProfileRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Profile(refusal))
}

/// Refuses a command whose staff account lacks the permission it needs (item 11). A
/// command with no actor comes from the system; an actor that is not a staff account
/// comes from the code itself (tests, the import service's owner), never from a session,
/// whose ids are always accounts.
pub(crate) fn check_actor(tx: &WriteTx<'_>, command: &WriteCommand) -> Result<(), Failed> {
    let Some(actor) = tx.actor() else {
        return Ok(());
    };
    match standing(tx.connection(), actor)? {
        Standing::NoAccount => Ok(()),
        // Item 14: a disabled account sends nothing, whatever it holds.
        Standing::Disabled => Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::StaffInterface,
        ))),
        Standing::Active(granted) if allowed(tx.connection(), actor, &granted, command)? => {
            match command.branch() {
                Some(branch) if !read_reach(tx.connection(), actor)?.covers(branch) => {
                    Err(CommandFailed::Rejected(WriteRefusal::OutOfReach {
                        permission: command.permission(),
                        branch,
                    }))
                }
                _ => {
                    crate::patron_sight::check(tx, actor, &granted, command)?;
                    crate::items_apart::check(tx, command)?;
                    crate::branch_work::check(tx, command)?;
                    check_transfer(tx.connection(), actor, command)
                }
            }
        }
        Standing::Active(granted) => Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            command.lacking(&granted),
        ))),
    }
}

/// Whether `granted` lets `actor` send `command`. Every command asks for the staff interface,
/// which another system never opens: its profile does not need to have it
/// (docs/specs/operations/staff-api.md, item 2).
fn allowed(
    connection: &Connection,
    actor: i64,
    granted: &BTreeSet<Permission>,
    command: &WriteCommand,
) -> Result<bool, StoreError> {
    if command.allowed(granted) {
        return Ok(true);
    }
    if granted.contains(&Permission::StaffInterface)
        || !crate::system_accounts::is_one(connection, StaffId(actor))?
    {
        return Ok(false);
    }
    let mut granted = granted.clone();
    granted.insert(Permission::StaffInterface);
    Ok(command.allowed(&granted))
}

/// Refuses a transfer sent by an account that works at some branches only, when the library
/// chose so (item 42d). What a check-in sends by itself is not a command of the account.
///
/// Koha: `circ/branchtransfers.pl`, closed by `IndependentBranchesTransfers` to whoever is
/// not a superlibrarian.
fn check_transfer(
    connection: &Connection,
    actor: i64,
    command: &WriteCommand,
) -> Result<(), Failed> {
    if !matches!(
        command,
        WriteCommand::Circulation(CirculationCommand::Transfer(_))
    ) || read_reach(connection, actor)? == Reach::Everywhere
    {
        return Ok(());
    }
    let row = crate::policy::staff_row(connection).map_err(StoreError::from)?;
    if StaffPolicy::resolve(&row)
        .transfers_need_every_branch()
        .value
    {
        return Err(crate::transfers::refused(TransferRefusal::OnlyEveryBranch));
    }
    Ok(())
}

/// Where the permissions of staff ID `staff` hold (item 42a). The mark of a limited reach
/// is a row of its own, so an account whose branches were all deleted stays limited.
pub(crate) fn read_reach(connection: &Connection, staff: i64) -> Result<Reach, StoreError> {
    let limited = connection
        .query_row_cached(
            "SELECT 1 FROM staff_reach WHERE staff_id = ?1",
            params![staff],
            |_| Ok(()),
        )
        .optional()?;
    if limited.is_none() {
        return Ok(Reach::Everywhere);
    }
    let mut statement = connection
        .prepare_cached("SELECT branch_id FROM staff_reach_branches WHERE staff_id = ?1")?;
    let branches = statement
        .query_map(params![staff], |row| row.get(0).map(BranchId))?
        .collect::<Result<_, _>>()?;
    Ok(Reach::Only(branches))
}

/// Writes the reach of an account; the command is refused before this when it is the
/// account's own or names no branch (item 42a). Only the switch from Koha leaves an account at
/// no branch.
pub(crate) fn set_reach(
    connection: &Connection,
    staff: StaffId,
    reach: &Reach,
) -> Result<(), Failed> {
    let known = |sql: &str, id: i64| {
        connection
            .query_row_cached(sql, params![id], |_| Ok(()))
            .optional()
            .map(|found| found.is_some())
            .map_err(StoreError::from)
    };
    if !known("SELECT 1 FROM staff_accounts WHERE id = ?1", staff.0)? {
        return Err(refused(ProfileRefusal::UnknownAccount));
    }
    connection
        .execute_cached(
            "DELETE FROM staff_reach WHERE staff_id = ?1",
            params![staff.0],
        )
        .map_err(StoreError::from)?;
    let Reach::Only(branches) = reach else {
        return Ok(());
    };
    connection
        .execute_cached(
            "INSERT INTO staff_reach (staff_id) VALUES (?1)",
            params![staff.0],
        )
        .map_err(StoreError::from)?;
    for branch in branches {
        if !known("SELECT 1 FROM branches WHERE id = ?1", branch.0)? {
            return Err(refused(ProfileRefusal::UnknownBranch));
        }
        connection
            .execute_cached(
                "INSERT INTO staff_reach_branches (staff_id, branch_id) VALUES (?1, ?2)",
                params![staff.0, branch.0],
            )
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// What a staff ID may send, as the writer reads it for every command
/// ([`check_actor`]) and the CLI reads it before confirming an import batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// No staff account has this ID: the code itself (tests, a local CLI operator).
    NoAccount,
    /// The account is disabled and sends nothing.
    Disabled,
    /// The account is enabled and holds these permissions.
    Active(BTreeSet<Permission>),
}

/// Reads the standing of staff ID `actor`.
pub(crate) fn standing(connection: &Connection, actor: i64) -> Result<Standing, StoreError> {
    let Some(active) = connection
        .query_row_cached(
            "SELECT NOT EXISTS(SELECT 1 FROM disabled_staff WHERE staff_id = ?1)
             FROM staff_accounts WHERE id = ?1",
            params![actor],
            |row| row.get::<_, bool>(0),
        )
        .optional()?
    else {
        return Ok(Standing::NoAccount);
    };
    if !active {
        return Ok(Standing::Disabled);
    }
    Ok(Standing::Active(granted(connection, actor)?))
}

/// The permissions of staff ID `staff`, enabled or not.
pub(crate) fn granted(
    connection: &Connection,
    staff: i64,
) -> Result<BTreeSet<Permission>, StoreError> {
    let mut statement = connection
        .prepare_cached("SELECT permission FROM staff_permissions WHERE staff_id = ?1")?;
    let granted = statement
        .query_map(params![staff], |row| row.get::<_, String>(0))
        .and_then(|names| {
            names
                .map(|name| name.and_then(|name| permission(&name)))
                .collect::<Result<BTreeSet<_>, _>>()
        })?;
    Ok(granted)
}

/// Applies a profile command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ProfileCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    guard_system(tx, command)?;
    crate::staff_delegation::guard(tx, command)?;
    let before = account_permissions(connection, false)?;
    let had_administrator = keeps_an_administrator(account_permissions(connection, true)?.values());
    let had_way_in = crate::staff_accounts::is_way_in(connection, None)?;
    let mut signed_out = Vec::new();
    let mut created = None;
    match command {
        ProfileCommand::Save {
            profile,
            name,
            permissions,
            read,
            second_factor,
        } => {
            crate::read_marks::unchanged(
                read.as_ref(),
                || {
                    let profiles = read_profiles(connection)?;
                    let stored = profiles.iter().find(|stored| Some(stored.id) == *profile);
                    Ok::<_, rusqlite::Error>(stored.map(StaffProfile::mark))
                },
                ProfileRefusal::Stale,
            )?;
            let id = save(connection, *profile, name, permissions)?;
            if let Some(required) = second_factor {
                crate::second_factor::require(connection, id, *required)
                    .map_err(StoreError::from)?;
            }
            created = profile.is_none().then_some(id);
        }
        ProfileCommand::Remove(profile) => remove(connection, *profile)?,
        ProfileCommand::Give { staff, profile } => give(connection, *staff, *profile)?,
        ProfileCommand::Open {
            login,
            password_hash,
            profile,
        } => {
            let staff = crate::staff_accounts::open(connection, login, password_hash, *profile)?;
            let reach = crate::staff_delegation::of_a_new_account(tx)?;
            if reach != Reach::Everywhere {
                set_reach(connection, staff, &reach)?;
            }
        }
        ProfileCommand::SetPassword {
            staff,
            password_hash,
        } => {
            crate::staff_accounts::set_password(connection, *staff, password_hash)?;
            signed_out.push(*staff);
        }
        ProfileCommand::ChangeOwnPassword {
            staff,
            password_hash,
        } => {
            // Who sends it is the account itself, or nobody is.
            if tx.actor() != Some(staff.0) {
                return Err(refused(ProfileRefusal::UnknownAccount));
            }
            crate::staff_accounts::set_password(connection, *staff, password_hash)?;
            signed_out.push(*staff);
        }
        ProfileCommand::SetActive { staff, active } => {
            crate::staff_accounts::set_active(connection, *staff, *active)?;
            if !active {
                signed_out.push(*staff);
            }
        }
        ProfileCommand::SetReach { staff, reach } => {
            if tx.actor() == Some(staff.0) {
                return Err(refused(ProfileRefusal::OwnReach));
            }
            if matches!(reach, Reach::Only(branches) if branches.is_empty()) {
                return Err(refused(ProfileRefusal::EmptyReach));
            }
            set_reach(connection, *staff, reach)?;
        }
        ProfileCommand::SetEmergency { staff, emergency } => {
            crate::staff_accounts::set_emergency(connection, *staff, *emergency)?;
        }
    }
    // Item 6: a change may not take away the last administrator, but an institution that
    // has none yet (made by hand, or in tests) may still change its profiles.
    if had_administrator && !keeps_an_administrator(account_permissions(connection, true)?.values())
    {
        return Err(refused(ProfileRefusal::LastAdministrator));
    }
    // Item 64: nor the last way in for when the institution's sign-in fails.
    if had_way_in && !crate::staff_accounts::is_way_in(connection, None)? {
        return Err(refused(ProfileRefusal::LastEmergency));
    }
    let changed = account_permissions(connection, false)?
        .into_iter()
        .filter(|(staff, permissions)| before.get(staff) != Some(permissions))
        .collect();
    Ok(WriteOutput::Profile(ProfileOutput {
        changed,
        signed_out,
        created,
    }))
}

/// Refuses, when the library chose to protect them, a change by an account without the
/// system permission to an account or a profile that has it, and one that would give it
/// (item 48a). A command with no staff account behind it comes from the system.
///
/// Koha: `Koha::Patron::set_permissions`, which guards only the flag itself; whoever could
/// change the password of such an account would hold its permissions all the same.
fn guard_system(tx: &WriteTx<'_>, command: &ProfileCommand) -> Result<(), Failed> {
    let connection = tx.connection();
    let held = |sql: &str, id: i64| {
        connection
            .query_row_cached(sql, params![id, Permission::System.as_str()], |_| Ok(()))
            .optional()
            .map(|found| found.is_some())
            .map_err(StoreError::from)
    };
    let by_account = |staff: StaffId| {
        held(
            "SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2",
            staff.0,
        )
    };
    let by_profile = |profile: ProfileId| {
        held(
            "SELECT 1 FROM staff_profile_permissions WHERE profile_id = ?1 AND permission = ?2",
            profile.0,
        )
    };
    let reached = match command {
        // Its own account, whose permissions it already has.
        ProfileCommand::ChangeOwnPassword { .. } => false,
        ProfileCommand::Save {
            profile,
            permissions,
            ..
        } => permissions.contains(&Permission::System) || profile.map_or(Ok(false), &by_profile)?,
        ProfileCommand::Remove(profile) | ProfileCommand::Open { profile, .. } => {
            by_profile(*profile)?
        }
        ProfileCommand::Give { staff, profile } => by_account(*staff)? || by_profile(*profile)?,
        ProfileCommand::SetPassword { staff, .. }
        | ProfileCommand::SetActive { staff, .. }
        | ProfileCommand::SetReach { staff, .. }
        | ProfileCommand::SetEmergency { staff, .. } => by_account(*staff)?,
    };
    if reached && is_guarded(tx)? {
        return Err(refused(ProfileRefusal::SystemProtected));
    }
    Ok(())
}

/// Whether what holds the system permission is closed to whoever sends this command: the
/// library chose to protect it, and the account does not hold it (item 48a).
fn is_guarded(tx: &WriteTx<'_>) -> Result<bool, Failed> {
    let Some(actor) = tx.actor() else {
        return Ok(false);
    };
    match standing(tx.connection(), actor)? {
        Standing::Active(granted) if !granted.contains(&Permission::System) => {}
        Standing::Active(_) | Standing::NoAccount | Standing::Disabled => return Ok(false),
    }
    let row = crate::policy::staff_row(tx.connection()).map_err(StoreError::from)?;
    Ok(StaffPolicy::resolve(&row).protect_system_accounts().value)
}

/// The same for the profile that a new account of another system follows.
pub(crate) fn guards_profile(tx: &WriteTx<'_>, profile: ProfileId) -> Result<bool, Failed> {
    let held: bool = tx
        .connection()
        .query_row_cached(
            "SELECT EXISTS(SELECT 1 FROM staff_profile_permissions
                           WHERE profile_id = ?1 AND permission = ?2)",
            params![profile.0, Permission::System.as_str()],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    Ok(held && is_guarded(tx)?)
}

/// Whether `staff` holds the system permission and is closed to whoever sends this command.
pub(crate) fn guards_account(tx: &WriteTx<'_>, staff: StaffId) -> Result<bool, Failed> {
    let held: bool = tx
        .connection()
        .query_row_cached(
            "SELECT EXISTS(SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2)",
            params![staff.0, Permission::System.as_str()],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    Ok(held && is_guarded(tx)?)
}

fn save(
    connection: &Connection,
    profile: Option<ProfileId>,
    name: &ProfileName,
    permissions: &BTreeSet<Permission>,
) -> Result<ProfileId, Failed> {
    if name_taken(connection, profile, name)? {
        return Err(refused(ProfileRefusal::NameTaken(name.as_str().to_owned())));
    }
    let written = if let Some(profile) = profile {
        connection.execute_cached(
            "UPDATE staff_profiles SET name = ?1, row_version = row_version + 1 WHERE id = ?2",
            params![name.as_str(), profile.0],
        )
    } else {
        let count: i64 = connection
            .query_row_cached("SELECT count(*) FROM staff_profiles", [], |row| row.get(0))
            .map_err(StoreError::from)?;
        if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_PROFILES {
            return Err(refused(ProfileRefusal::TooMany));
        }
        connection.execute_cached(
            concat!(
                "INSERT INTO staff_profiles (id, name) VALUES (",
                next_id!(staff_profiles),
                ", ?1)"
            ),
            params![name.as_str()],
        )
    };
    let id = match written {
        Ok(0) => return Err(refused(ProfileRefusal::UnknownProfile)),
        Ok(_) => profile.map_or_else(|| connection.last_insert_rowid(), |profile| profile.0),
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == ErrorCode::ConstraintViolation =>
        {
            return Err(refused(ProfileRefusal::NameTaken(name.as_str().to_owned())));
        }
        Err(error) => return Err(StoreError::from(error).into()),
    };
    connection
        .execute_cached(
            "DELETE FROM staff_profile_permissions WHERE profile_id = ?1",
            params![id],
        )
        .map_err(StoreError::from)?;
    for permission in permissions {
        connection
            .execute_cached(
                "INSERT INTO staff_profile_permissions (profile_id, permission) VALUES (?1, ?2)",
                params![id, permission.as_str()],
            )
            .map_err(StoreError::from)?;
    }
    let mut members = connection
        .prepare("SELECT staff_id FROM staff_profile_members WHERE profile_id = ?1")
        .map_err(StoreError::from)?;
    let members = members
        .query_map(params![id], |row| row.get::<_, i64>(0))
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(StoreError::from)?;
    for staff in members {
        follow(connection, staff, id)?;
    }
    Ok(ProfileId(id))
}

/// Whether another profile has `name`, without regard to case. SQLite's `NOCASE` folds
/// only ASCII letters, so the comparison is made here, for names such as "Balcão".
fn name_taken(
    connection: &Connection,
    profile: Option<ProfileId>,
    name: &ProfileName,
) -> Result<bool, StoreError> {
    let wanted = name.as_str().to_lowercase();
    let mut statement = connection.prepare_cached("SELECT id, name FROM staff_profiles")?;
    let names = statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in names {
        let (id, stored) = row?;
        if Some(ProfileId(id)) != profile && stored.to_lowercase() == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

fn remove(connection: &Connection, profile: ProfileId) -> Result<(), Failed> {
    let accounts: u32 = connection
        .query_row_cached(
            "SELECT count(*) FROM staff_profile_members WHERE profile_id = ?1",
            params![profile.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if accounts > 0 {
        return Err(refused(ProfileRefusal::InUse(accounts)));
    }
    let removed = connection
        .execute_cached(
            "DELETE FROM staff_profiles WHERE id = ?1",
            params![profile.0],
        )
        .map_err(StoreError::from)?;
    if removed == 0 {
        return Err(refused(ProfileRefusal::UnknownProfile));
    }
    Ok(())
}

fn give(connection: &Connection, staff: StaffId, profile: ProfileId) -> Result<(), Failed> {
    let known = |sql: &str, id: i64| {
        connection
            .query_row(sql, params![id], |_| Ok(()))
            .optional()
            .map(|found| found.is_some())
            .map_err(StoreError::from)
    };
    if !known("SELECT 1 FROM staff_accounts WHERE id = ?1", staff.0)? {
        return Err(refused(ProfileRefusal::UnknownAccount));
    }
    if !known("SELECT 1 FROM staff_profiles WHERE id = ?1", profile.0)? {
        return Err(refused(ProfileRefusal::UnknownProfile));
    }
    connection
        .execute_cached(
            "INSERT INTO staff_profile_members (staff_id, profile_id) VALUES (?1, ?2)
             ON CONFLICT (staff_id) DO UPDATE SET profile_id = excluded.profile_id",
            params![staff.0, profile.0],
        )
        .map_err(StoreError::from)?;
    follow(connection, staff.0, profile.0)
}

/// Replaces the permissions of account `staff` with those of `profile`.
pub(crate) fn follow(connection: &Connection, staff: i64, profile: i64) -> Result<(), Failed> {
    connection
        .execute_cached(
            "DELETE FROM staff_permissions WHERE staff_id = ?1",
            params![staff],
        )
        .map_err(StoreError::from)?;
    connection
        .execute_cached(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT ?1, permission FROM staff_profile_permissions WHERE profile_id = ?2",
            params![staff, profile],
        )
        .map_err(StoreError::from)?;
    connection
        .execute_cached(
            "UPDATE staff_accounts SET row_version = row_version + 1 WHERE id = ?1",
            params![staff],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

pub(crate) fn permission(name: &str) -> Result<Permission, rusqlite::Error> {
    Permission::from_name(name).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            format!("unknown permission `{name}`").into(),
        )
    })
}

/// Every account's permissions, even an account with none; only the enabled accounts when
/// `only_active`, and then only those of people: the account of another system manages
/// nothing.
fn account_permissions(
    connection: &Connection,
    only_active: bool,
) -> Result<BTreeMap<StaffId, BTreeSet<Permission>>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT a.id, p.permission FROM staff_accounts a
         LEFT JOIN staff_permissions p ON p.staff_id = a.id
         WHERE NOT ?1 OR (a.id NOT IN (SELECT staff_id FROM disabled_staff)
                          AND a.id NOT IN (SELECT staff_id FROM system_accounts))",
    )?;
    let mut accounts: BTreeMap<StaffId, BTreeSet<Permission>> = BTreeMap::new();
    let rows = statement.query_map([only_active], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    for row in rows {
        let (staff, name) = row?;
        let permissions = accounts.entry(StaffId(staff)).or_default();
        if let Some(name) = name {
            permissions.insert(permission(&name)?);
        }
    }
    Ok(accounts)
}

fn unavailable(error: &impl ToString) -> ProfileError {
    ProfileError::Unavailable(error.to_string())
}

pub(crate) fn read_profiles(connection: &Connection) -> Result<Vec<StaffProfile>, rusqlite::Error> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name, (SELECT count(*) FROM staff_profile_members m WHERE m.profile_id = p.id),
                EXISTS(SELECT 1 FROM profiles_with_second_factor r WHERE r.profile_id = p.id)
         FROM staff_profiles p ORDER BY name COLLATE NOCASE, id",
    )?;
    let mut profiles = statement
        .query_map([], |row| {
            Ok(StaffProfile {
                id: ProfileId(row.get(0)?),
                name: row.get(1)?,
                permissions: BTreeSet::new(),
                accounts: row.get(2)?,
                requires_second_factor: row.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut statement = connection
        .prepare_cached("SELECT permission FROM staff_profile_permissions WHERE profile_id = ?1")?;
    for profile in &mut profiles {
        for name in statement.query_map(params![profile.id.0], |row| row.get::<_, String>(0))? {
            profile.permissions.insert(permission(&name?)?);
        }
    }
    Ok(profiles)
}

/// The permissions given knowingly that each profile holds and its last save did not name
/// (item 44). A save from before the split names the broad permission, so what the
/// migration made of it counts as not chosen.
fn read_undecided(connection: &Connection) -> Result<Vec<UndecidedGrants>, rusqlite::Error> {
    let mut statement = connection.prepare_cached(
        "SELECT p.value FROM (
             SELECT l.command FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND l.kind = 'staff.save_profile'
             ORDER BY e.audit_seq DESC LIMIT 1) saved,
         json_each(saved.command, '$.Staff.Profile.Save.permissions') p",
    )?;
    let mut undecided = Vec::new();
    for profile in read_profiles(connection)? {
        let chosen = statement
            .query_map(
                params![AuditEntity::StaffProfile.number(), profile.id.0],
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<BTreeSet<_>, _>>()?;
        let permissions: BTreeSet<Permission> = Permission::GIVEN_KNOWINGLY
            .into_iter()
            .filter(|permission| profile.permissions.contains(permission))
            .filter(|permission| !chosen.contains(permission.as_str()))
            .collect();
        if !permissions.is_empty() {
            undecided.push(UndecidedGrants {
                profile: profile.id,
                name: profile.name,
                permissions,
            });
        }
    }
    Ok(undecided)
}

fn read_members(connection: &Connection) -> Result<Vec<StaffMember>, StoreError> {
    let mut permissions = account_permissions(connection, false)?;
    let mut statement = connection.prepare_cached(
        "SELECT a.id, a.login, m.profile_id,
                NOT EXISTS(SELECT 1 FROM disabled_staff d WHERE d.staff_id = a.id),
                EXISTS(SELECT 1 FROM emergency_staff e WHERE e.staff_id = a.id)
         FROM staff_accounts a
         LEFT JOIN staff_profile_members m ON m.staff_id = a.id
         WHERE a.id NOT IN (SELECT staff_id FROM system_accounts) ORDER BY a.login",
    )?;
    let members = statement
        .query_map([], |row| {
            Ok((
                StaffId(row.get(0)?),
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, bool>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(members
        .into_iter()
        .map(|(id, login, profile, active, emergency)| StaffMember {
            id,
            login,
            profile: profile.map(ProfileId),
            permissions: permissions.remove(&id).unwrap_or_default(),
            active,
            emergency,
        })
        .collect())
}

impl StaffProfiles for ElzevirStore {
    fn profiles(&self) -> Result<Vec<StaffProfile>, ProfileError> {
        self.readers()
            .read(read_profiles)
            .map_err(|error| unavailable(&error))
    }

    fn members(&self) -> Result<Vec<StaffMember>, ProfileError> {
        self.readers()
            .read(read_members)
            .map_err(|error| unavailable(&error))
    }

    fn reach(&self, staff: StaffId) -> Result<Reach, ProfileError> {
        self.readers()
            .read(|connection| read_reach(connection, staff.0))
            .map_err(|error| unavailable(&error))
    }

    fn patrons_seen(&self, staff: StaffId) -> Result<Reach, ProfileError> {
        self.readers()
            .read(|connection| crate::patron_sight::sight(connection, staff.0))
            .map_err(|error| unavailable(&error))
    }

    fn undecided(&self) -> Result<Vec<UndecidedGrants>, ProfileError> {
        self.readers()
            .read(read_undecided)
            .map_err(|error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: ProfileCommand,
    ) -> Result<ProfileOutput, ProfileError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Staff(StaffCommand::Profile(command)))
            .map_err(|error| match error {
                SubmitError::Busy => ProfileError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Profile(output)) => Ok(output),
            Ok(_) => Err(unavailable(&"the writer answered with another result")),
            Err(CommandFailed::Rejected(WriteRefusal::Profile(refusal))) => {
                Err(ProfileError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }

    fn report_branches(
        &self,
        staff: StaffId,
    ) -> Result<Option<(StaffMember, Vec<ReportBranch>)>, ProfileError> {
        self.readers()
            .read(|connection| {
                let Some(member) = read_members(connection)?
                    .into_iter()
                    .find(|member| member.id == staff)
                else {
                    return Ok(None);
                };
                let mut statement = connection.prepare_cached(
                    "SELECT b.id, b.name, EXISTS(SELECT 1 FROM report_branch_grants g
                         WHERE g.staff_id = ?1 AND g.branch_id = b.id)
                     FROM branches b ORDER BY b.name, b.id",
                )?;
                let branches = statement
                    .query_map([staff.0], |row| {
                        Ok(ReportBranch {
                            id: BranchId(row.get(0)?),
                            name: row.get(1)?,
                            granted: row.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Some((member, branches)))
            })
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn set_report_branch(
        &self,
        actor: StaffId,
        login: &str,
        branch: BranchId,
        grant: bool,
    ) -> Result<(), ProfileError> {
        let command = StaffCommand::SetReportBranch {
            login: login.to_owned(),
            branch: branch.0,
            grant,
        };
        let pending = self
            .submit_as(actor.0, WriteCommand::Staff(command))
            .map_err(|error| match error {
                SubmitError::Busy => ProfileError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::ReportBranchUpdated) => Ok(()),
            Ok(_) => Err(unavailable(&"the writer answered with another result")),
            Err(CommandFailed::Rejected(WriteRefusal::Profile(refusal))) => {
                Err(ProfileError::Refused(refusal))
            }
            // Accounts are never deleted (item 14), so the missing half is the branch.
            Err(CommandFailed::Rejected(WriteRefusal::UnknownReportAssignment)) => {
                Err(ProfileError::Refused(ProfileRefusal::UnknownBranch))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
