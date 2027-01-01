// SPDX-License-Identifier: GPL-3.0-or-later
//! The embargo and the licence of a deposit in the database
//! (docs/specs/repository/academic-output.md, sections 2 and 3).
use elzevir_app::repository as r;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{MetadataStore, db};

/// Adds the licence of a deposit (item 10).
pub(crate) fn add_licence(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "repo_deposits",
        &[(
            "licence",
            "ALTER TABLE repo_deposits ADD COLUMN licence TEXT
               CHECK (length(licence) BETWEEN 1 AND 40)",
        )],
    )
}

/// The embargo of `deposit`.
pub(super) fn of(c: &Connection, deposit: r::DepositId) -> r::Result<Option<r::Embargo>> {
    type Row = (String, String, Option<String>, bool);
    let row: Option<Row> = c
        .prepare_cached(
            "SELECT last_day, reason, words, shows_record FROM repo_embargoes
             WHERE deposit_id = ?1",
        )
        .map_err(db)?
        .query_row([deposit.0.to_be_bytes()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()
        .map_err(db)?;
    let Some((last_day, reason, words, shows_record)) = row else {
        return Ok(None);
    };
    // A row that cannot be read keeps the deposit closed: the whole reading fails.
    let unreadable = |_| r::RepositoryError::Unavailable;
    let words = words.as_deref().map(r::EmbargoWords::parse).transpose();
    Ok(Some(r::Embargo {
        last_day: last_day
            .parse()
            .map_err(|_| r::RepositoryError::Unavailable)?,
        reason: r::EmbargoReason::read(&reason, words.map_err(unreadable)?.flatten())
            .map_err(unreadable)?,
        shows_record,
    }))
}

/// Whether somebody hid the record of `deposit` by hand, whatever its embargo does.
fn hidden_by_hand(c: &Connection, deposit: [u8; 16]) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT coalesce((SELECT e.was_hidden FROM repo_embargoes e
                          WHERE e.deposit_id = d.id AND e.shows_record = 0), i.opac_hidden)
         FROM repo_deposits d JOIN instances i ON i.id = d.instance_id WHERE d.id = ?1",
        [deposit],
        |row| row.get(0),
    )
}

/// Hides or shows the record of `deposit`, as a new version of it.
fn hide(c: &Connection, deposit: [u8; 16], hidden: bool) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE instances SET opac_hidden = ?2, row_version = row_version + 1
         WHERE id = (SELECT instance_id FROM repo_deposits WHERE id = ?1)
           AND opac_hidden <> ?2",
        params![deposit, hidden],
    )?;
    Ok(())
}

/// Writes `embargo` over the one there is, and hides the record unless it is to show.
pub(super) fn set(
    c: &Connection,
    deposit: r::DepositId,
    embargo: &r::Embargo,
) -> rusqlite::Result<()> {
    let key = deposit.0.to_be_bytes();
    let was_hidden = hidden_by_hand(c, key)?;
    c.execute(
        "INSERT OR REPLACE INTO repo_embargoes
             (deposit_id, last_day, reason, words, shows_record, was_hidden)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            key,
            embargo.last_day.to_string(),
            embargo.reason.code(),
            embargo.reason.words().map(r::EmbargoWords::as_str),
            embargo.shows_record,
            was_hidden,
        ],
    )?;
    hide(c, key, was_hidden || !embargo.shows_record)
}

/// Takes the embargo of `deposit` away, and leaves its record as it was before.
pub(super) fn take_away(c: &Connection, deposit: r::DepositId) -> rusqlite::Result<()> {
    let key = deposit.0.to_be_bytes();
    let was_hidden = hidden_by_hand(c, key)?;
    c.execute("DELETE FROM repo_embargoes WHERE deposit_id = ?1", [key])?;
    hide(c, key, was_hidden)
}

impl MetadataStore {
    /// The deposits whose embargo had its last day before `today`, the oldest first.
    ///
    /// # Errors
    /// Read failure.
    pub fn embargoes_over(&self, today: Date) -> r::Result<Vec<r::DepositId>> {
        self.0.readers().read(|c| {
            let mut query = c
                .prepare_cached(
                    "SELECT deposit_id FROM repo_embargoes WHERE last_day < ?1
                     ORDER BY last_day, deposit_id",
                )
                .map_err(db)?;
            let rows = query
                .query_map([today.to_string()], |row| row.get::<_, [u8; 16]>(0))
                .map_err(db)?;
            rows.map(|row| row.map(|key| r::DepositId(u128::from_be_bytes(key))))
                .collect::<rusqlite::Result<_>>()
                .map_err(db)
        })
    }
}

/// The day after the last one of the embargo of `instance`, while its record shows without
/// the work.
pub(crate) fn opens_on(c: &Connection, instance: r::InstanceId) -> r::Result<Option<Date>> {
    let last_day: Option<String> = c
        .prepare_cached(
            "SELECT e.last_day FROM repo_embargoes e
             JOIN repo_deposits d ON d.id = e.deposit_id
             JOIN instances i ON i.id = d.instance_id
             WHERE d.instance_id = ?1 AND e.shows_record = 1 AND i.opac_hidden = 0",
        )
        .map_err(db)?
        .query_row([instance.0], |row| row.get(0))
        .optional()
        .map_err(db)?;
    last_day
        .map(|day| day.parse::<Date>().and_then(Date::tomorrow))
        .transpose()
        .map_err(|_| r::RepositoryError::Unavailable)
}

impl crate::ReadPool {
    /// The day the work of `instance` opens, while an embargo shows its record without it.
    ///
    /// # Errors
    /// Read failure.
    pub fn embargoed_until(&self, instance: r::InstanceId) -> r::Result<Option<Date>> {
        self.read(|c| opens_on(c, instance))
    }
}
