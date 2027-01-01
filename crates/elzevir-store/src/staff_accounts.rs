// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff accounts made, disabled and given passwords on the profiles page
//! (docs/specs/operations/staff-profiles.md, items 13 to 15).

use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileId, ProfileRefusal};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::StoreError;
use crate::staff_profiles::{Failed, follow, refused};

fn profile_exists(connection: &Connection, profile: ProfileId) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM staff_profiles WHERE id = ?1",
            params![profile.0],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Creates an account that follows `profile` (item 13).
pub(crate) fn open(
    connection: &Connection,
    login: &str,
    password_hash: &str,
    profile: ProfileId,
) -> Result<StaffId, Failed> {
    if !profile_exists(connection, profile)? {
        return Err(refused(ProfileRefusal::UnknownProfile));
    }
    match connection.execute(
        "INSERT INTO staff_accounts (login, password_hash) VALUES (?1, ?2)",
        params![login, password_hash],
    ) {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == ErrorCode::ConstraintViolation =>
        {
            return Err(refused(ProfileRefusal::LoginTaken(login.to_owned())));
        }
        Err(error) => return Err(StoreError::from(error).into()),
    }
    let staff = connection.last_insert_rowid();
    connection
        .execute(
            "INSERT INTO staff_profile_members (staff_id, profile_id) VALUES (?1, ?2)",
            params![staff, profile.0],
        )
        .map_err(StoreError::from)?;
    follow(connection, staff, profile.0)?;
    Ok(StaffId(staff))
}

/// Replaces the password of `staff` (item 15).
pub(crate) fn set_password(
    connection: &Connection,
    staff: StaffId,
    password_hash: &str,
) -> Result<(), Failed> {
    crate::system_accounts::refuse_one(connection, staff)?;
    let changed = connection
        .execute(
            "UPDATE staff_accounts SET password_hash = ?1, row_version = row_version + 1
             WHERE id = ?2",
            params![password_hash, staff.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(ProfileRefusal::UnknownAccount));
    }
    Ok(())
}

/// Marks `staff` as emergency access, or takes the mark away (items 62 and 63).
pub(crate) fn set_emergency(
    connection: &Connection,
    staff: StaffId,
    emergency: bool,
) -> Result<(), Failed> {
    crate::system_accounts::refuse_one(connection, staff)?;
    let changed = connection
        .execute(
            "UPDATE staff_accounts SET row_version = row_version + 1 WHERE id = ?1",
            params![staff.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(ProfileRefusal::UnknownAccount));
    }
    let sql = if emergency {
        "INSERT OR IGNORE INTO emergency_staff (staff_id) VALUES (?1)"
    } else {
        "DELETE FROM emergency_staff WHERE staff_id = ?1"
    };
    connection
        .execute(sql, params![staff.0])
        .map_err(StoreError::from)?;
    if emergency && !is_way_in(connection, Some(staff))? {
        return Err(refused(ProfileRefusal::NotAWayIn));
    }
    Ok(())
}

/// Whether `staff`, or any account when `None`, is a way in when the institution's sign-in
/// fails: marked, enabled, and managing the staff accounts (item 63). An account that came
/// from Koha without a password has none to enter with, and no command takes one away.
pub(crate) fn is_way_in(
    connection: &Connection,
    staff: Option<StaffId>,
) -> Result<bool, StoreError> {
    Ok(a_way_in(connection, staff)?)
}

/// The same, for a reader.
pub(crate) fn a_way_in(connection: &Connection, staff: Option<StaffId>) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM emergency_staff e
             JOIN staff_accounts a ON a.id = e.staff_id AND a.password_hash <> ''
             WHERE (?1 IS NULL OR e.staff_id = ?1)
               AND e.staff_id NOT IN (SELECT staff_id FROM disabled_staff)
               AND (SELECT count(*) FROM staff_permissions p
                    WHERE p.staff_id = e.staff_id AND p.permission IN (?2, ?3)) = 2)",
        params![
            staff.map(|staff| staff.0),
            Permission::StaffInterface.as_str(),
            Permission::StaffAccounts.as_str(),
        ],
        |row| row.get(0),
    )
}

/// Disables or enables `staff` (item 14).
pub(crate) fn set_active(
    connection: &Connection,
    staff: StaffId,
    active: bool,
) -> Result<(), Failed> {
    let changed = connection
        .execute(
            "UPDATE staff_accounts SET row_version = row_version + 1 WHERE id = ?1",
            params![staff.0],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(ProfileRefusal::UnknownAccount));
    }
    let sql = if active {
        "DELETE FROM disabled_staff WHERE staff_id = ?1"
    } else {
        "INSERT OR IGNORE INTO disabled_staff (staff_id) VALUES (?1)"
    };
    connection
        .execute(sql, params![staff.0])
        .map_err(StoreError::from)?;
    if !active {
        // An account enabled again later is invited again, by whoever decides it then.
        crate::staff_links::take_invitation_back(connection, staff)?;
    }
    Ok(())
}
