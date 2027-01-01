// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of the staff accounts, on SQLite
//! (docs/specs/operations/second-factor.md).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::second_factor::{
    Asked, RecoveryDigest, SealedKey, SecondFactor, SecondFactorCommand, SecondFactorError,
    SecondFactorRefusal, SecondFactors, Standing,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileId, ProfileRefusal};
use elzevir_domain::staff_policy::{SecondFactorUse, StaffPolicy};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params, types::Type};

use crate::cached::CachedStatements as _;
use crate::staff_delegation::guard_account;
use crate::staff_profiles::{Standing as Account, guards_account, standing};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: SecondFactorRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SecondFactor(refusal))
}

/// Applies a change. All but the removal are of the account that sends it.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &SecondFactorCommand,
) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let staff = command.staff();
    if let SecondFactorCommand::Remove(_) = command {
        if tx.actor() == Some(staff.0) {
            return Err(refused(SecondFactorRefusal::Own));
        }
        if guards_account(tx, staff)? {
            return Err(refused(SecondFactorRefusal::SystemProtected));
        }
        guard_account(tx, staff).map_err(|failed| match failed {
            CommandFailed::Rejected(WriteRefusal::Profile(ProfileRefusal::BeyondReach)) => {
                refused(SecondFactorRefusal::BeyondReach)
            }
            CommandFailed::Rejected(WriteRefusal::Profile(ProfileRefusal::BeyondOwn(missing))) => {
                refused(SecondFactorRefusal::BeyondOwn(missing))
            }
            other => other,
        })?;
        take_away(db, staff)?;
        return Ok(WriteOutput::SecondFactor);
    }
    if tx.actor() != Some(staff.0) {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::StaffAccounts,
        )));
    }
    if !matches!(standing(db, staff.0)?, Account::Active(_)) {
        return Err(refused(SecondFactorRefusal::NoAccount));
    }
    match command {
        SecondFactorCommand::TurnOn { key, codes, at, .. } => {
            if asked(db, staff).map_err(storage)?.0 == Asked::Nothing {
                return Err(refused(SecondFactorRefusal::NotUsed));
            }
            db.execute(
                "INSERT INTO staff_second_factors (staff_id, sealed_key, since) VALUES (?1, ?2, ?3)
                 ON CONFLICT (staff_id) DO UPDATE SET sealed_key = excluded.sealed_key,
                                                      since = excluded.since",
                params![staff.0, key.as_str(), at.to_string()],
            )
            .map_err(storage)?;
            keep_codes(db, staff, codes)?;
        }
        SecondFactorCommand::NewCodes { codes, .. } => {
            if second_factor(db, staff).map_err(storage)?.is_none() {
                return Err(refused(SecondFactorRefusal::NotOn));
            }
            keep_codes(db, staff, codes)?;
        }
        SecondFactorCommand::Recover { code, .. } => {
            let used = db
                .execute(
                    "DELETE FROM staff_recovery_codes WHERE staff_id = ?1 AND digest = ?2",
                    params![staff.0, code.as_str()],
                )
                .map_err(storage)?;
            if used == 0 {
                return Err(refused(SecondFactorRefusal::CodeEnded));
            }
        }
        SecondFactorCommand::TurnOff(_) => {
            if asked(db, staff).map_err(storage)?.0 == Asked::Always {
                return Err(refused(SecondFactorRefusal::Required));
            }
            take_away(db, staff)?;
        }
        SecondFactorCommand::Remove(_) => {}
    }
    Ok(WriteOutput::SecondFactor)
}

fn take_away(db: &Connection, staff: StaffId) -> Result<(), Failed> {
    let gone = db
        .execute(
            "DELETE FROM staff_second_factors WHERE staff_id = ?1",
            [staff.0],
        )
        .map_err(storage)?;
    if gone == 0 {
        return Err(refused(SecondFactorRefusal::NotOn));
    }
    Ok(())
}

