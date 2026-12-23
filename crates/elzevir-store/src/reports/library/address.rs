// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports that answer at an address of the API, and the keys that ask them
//! (docs/specs/operations/reports.md, "Reports by address").

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::reports::ReportError;
use elzevir_app::reports::address::{
    AddressChange, Addressed, KeyId, MOST_KEYS, Marked, NewKey, ReportAddresses, ReportKey,
    Validity, not_public,
};
use elzevir_app::reports::definition;
use elzevir_app::reports::institution::{ReportRefusal, may_run};
use elzevir_app::reports::kept::{KeptPage, MOST_LINES, OpenError};
use elzevir_app::reports::studio::{Draft, PreviewError};
use elzevir_app::staff::{Permission, StaffId};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{kept, load, of_institution, sharing};
use crate::reports::{count, failed};
use crate::staff_profiles::{Standing, standing};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

const fn refused() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReportRevision)
}

fn told(why: ReportRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(why.into())
}

/// Makes a change for the account that asks it.
pub(crate) fn change(
    tx: &WriteTx<'_>,
    by: StaffId,
    change: &AddressChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    if tx.actor() != Some(by.0) {
        return Err(refused());
    }
    let changed = match change {
        AddressChange::Mark {
            report_id,
            validity,
        } => {
            // A report runs at its address, so it must be one the engine reads.
            marking(db, by, *report_id)?;
            match validity {
                Some(validity) => db.execute(
                    "INSERT INTO report_addresses (report_id, minutes) VALUES (?1, ?2)
                     ON CONFLICT(report_id) DO UPDATE SET minutes = excluded.minutes",
                    [*report_id, validity.minutes()],
                ),
                None => db.execute(
                    "DELETE FROM report_addresses WHERE report_id = ?1",
                    [report_id],
                ),
            }
        }
        AddressChange::Publish { report_id, public } => {
            let draft = marking(db, by, *report_id)?;
            if *public {
                if !has(db, by, Permission::System)? {
                    return Err(refused());
                }
                let report = opened(&draft).ok_or_else(refused)?;
                if let Some(why) = not_public(&report) {
                    return Err(told(ReportRefusal::NotPublic(why)));
                }
            }
            db.execute(
                "UPDATE report_addresses SET public_by = ?2 WHERE report_id = ?1",
                params![report_id, public.then_some(by.0)],
            )
        }
        AddressChange::NewKey(key) => {
            if !runs(db, by)? {
                return Err(refused());
            }
            new_key(db, by, key)?;
            Ok(1)
        }
        AddressChange::DeleteKey { key, name } => db.execute(
            "DELETE FROM report_keys WHERE id = ?1 AND staff_id = ?2 AND name = ?3",
            params![key.0, by.0, name],
        ),
    };
    if changed.map_err(StoreError::from)? == 1 {
        Ok(WriteOutput::ReportLibraryChanged)
    } else {
        Err(refused())
    }
}

/// The last revision of a report of the institution that this account changes and that the
/// engine reads.
fn marking(
    db: &Connection,
    by: StaffId,
    report: i64,
) -> Result<Draft, CommandFailed<WriteRefusal>> {
    if !of_institution(db, report).map_err(|_| refused())? {
        return Err(refused());
    }
    let studio = sharing::rights(db, by).map_err(StoreError::from)?;
    let draft = load(db, by, report, None, false).map_err(StoreError::from)?;
    (draft.filter(|draft| studio.is_some() && draft.mode == "blocks")).ok_or_else(refused)
}

fn has(
    db: &Connection,
    account: StaffId,
    permission: Permission,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let standing = standing(db, account.0)?;
    Ok(matches!(standing, Standing::Active(granted) if granted.contains(&permission)))
}

fn runs(db: &Connection, account: StaffId) -> Result<bool, StoreError> {
    let standing = standing(db, account.0)?;
    Ok(matches!(standing, Standing::Active(granted) if runs_with(&granted)))
}

fn runs_with(granted: &BTreeSet<Permission>) -> bool {
    granted.contains(&Permission::StaffInterface) && may_run(granted)
}

