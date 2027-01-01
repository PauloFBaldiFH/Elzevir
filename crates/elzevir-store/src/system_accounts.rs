// SPDX-License-Identifier: GPL-3.0-or-later
//! The accounts of other systems, their keys, and the record of their calls, on `SQLite`
//! (docs/specs/operations/staff-api.md).

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::modules::StaffApiUse;
use elzevir_app::staff::StaffId;
use elzevir_app::staff_profiles::{ProfileId, ProfileRefusal, Reach};
use elzevir_app::system_accounts::{
    CALLS_PER_PAGE, Call, CallLine, Caller, Calls, Described, KeyHolder, MOST_KEYS, NewKey,
    SystemAccount, SystemAccountCommand, SystemAccountError, SystemAccountRefusal, SystemAccounts,
    SystemKey, SystemKeyId, Words,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::technical_policy::{TechnicalFile, TechnicalPolicy};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements as _;
use crate::staff_profiles::{Failed, Standing, read_reach, set_reach, standing};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: SystemAccountRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SystemAccount(refusal))
}

/// Adds to the choices how many days the record of a call is kept (item 29), empty at first,
/// which is 90.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "technical_settings",
        &[(
            "staff_api_call_days",
            "ALTER TABLE technical_settings ADD COLUMN staff_api_call_days INTEGER
               CHECK (staff_api_call_days BETWEEN 0 AND 4294967295)",
        )],
    )
}

/// Whether `staff` is the account of another system, which has no password and opens no page
/// (item 2).
pub(crate) fn is_one(db: &Connection, staff: StaffId) -> rusqlite::Result<bool> {
    db.query_row_cached(
        "SELECT EXISTS(SELECT 1 FROM system_accounts WHERE staff_id = ?1)",
        [staff.0],
        |row| row.get(0),
    )
}

/// Refuses what only a person's account has.
pub(crate) fn refuse_one(db: &Connection, staff: StaffId) -> Result<(), Failed> {
    if is_one(db, staff).map_err(storage)? {
        return Err(crate::staff_profiles::refused(ProfileRefusal::OfASystem));
    }
    Ok(())
}

/// Applies a change.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &SystemAccountCommand,
) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let staff = match command {
        SystemAccountCommand::Open {
            login,
            described,
            profile,
            reach,
        } => open(tx, login, described, (*profile, reach))?,
        SystemAccountCommand::Describe {
            staff,
            row_version,
            described,
        } => {
            changeable(tx, *staff)?;
            let changed = db
                .execute(
                    "UPDATE system_accounts SET purpose = ?3, responsible = ?4, networks = ?5,
                                                row_version = row_version + 1
                     WHERE staff_id = ?1 AND row_version = ?2",
                    params![
                        staff.0,
                        row_version,
                        described.purpose.as_str(),
                        described.responsible.as_str(),
                        networks(described)?,
                    ],
                )
                .map_err(storage)?;
            if changed == 0 {
                return Err(refused(SystemAccountRefusal::Changed));
            }
            *staff
        }
        SystemAccountCommand::AddKey { staff, key } => {
            changeable(tx, *staff)?;
            add_key(db, *staff, key)?;
            *staff
        }
        SystemAccountCommand::EndKey { staff, identifier } => {
            changeable(tx, *staff)?;
            let ended = db
                .execute(
                    "UPDATE system_keys SET secret_hash = NULL
                     WHERE staff_id = ?1 AND identifier = ?2 AND secret_hash IS NOT NULL",
                    params![staff.0, identifier],
                )
                .map_err(storage)?;
            if ended == 0 {
                return Err(refused(SystemAccountRefusal::UnknownKey));
            }
            *staff
        }
    };
    Ok(WriteOutput::SystemAccount(staff))
}

/// Refuses a change to an account that is not of another system, and to one that holds the
/// system permission by who does not, when the library protects those
/// (docs/specs/operations/staff-profiles.md, item 48a).
fn changeable(tx: &WriteTx<'_>, staff: StaffId) -> Result<(), Failed> {
    if !is_one(tx.connection(), staff).map_err(storage)? {
        return Err(refused(SystemAccountRefusal::UnknownAccount));
    }
    if crate::staff_profiles::guards_account(tx, staff)? {
        return Err(crate::staff_profiles::refused(
            ProfileRefusal::SystemProtected,
        ));
    }
    // Whoever makes a key of the account reaches all that the account does (item 48b there).
    crate::staff_delegation::guard_account(tx, staff)
}

fn networks(described: &Described) -> Result<String, Failed> {
    serde_json::to_string(&described.networks).map_err(|error| StoreError::from(error).into())
}

