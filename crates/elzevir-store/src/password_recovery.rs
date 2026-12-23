// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's link to choose a new password, on SQLite: writes in the writer, reads through
//! the pool (docs/specs/opac/patron-account.md, items 28 to 34), and the signed-in patron
//! changing their own password (items 59 to 63).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::own_password::{OwnPassword, OwnPasswords};
use elzevir_app::password_recovery::{
    LINK_LIFE, PasswordRecoveries, RecoveryCommand, RecoveryKey, RecoveryLink, RecoveryOutput,
    RecoveryTarget,
};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_domain::patron::{Cpf, PatronId};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// Applies one recovery write inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &RecoveryCommand,
) -> Result<PatronOutput, Failed> {
    let output = match command {
        RecoveryCommand::Start {
            patron,
            key_hash,
            at,
        } => start(connection, *patron, key_hash, *at)?,
        RecoveryCommand::Finish {
            key_hash,
            password_hash,
            at,
        } => RecoveryOutput::Finished(finish(connection, key_hash, password_hash, *at)?),
        RecoveryCommand::Withdraw { key_hash } => {
            connection
                .execute(
                    "DELETE FROM patron_password_recovery WHERE key_hash = ?1",
                    [key_hash],
                )
                .map_err(StoreError::from)?;
            RecoveryOutput::Withdrawn
        }
    };
    Ok(PatronOutput::Recovery(output))
}