fn new_key(db: &Connection, by: StaffId, key: &NewKey) -> Result<(), CommandFailed<WriteRefusal>> {
    let made_on = key.made_on.to_string();
    // One that ended takes no place.
    db.execute(
        "DELETE FROM report_keys WHERE staff_id = ?1 AND until <= ?2",
        params![by.0, made_on],
    )
    .map_err(StoreError::from)?;
    let keys: i64 = db
        .query_row(
            "SELECT count(*) FROM report_keys WHERE staff_id = ?1",
            [by.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if count(keys) >= MOST_KEYS as u64 {
        return Err(told(ReportRefusal::ManyKeys { most: MOST_KEYS }));
    }
    db.execute(
        "INSERT INTO report_keys (staff_id, name, key_hash, made_on, until)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![by.0, key.name, key.key_hash, made_on, key.until.to_string()],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

fn day(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Date>> {
    let day: Option<String> = row.get(at)?;
    day.map(|day| {
        day.parse().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                at,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    })
    .transpose()
}

fn needed(day: Option<Date>) -> rusqlite::Result<Date> {
    day.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

fn keys(db: &Connection, account: StaffId, today: Date) -> rusqlite::Result<Vec<ReportKey>> {
    db.prepare_cached(
        "SELECT id, name, made_on, until, last_run_on FROM report_keys
         WHERE staff_id = ?1 AND until > ?2 ORDER BY id DESC",
    )?
    .query_map(params![account.0, today.to_string()], |row| {
        Ok(ReportKey {
            id: KeyId(row.get(0)?),
            name: row.get(1)?,
            made_on: needed(day(row, 2)?)?,
            until: needed(day(row, 3)?)?,
            last_run_on: day(row, 4)?,
        })
    })?
    .collect()
}

/// A report that answers, for the account with a key or for anybody.
fn addressed(
    db: &Connection,
    report: i64,
    caller: Option<StaffId>,
) -> Result<Option<Addressed>, StoreError> {
    let marked: Option<(i64, Option<i64>)> = db
        .query_row(
            "SELECT a.minutes, a.public_by FROM report_addresses a
             JOIN report_definitions d ON d.id = a.report_id
             WHERE a.report_id = ?1 AND d.owner IS NULL",
            [report],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((minutes, public_by)) = marked else {
        return Ok(None);
    };
    let Some(validity) = Validity::of_minutes(minutes) else {
        return Ok(None);
    };
    let operator = match (caller, public_by) {
        (Some(caller), _) => caller,
        (None, Some(administrator)) => StaffId(administrator),
        (None, None) => return Ok(None),
    };
    let Standing::Active(permissions) = standing(db, operator.0)? else {
        return Ok(None);
    };
    if !runs_with(&permissions) {
        return Ok(None);
    }
    let Some(draft) = body_of(db, report)? else {
        return Ok(None);
    };
    if caller.is_none() {
        // The last revision may read what the marked one did not.
        let public = opened(&draft).is_some_and(|report| not_public(&report).is_none());
        if !permissions.contains(&Permission::System) || !public {
            return Ok(None);
        }
    }
    Ok(Some(Addressed {
        operator,
        permissions,
        draft,
        validity,
    }))
}

/// The report as it is checked, without the words that one of version 1 shows.
fn opened(draft: &Draft) -> Option<definition::Checked> {
    definition::open_in(&draft.body, &|_| None).ok()
}

/// The last revision of a report of the institution made of blocks.
fn body_of(db: &Connection, report: i64) -> rusqlite::Result<Option<Draft>> {
    db.query_row(
        "SELECT d.name, r.revision, r.body FROM report_definitions d
         JOIN report_revisions r ON r.report_id = d.id
         WHERE d.id = ?1 AND r.mode = 'blocks'
           AND r.revision = (SELECT max(revision) FROM report_revisions WHERE report_id = ?1)",
        [report],
        |row| {
            Ok(Draft {
                id: report,
                name: row.get(0)?,
                revision: row.get(1)?,
                mode: "blocks".to_owned(),
                body: row.get(2)?,
            })
        },
    )
    .optional()
}

impl ReportAddresses for ElzevirStore {
    fn marked(&self, report_id: i64) -> Result<Option<Marked>, ReportError> {
        let marked: Option<(i64, Option<String>)> = self
            .readers()
            .read(|db| {
                db.query_row(
                    "SELECT a.minutes, s.login FROM report_addresses a
                     LEFT JOIN staff_accounts s ON s.id = a.public_by WHERE a.report_id = ?1",
                    [report_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
            })
            .map_err(failed)?;
        Ok(marked.and_then(|(minutes, public_by)| {
            Validity::of_minutes(minutes).map(|validity| Marked {
                validity,
                public_by,
            })
        }))
    }

    fn report_keys(&self, account: StaffId, today: Date) -> Result<Vec<ReportKey>, ReportError> {
        self.readers()
            .read(|db| keys(db, account, today))
            .map_err(failed)
    }

    fn key_of(&self, key_hash: &str, today: Date) -> Result<Option<(KeyId, StaffId)>, ReportError> {
        self.readers()
            .read(|db| {
                let key = db
                    .prepare_cached(
                        "SELECT id, staff_id FROM report_keys WHERE key_hash = ?1 AND until > ?2",
                    )?
                    .query_row(params![key_hash, today.to_string()], |row| {
                        Ok((KeyId(row.get(0)?), StaffId(row.get(1)?)))
                    })
                    .optional()?;
                match key {
                    Some((key, account)) if runs(db, account)? => Ok(Some((key, account))),
                    _ => Ok::<_, StoreError>(None),
                }
            })
            .map_err(failed)
    }

    fn addressed(
        &self,
        report_id: i64,
        caller: Option<StaffId>,
    ) -> Result<Option<Addressed>, ReportError> {
        self.readers()
            .read(|db| addressed(db, report_id, caller))
            .map_err(failed)
    }

    fn kept_answer(
        &self,
        addressed: &Addressed,
        asked: &str,
        since: Timestamp,
        today: Date,
    ) -> Result<Option<KeptPage>, OpenError> {
        let unavailable = |error: StoreError| OpenError::Unavailable(error.to_string());
        let mut reader = self.readers().export_reader().map_err(unavailable)?;
        let policy = crate::policy::circulation_policy(&reader, &self.circulation)
            .map_err(|error| OpenError::Unavailable(error.to_string()))?;
        let periods = kept::Periods::of(&policy);
        let lines = (0, MOST_LINES as u64);
        kept::answer(
            &mut reader,
            addressed,
            (asked, since),
            periods,
            today,
            lines,
        )
    }

    fn change_address(&self, by: StaffId, change: AddressChange) -> Result<(), PreviewError> {
        let command = WriteCommand::ChangeReportAddress(by, change);
        self.change_reports(by, command).map(|_| ())
    }
}