fn open(
    tx: &WriteTx<'_>,
    login: &str,
    described: &Described,
    (profile, reach): (ProfileId, &Reach),
) -> Result<StaffId, Failed> {
    let db = tx.connection();
    if matches!(reach, Reach::Only(branches) if branches.is_empty()) {
        return Err(crate::staff_profiles::refused(ProfileRefusal::EmptyReach));
    }
    if crate::staff_profiles::guards_profile(tx, profile)? {
        return Err(crate::staff_profiles::refused(
            ProfileRefusal::SystemProtected,
        ));
    }
    crate::staff_delegation::guard_new(tx, profile, reach)?;
    // With no password, as an account that came from Koha without one: none opens it.
    crate::staff_accounts::open(db, login, "", profile)?;
    let staff = StaffId(
        db.query_row(
            "SELECT id FROM staff_accounts WHERE login = ?1",
            [login],
            |row| row.get(0),
        )
        .map_err(storage)?,
    );
    db.execute(
        "INSERT INTO system_accounts (staff_id, purpose, responsible, networks)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            staff.0,
            described.purpose.as_str(),
            described.responsible.as_str(),
            networks(described)?,
        ],
    )
    .map_err(storage)?;
    set_reach(db, staff, reach)?;
    Ok(staff)
}

fn add_key(db: &Connection, staff: StaffId, key: &NewKey) -> Result<(), Failed> {
    let in_force: i64 = db
        .query_row(
            "SELECT count(*) FROM system_keys
             WHERE staff_id = ?1 AND secret_hash IS NOT NULL AND until > ?2",
            params![staff.0, key.made_on.to_string()],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(in_force).unwrap_or(0) >= MOST_KEYS {
        return Err(refused(SystemAccountRefusal::ManyKeys));
    }
    db.execute(
        "INSERT INTO system_keys (staff_id, identifier, secret_hash, made_on, until)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            staff.0,
            key.identifier,
            key.secret_hash,
            key.made_on.to_string(),
            key.until.to_string(),
        ],
    )
    .map_err(storage)?;
    Ok(())
}

/// Keeps one call, and when its key was last used (items 26 and 29).
pub(crate) fn keep(db: &Connection, call: &Call) -> Result<WriteOutput, Failed> {
    let at = call.at.to_string();
    let (staff, key) = call
        .caller
        .map_or((None, None), |(staff, key)| (Some(staff.0), Some(key.0)));
    db.execute_cached(
        "INSERT INTO system_calls
             (at, staff_id, key_id, origin, method, path, status, took_ms, busy_before)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            at,
            staff,
            key,
            call.origin.map(|origin| origin.to_string()),
            call.method,
            call.path,
            call.status,
            call.took_ms,
            call.busy_before,
        ],
    )
    .map_err(storage)?;
    let id = db.last_insert_rowid();
    for patron in &call.patrons {
        // One that was deleted since the call began has no record to name.
        db.execute_cached(
            "INSERT OR IGNORE INTO system_call_patrons (call_id, patron_id)
             SELECT ?1, id FROM patrons WHERE id = ?2",
            [id, patron.0],
        )
        .map_err(storage)?;
    }
    // A wrong secret is kept on the account's page, and is not a use of the key.
    if let Some(key) = key.filter(|_| call.status < 400) {
        db.execute_cached(
            "UPDATE system_keys SET last_used = ?2 WHERE id = ?1",
            params![key, at],
        )
        .map_err(storage)?;
    }
    Ok(WriteOutput::SystemCall)
}

/// Deletes the calls older than the library keeps them (item 29).
pub(crate) fn delete_old_calls(db: &Connection, today: Date) -> rusqlite::Result<usize> {
    let days = TechnicalPolicy::resolve(
        // The configuration file has no key for it.
        &TechnicalFile::default(),
        &crate::policy::technical_row(db)?,
    )
    .staff_api_call_days()
    .value;
    let Some(first) = crate::patron_retention::before(today, days) else {
        return Ok(0);
    };
    db.execute("DELETE FROM system_calls WHERE at < ?1", [first])
}

fn parsed<T: std::str::FromStr>(row: &Row<'_>, at: usize) -> rusqlite::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, String>(at)?
        .parse()
        .map_err(|error: T::Err| wrong(at, error))
}

fn wrong(at: usize, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(at, Type::Text, Box::new(error))
}

fn described(row: &Row<'_>, at: usize) -> rusqlite::Result<Described> {
    let words =
        |at: usize| Words::new(&row.get::<_, String>(at)?).map_err(|error| wrong(at, error));
    let networks = row.get::<_, String>(at + 2)?;
    Ok(Described {
        purpose: words(at)?,
        responsible: words(at + 1)?,
        networks: serde_json::from_str(&networks).map_err(|error| wrong(at + 2, error))?,
    })
}