/// A new link in place of the patron's earlier one (item 30).
fn start(
    connection: &Connection,
    patron: PatronId,
    key_hash: &str,
    at: Timestamp,
) -> Result<RecoveryOutput, Failed> {
    let known = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    if known.is_none() {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    let until = at
        .saturating_add(LINK_LIFE)
        .map_err(|_| refused(PatronRefusal::UnknownPatron))?;
    connection
        .execute(
            "INSERT INTO patron_password_recovery (patron_id, key_hash, asked_at, valid_until)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (patron_id) DO UPDATE SET key_hash = excluded.key_hash,
                 asked_at = excluded.asked_at, valid_until = excluded.valid_until",
            params![patron.0, key_hash, at.as_second(), until.as_second()],
        )
        .map_err(StoreError::from)?;
    Ok(RecoveryOutput::Started)
}

/// The new password for the patron of a working key, which then stops working (items 32
/// and 33); `None` for a key that does not work. Links past their time go as well.
fn finish(
    connection: &Connection,
    key_hash: &str,
    password_hash: &str,
    at: Timestamp,
) -> Result<Option<PatronId>, Failed> {
    let patron: Option<i64> = connection
        .query_row(
            "SELECT patron_id FROM patron_password_recovery
             WHERE key_hash = ?1 AND valid_until > ?2",
            params![key_hash, at.as_second()],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    connection
        .execute(
            "DELETE FROM patron_password_recovery WHERE key_hash = ?1 OR valid_until <= ?2",
            params![key_hash, at.as_second()],
        )
        .map_err(StoreError::from)?;
    let Some(patron) = patron else {
        return Ok(None);
    };
    let changed = connection
        .execute(
            "UPDATE patrons SET password_hash = ?1, password_set_by_staff = 0
              WHERE id = ?2 AND anonymized_at IS NULL",
            params![password_hash, patron],
        )
        .map_err(StoreError::from)?;
    Ok((changed == 1).then_some(PatronId(patron)))
}

fn unavailable(error: impl std::fmt::Display) -> PatronAccountError {
    PatronAccountError(error.to_string())
}

/// A stored time; a malformed one is a storage failure, never a guess.
fn moment(seconds: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_second(seconds)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

impl PasswordRecoveries for ElzevirStore {
    fn targets(&self, key: &RecoveryKey) -> Result<Vec<RecoveryTarget>, PatronAccountError> {
        // Neither follows the choice of the notices' address (patrons.md, item 79).
        const BY_CARD: &str = "SELECT p.id, p.cardnumber,
                    coalesce(nullif(trim(p.email), ''), p.second_email), r.asked_at
             FROM patrons p
             LEFT JOIN patron_password_recovery r ON r.patron_id = p.id
             WHERE p.cardnumber = ?1 AND p.anonymized_at IS NULL ORDER BY p.id LIMIT 3";
        // Koha compares the address without case (`opac-password-recovery.pl`).
        const BY_EMAIL: &str = "SELECT p.id, p.cardnumber,
                    iif(lower(trim(p.email)) = ?1, p.email, p.second_email), r.asked_at
             FROM patrons p
             LEFT JOIN patron_password_recovery r ON r.patron_id = p.id
             WHERE (lower(trim(p.email)) = ?1 OR lower(trim(p.second_email)) = ?1)
               AND p.anonymized_at IS NULL ORDER BY p.id LIMIT 3";
        let (query, text) = match key {
            RecoveryKey::Card(card) => (BY_CARD, card),
            RecoveryKey::Email(email) => (BY_EMAIL, email),
        };
        self.readers()
            .read(|c| {
                let mut statement = c.prepare(query)?;
                let rows = statement.query_map([text], |row| {
                    Ok(RecoveryTarget {
                        id: PatronId(row.get(0)?),
                        cardnumber: row.get(1)?,
                        email: row.get(2)?,
                        asked_at: row.get::<_, Option<i64>>(3)?.map(moment).transpose()?,
                    })
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(unavailable)
    }

    fn link(
        &self,
        key_hash: &str,
        now: Timestamp,
    ) -> Result<Option<RecoveryLink>, PatronAccountError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT p.id, p.cardnumber, p.cpf FROM patron_password_recovery r
                     JOIN patrons p ON p.id = r.patron_id
                     WHERE r.key_hash = ?1 AND r.valid_until > ?2 AND p.anonymized_at IS NULL",
                    params![key_hash, now.as_second()],
                    |row| {
                        let cpf: Option<String> = row.get(2)?;
                        Ok(RecoveryLink {
                            patron: PatronId(row.get(0)?),
                            cardnumber: row.get(1)?,
                            cpf: cpf.as_deref().and_then(|digits| Cpf::parse(digits).ok()),
                        })
                    },
                )
                .optional()
            })
            .map_err(unavailable)
    }

    fn apply(&self, command: RecoveryCommand) -> Result<RecoveryOutput, PatronAccountError> {
        // The patron acts, not a staff member (item 33).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::Recovery(command)))
            .map_err(unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::Recovery(output))) => Ok(output),
            Ok(_) => Err(unavailable("unexpected answer")),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}

impl OwnPasswords for ElzevirStore {
    fn own_password(&self, id: PatronId) -> Result<Option<OwnPassword>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let asks = crate::policy::circulation_policy(c, &self.circulation)?
                    .change_staff_password()
                    .value;
                c.query_row(
                    "SELECT cardnumber, cpf, password_hash, password_set_by_staff FROM patrons
                     WHERE id = ?1 AND anonymized_at IS NULL",
                    params![id.0],
                    |row| {
                        let cpf: Option<String> = row.get(1)?;
                        Ok(OwnPassword {
                            cardnumber: row.get(0)?,
                            cpf: cpf.as_deref().and_then(|digits| Cpf::parse(digits).ok()),
                            password_hash: row.get(2)?,
                            must_change: asks && row.get(3)?,
                        })
                    },
                )
                .optional()
            })
            .map_err(unavailable)
    }

    fn change_own_password(
        &self,
        id: PatronId,
        password_hash: String,
        replaces: String,
    ) -> Result<bool, PatronAccountError> {
        // The patron acts, not a staff member (patron-account.md, item 62).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::ChangeOwnPassword {
                patron: id,
                password_hash,
                replaces,
            }))
            .map_err(unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::PasswordSet(_))) => Ok(true),
            Ok(_) => Err(unavailable("unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(
                PatronRefusal::Stale | PatronRefusal::UnknownPatron,
            ))) => Ok(false),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