/// Gives `codes` to `staff`, in the place of any it had.
fn keep_codes(db: &Connection, staff: StaffId, codes: &[RecoveryDigest]) -> Result<(), Failed> {
    db.execute(
        "DELETE FROM staff_recovery_codes WHERE staff_id = ?1",
        [staff.0],
    )
    .map_err(storage)?;
    for code in codes {
        db.execute_cached(
            "INSERT INTO staff_recovery_codes (staff_id, digest) VALUES (?1, ?2)",
            params![staff.0, code.as_str()],
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// Says whether the accounts of a profile enter only with a second factor (item 2).
pub(crate) fn require(db: &Connection, profile: ProfileId, required: bool) -> rusqlite::Result<()> {
    let sql = if required {
        "INSERT OR IGNORE INTO profiles_with_second_factor (profile_id) VALUES (?1)"
    } else {
        "DELETE FROM profiles_with_second_factor WHERE profile_id = ?1"
    };
    db.execute(sql, [profile.0]).map(drop)
}

/// What the library asks of `staff`, and what it asks when they came by the institution's
/// sign-in (items 1, 2 and 13).
fn asked(db: &Connection, staff: StaffId) -> rusqlite::Result<(Asked, Asked)> {
    let policy = StaffPolicy::resolve(&crate::policy::staff_row(db)?);
    let asked = match policy.second_factor().value {
        SecondFactorUse::Disabled => Asked::Nothing,
        SecondFactorUse::Enforced => Asked::Always,
        SecondFactorUse::Enabled => {
            let by_profile: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM staff_profile_members m
                    JOIN profiles_with_second_factor r ON r.profile_id = m.profile_id
                    WHERE m.staff_id = ?1)",
                [staff.0],
                |row| row.get(0),
            )?;
            if by_profile {
                Asked::Always
            } else {
                Asked::OfWhoTurnedItOn
            }
        }
    };
    let after_institution = if policy.second_factor_after_institution().value {
        asked
    } else {
        Asked::Nothing
    };
    Ok((asked, after_institution))
}

fn second_factor(db: &Connection, staff: StaffId) -> rusqlite::Result<Option<SecondFactor>> {
    db.query_row(
        "SELECT sealed_key, since,
                (SELECT count(*) FROM staff_recovery_codes c WHERE c.staff_id = f.staff_id)
           FROM staff_second_factors f WHERE staff_id = ?1",
        [staff.0],
        |row| {
            let since: String = row.get(1)?;
            Ok(SecondFactor {
                key: SealedKey::new(row.get(0)?),
                since: since.parse::<Timestamp>().map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(1, Type::Text, error.into())
                })?,
                codes_left: row.get(2)?,
            })
        },
    )
    .optional()
}

/// How many enabled accounts would be asked for a code, and how many of them would have to
/// turn it on first (item 3).
pub(crate) fn impact(db: &Connection, chosen: SecondFactorUse) -> rusqlite::Result<Impact> {
    let (asked, without): (i64, i64) = db.query_row(
        "SELECT count(*) FILTER (WHERE has OR required),
                count(*) FILTER (WHERE required AND NOT has)
           FROM (SELECT EXISTS(SELECT 1 FROM staff_second_factors f WHERE f.staff_id = a.id) AS has,
                        ?1 OR EXISTS(SELECT 1 FROM staff_profile_members m
                            JOIN profiles_with_second_factor r ON r.profile_id = m.profile_id
                            WHERE m.staff_id = a.id) AS required
                   FROM staff_accounts a
                  WHERE a.id NOT IN (SELECT staff_id FROM disabled_staff)
                    AND a.id NOT IN (SELECT staff_id FROM system_accounts)
                    AND EXISTS(SELECT 1 FROM staff_permissions p
                                WHERE p.staff_id = a.id AND p.permission = ?2))",
        params![
            chosen == SecondFactorUse::Enforced,
            Permission::StaffInterface.as_str()
        ],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let off = chosen == SecondFactorUse::Disabled;
    let count = |accounts: i64| if off { 0 } else { accounts.unsigned_abs() };
    Ok(Impact::SecondFactorAsked {
        accounts: count(asked),
        without: count(without),
    })
}

impl SecondFactors for ElzevirStore {
    fn standing(&self, staff: StaffId) -> Result<Standing, SecondFactorError> {
        self.readers()
            .read(|db| {
                let (asked, asked_after_institution) = asked(db, staff)?;
                Ok(Standing {
                    asked,
                    asked_after_institution,
                    on: second_factor(db, staff)?,
                })
            })
            .map_err(|_: rusqlite::Error| SecondFactorError::Unavailable)
    }

    fn change_second_factor(
        &self,
        by: Option<StaffId>,
        command: SecondFactorCommand,
    ) -> Result<(), SecondFactorError> {
        let command = WriteCommand::Staff(StaffCommand::SecondFactor(command));
        let pending = match by {
            Some(staff) => self.submit_as(staff.0, command),
            None => self.submit(command),
        }
        .map_err(|_| SecondFactorError::Unavailable)?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::SecondFactor(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(SecondFactorError::Denied)
            }
            Err(_) => Err(SecondFactorError::Unavailable),
        }
    }
}