/// What stops working with the module.
pub(crate) fn in_use(db: &Connection, today: Date) -> rusqlite::Result<StaffApiUse> {
    let count = |row: &Row<'_>, column: usize| {
        row.get::<_, i64>(column)
            .map(|count| u64::try_from(count).unwrap_or(0))
    };
    db.query_row_cached(
        "SELECT count(DISTINCT account.staff_id), count(key.id)
         FROM system_accounts account
         LEFT JOIN system_keys key ON key.staff_id = account.staff_id
              AND key.secret_hash IS NOT NULL AND key.until > ?1
         WHERE account.staff_id NOT IN (SELECT staff_id FROM disabled_staff)",
        [today.to_string()],
        |row| {
            Ok(StaffApiUse {
                accounts: count(row, 0)?,
                keys: count(row, 1)?,
            })
        },
    )
}

fn keys(db: &Connection, staff: StaffId, today: Date) -> rusqlite::Result<Vec<SystemKey>> {
    db.prepare_cached(
        "SELECT id, identifier, made_on, until, last_used FROM system_keys
         WHERE staff_id = ?1 AND secret_hash IS NOT NULL AND until > ?2 ORDER BY id DESC",
    )?
    .query_map(params![staff.0, today.to_string()], |row| {
        let last_used: Option<String> = row.get(4)?;
        Ok(SystemKey {
            id: SystemKeyId(row.get(0)?),
            identifier: row.get(1)?,
            made_on: parsed(row, 2)?,
            until: parsed(row, 3)?,
            last_used: last_used
                .map(|at| at.parse().map_err(|error| wrong(4, error)))
                .transpose()?,
        })
    })?
    .collect()
}

