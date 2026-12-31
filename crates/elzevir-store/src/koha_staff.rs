// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's staff accounts and their profiles, written by the switch
//! (docs/specs/operations/staff-profiles.md, items 16 to 20).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaStaffBatch, KohaStaffMigrated};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{MAX_PROFILES, Reach};
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, ErrorCode, params};

use crate::next_id::next_id;
use crate::places::{Coded, by_code};
use crate::staff_profiles::{follow, read_profiles, set_reach};
use crate::{CommandFailed, StoreError};

/// Most names tried for one new profile before it keeps a numbered suffix that is free.
const NAME_TRIES: usize = 1_000;

/// Creates the accounts that are not there yet, each following the profile of its
/// permissions (item 18).
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaStaffBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaStaffMigrated::default();
    let mut profiles: BTreeMap<&BTreeSet<Permission>, Option<i64>> = BTreeMap::new();
    for account in &batch.accounts {
        let inserted = connection.execute(
            "INSERT INTO staff_accounts (login, password_hash) VALUES (?1, ?2)",
            params![
                account.login,
                account.password_hash.as_deref().unwrap_or("")
            ],
        );
        if let Err(error) = inserted {
            if let rusqlite::Error::SqliteFailure(failure, _) = &error
                && failure.code == ErrorCode::ConstraintViolation
            {
                done.logins_taken += 1;
                continue;
            }
            return Err(StoreError::from(error).into());
        }
        let staff = connection.last_insert_rowid();
        grant_home_branch(
            connection,
            staff,
            account.report_branch.as_deref(),
            &mut done,
        )?;
        if let Some(code) = &account.only_branch {
            // A library that is not here leaves the account at no branch, for a person to
            // decide, instead of at every one (item 42a).
            let home = by_code(connection, Coded::Branch, code)?.map(BranchId);
            let reach = Reach::Only(home.into_iter().collect());
            set_reach(connection, StaffId(staff), &reach)?;
            done.limited += 1;
        }
        let profile = if let Some(profile) = profiles.get(&account.permissions) {
            *profile
        } else {
            let found = profile_for(connection, batch, &account.permissions, &mut done)?;
            profiles.insert(&account.permissions, found);
            found
        };
        if let Some(profile) = profile {
            connection
                .execute(
                    "INSERT INTO staff_profile_members (staff_id, profile_id) VALUES (?1, ?2)",
                    params![staff, profile],
                )
                .map_err(StoreError::from)?;
            follow(connection, staff, profile)?;
        } else {
            insert_permissions(connection, ACCOUNT_PERMISSION, staff, &account.permissions)?;
            done.own_permissions += 1;
        }
        if account.locked {
            // The staff manager turns it on again, knowing whom Koha kept out (item 19a).
            connection
                .execute(
                    "INSERT INTO disabled_staff (staff_id) VALUES (?1)",
                    params![staff],
                )
                .map_err(StoreError::from)?;
            done.locked += 1;
        }
        done.accounts += 1;
        done.without_password += usize::from(account.password_hash.is_none());
    }
    let used: BTreeSet<i64> = profiles.into_values().flatten().collect();
    done.to_confirm = read_profiles(connection)
        .map_err(StoreError::from)?
        .into_iter()
        .filter(|profile| used.contains(&profile.id.0))
        .filter_map(|profile| {
            let weighty: BTreeSet<Permission> = Permission::GIVEN_KNOWINGLY
                .into_iter()
                .filter(|permission| profile.permissions.contains(permission))
                .collect();
            (!weighty.is_empty()).then_some((profile.name, weighty))
        })
        .collect();
    Ok(WriteOutput::KohaStaffMigrated(done))
}

/// The profile with exactly `permissions`, or a new one under the batch's name; none past
/// the profile limit.
fn profile_for(
    connection: &Connection,
    batch: &KohaStaffBatch,
    permissions: &BTreeSet<Permission>,
    done: &mut KohaStaffMigrated,
) -> Result<Option<i64>, StoreError> {
    let existing = read_profiles(connection)?;
    if let Some(profile) = existing.iter().find(|p| p.permissions == *permissions) {
        done.profiles_reused += 1;
        return Ok(Some(profile.id.0));
    }
    if existing.len() >= MAX_PROFILES {
        return Ok(None);
    }
    let base = batch
        .profiles
        .iter()
        .find(|(_, set)| set == permissions)
        .map_or("Koha", |(name, _)| name.as_str());
    // Names are compared without regard to case, as the profiles page does.
    let taken: BTreeSet<String> = existing
        .iter()
        .map(|profile| profile.name.to_lowercase())
        .collect();
    let name = std::iter::once(base.to_owned())
        .chain((2..NAME_TRIES).map(|n| format!("{base} ({n})")))
        .find(|name| !taken.contains(&name.to_lowercase()))
        .unwrap_or_else(|| format!("{base} ({})", existing.len() + NAME_TRIES));
    connection.execute(
        concat!(
            "INSERT INTO staff_profiles (id, name) VALUES (",
            next_id!(staff_profiles),
            ", ?1)"
        ),
        params![name],
    )?;
    let profile = connection.last_insert_rowid();
    insert_permissions(connection, PROFILE_PERMISSION, profile, permissions)?;
    done.profiles_created += 1;
    Ok(Some(profile))
}

const ACCOUNT_PERMISSION: &str =
    "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, ?2)";
const PROFILE_PERMISSION: &str =
    "INSERT INTO staff_profile_permissions (profile_id, permission) VALUES (?1, ?2)";

/// Gives `permissions` to an account or a profile, by `sql`.
fn insert_permissions(
    connection: &Connection,
    sql: &str,
    owner: i64,
    permissions: &BTreeSet<Permission>,
) -> Result<(), StoreError> {
    for permission in permissions {
        connection.execute(sql, params![owner, permission.as_str()])?;
    }
    Ok(())
}

/// Item 39 of staff-profiles.md: an account that ran Koha's reports reads its home
/// library's individual circulation records, when that library came before it.
fn grant_home_branch(
    connection: &Connection,
    staff: i64,
    code: Option<&str>,
    done: &mut KohaStaffMigrated,
) -> Result<(), StoreError> {
    let Some(code) = code else {
        return Ok(());
    };
    if let Some(branch) = by_code(connection, Coded::Branch, code)? {
        connection.execute(
            "INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (?1, ?2)
             ON CONFLICT DO NOTHING",
            params![staff, branch],
        )?;
        done.report_branches += 1;
    }
    Ok(())
}