fn accounts(db: &Connection, today: Date) -> Result<Vec<SystemAccount>, StoreError> {
    let read = db
        .prepare_cached(
            "SELECT a.id, a.login, s.purpose, s.responsible, s.networks, p.id, p.name,
                    a.id NOT IN (SELECT staff_id FROM disabled_staff), s.row_version
             FROM system_accounts s JOIN staff_accounts a ON a.id = s.staff_id
             LEFT JOIN staff_profile_members m ON m.staff_id = a.id
             LEFT JOIN staff_profiles p ON p.id = m.profile_id
             ORDER BY a.login COLLATE NOCASE, a.id",
        )?
        .query_map([], |row| {
            let profile: Option<i64> = row.get(5)?;
            let name: Option<String> = row.get(6)?;
            Ok(SystemAccount {
                id: StaffId(row.get(0)?),
                login: row.get(1)?,
                described: described(row, 2)?,
                profile: profile.map(ProfileId).zip(name),
                active: row.get(7)?,
                row_version: row.get(8)?,
                permissions: std::collections::BTreeSet::new(),
                reach: Reach::Everywhere,
                keys: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    read.into_iter()
        .map(|mut account| {
            account.permissions = crate::staff_profiles::granted(db, account.id.0)?;
            account.reach = read_reach(db, account.id.0)?;
            account.keys = keys(db, account.id, today)?;
            Ok(account)
        })
        .collect()
}

fn holder(db: &Connection, identifier: &str, today: Date) -> rusqlite::Result<Option<KeyHolder>> {
    db.query_row_cached(
        "SELECT staff_id, id, secret_hash FROM system_keys
         WHERE identifier = ?1 AND secret_hash IS NOT NULL AND until > ?2
           AND staff_id NOT IN (SELECT staff_id FROM disabled_staff)",
        params![identifier, today.to_string()],
        |row| {
            Ok(KeyHolder {
                staff: StaffId(row.get(0)?),
                key: SystemKeyId(row.get(1)?),
                secret_hash: row.get(2)?,
            })
        },
    )
    .optional()
}

fn caller(
    db: &Connection,
    (staff, key): (StaffId, SystemKeyId),
    today: Date,
) -> Result<Option<Caller>, StoreError> {
    let found = db
        .query_row_cached(
            "SELECT a.login, s.purpose, s.responsible, s.networks
             FROM system_keys k
             JOIN system_accounts s ON s.staff_id = k.staff_id
             JOIN staff_accounts a ON a.id = k.staff_id
             WHERE k.id = ?1 AND k.staff_id = ?2 AND k.secret_hash IS NOT NULL AND k.until > ?3",
            params![key.0, staff.0, today.to_string()],
            |row| Ok((row.get::<_, String>(0)?, described(row, 1)?)),
        )
        .optional()?;
    let Some((login, described)) = found else {
        return Ok(None);
    };
    let Standing::Active(permissions) = standing(db, staff.0)? else {
        return Ok(None);
    };
    Ok(Some(Caller {
        staff,
        login,
        key,
        permissions,
        reach: read_reach(db, staff.0)?,
        networks: described.networks,
    }))
}

fn calls(db: &Connection, staff: StaffId, refused: bool, page: usize) -> rusqlite::Result<Calls> {
    let rows = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    // From 400 on the answer was no.
    let least = if refused { 400 } else { 0 };
    let total: i64 = db.query_row_cached(
        "SELECT count(*) FROM system_calls WHERE staff_id = ?1 AND status >= ?2",
        [staff.0, least],
        |row| row.get(0),
    )?;
    let mut opened = db.prepare_cached(
        "SELECT patron_id FROM system_call_patrons WHERE call_id = ?1 ORDER BY patron_id",
    )?;
    let lines = db
        .prepare_cached(
            "SELECT c.at, c.key_id, k.identifier, c.origin, c.method, c.path, c.status,
                    c.took_ms, c.busy_before, c.id
             FROM system_calls c LEFT JOIN system_keys k ON k.id = c.key_id
             WHERE c.staff_id = ?1 AND c.status >= ?2 ORDER BY c.id DESC LIMIT ?3 OFFSET ?4",
        )?
        .query_map(
            params![
                staff.0,
                least,
                rows(CALLS_PER_PAGE),
                rows(page.saturating_sub(1).saturating_mul(CALLS_PER_PAGE))
            ],
            |row| {
                let key: Option<i64> = row.get(1)?;
                let origin: Option<String> = row.get(3)?;
                let patrons = opened
                    .query_map([row.get::<_, i64>(9)?], |row| row.get(0).map(PatronId))?
                    .collect::<Result<_, _>>()?;
                Ok(CallLine {
                    call: Call {
                        at: parsed::<Timestamp>(row, 0)?,
                        caller: key.map(|key| (staff, SystemKeyId(key))),
                        origin: origin
                            .map(|origin| origin.parse().map_err(|error| wrong(3, error)))
                            .transpose()?,
                        method: row.get(4)?,
                        path: row.get(5)?,
                        status: row.get(6)?,
                        took_ms: row.get(7)?,
                        patrons,
                        busy_before: row.get(8)?,
                    },
                    key: row.get(2)?,
                })
            },
        )?
        .collect::<Result<_, _>>()?;
    Ok(Calls {
        lines,
        total: total.unsigned_abs(),
    })
}

fn unavailable(error: impl std::fmt::Display) -> SystemAccountError {
    SystemAccountError::Unavailable(error.to_string())
}

impl ElzevirStore {
    fn send(
        &self,
        actor: Option<StaffId>,
        command: StaffCommand,
    ) -> Result<WriteOutput, SystemAccountError> {
        let command = WriteCommand::Staff(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => SystemAccountError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        pending.wait().map_err(|failure| match failure {
            CommandFailed::Rejected(WriteRefusal::SystemAccount(refusal)) => refusal.into(),
            CommandFailed::Rejected(WriteRefusal::Profile(refusal)) => {
                SystemAccountRefusal::Account(refusal).into()
            }
            other => unavailable(other),
        })
    }
}

impl SystemAccounts for ElzevirStore {
    fn accounts(&self, today: Date) -> Result<Vec<SystemAccount>, SystemAccountError> {
        self.readers()
            .read(|db| accounts(db, today))
            .map_err(unavailable)
    }

    fn holder(
        &self,
        identifier: &str,
        today: Date,
    ) -> Result<Option<KeyHolder>, SystemAccountError> {
        self.readers()
            .read(|db| holder(db, identifier, today))
            .map_err(unavailable)
    }

    fn caller(
        &self,
        staff: StaffId,
        key: SystemKeyId,
        today: Date,
    ) -> Result<Option<Caller>, SystemAccountError> {
        self.readers()
            .read(|db| caller(db, (staff, key), today))
            .map_err(unavailable)
    }

    fn change(
        &self,
        actor: StaffId,
        command: SystemAccountCommand,
    ) -> Result<StaffId, SystemAccountError> {
        match self.send(Some(actor), StaffCommand::SystemAccount(command))? {
            WriteOutput::SystemAccount(staff) => Ok(staff),
            _ => Err(unavailable("the writer answered with another result")),
        }
    }

    fn record(&self, call: Call) -> Result<(), SystemAccountError> {
        self.send(None, StaffCommand::SystemCall(Box::new(call)))
            .map(|_kept| ())
    }

    fn calls(
        &self,
        staff: StaffId,
        refused: bool,
        page: usize,
    ) -> Result<Calls, SystemAccountError> {
        self.readers()
            .read(|db| calls(db, staff, refused, page))
            .map_err(unavailable)
    }
}
