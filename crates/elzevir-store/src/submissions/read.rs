// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the works authors sent.

use elzevir_app::repository::{ObjectHash, ObjectInfo};
use elzevir_app::submissions::{
    AuthorStanding, Declared, SendBar, SentFile, SentRole, SentWork, Submission, SubmissionFileId,
    SubmissionId, SubmissionState,
};
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

const COLUMNS: &str = "SELECT id, row_version, state, work, changed_at, sent_on, declaration,
                              declared_at
                       FROM submissions";

/// How the role of a file is written.
pub(super) const fn role_code(role: SentRole) -> &'static str {
    match role {
        SentRole::Main => "main",
        SentRole::Supplement => "supplement",
    }
}

pub(super) fn unreadable(
    column: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
}

pub(super) fn moment(row: &Row<'_>, column: usize) -> rusqlite::Result<Timestamp> {
    Timestamp::from_second(row.get(column)?).map_err(|error| unreadable(column, error))
}

/// A work without its files.
fn work(row: &Row<'_>) -> rusqlite::Result<Submission> {
    let state: String = row.get(2)?;
    let written: String = row.get(3)?;
    let sent_on: Option<String> = row.get(5)?;
    let declaration: Option<String> = row.get(6)?;
    Ok(Submission {
        id: SubmissionId(row.get(0)?),
        version: row.get(1)?,
        state: SubmissionState::from_code(&state).ok_or(rusqlite::Error::InvalidQuery)?,
        work: serde_json::from_str::<SentWork>(&written).map_err(|error| unreadable(3, error))?,
        files: Vec::new(),
        changed_at: moment(row, 4)?,
        sent_on: sent_on
            .map(|day| day.parse().map_err(|error| unreadable(5, error)))
            .transpose()?,
        declared: declaration
            .map(|text| {
                Ok::<_, rusqlite::Error>(Declared {
                    text,
                    at: moment(row, 7)?,
                })
            })
            .transpose()?,
    })
}

fn files(c: &Connection, id: SubmissionId) -> rusqlite::Result<Vec<SentFile>> {
    c.prepare_cached(
        "SELECT f.id, f.role, f.name, f.media_type, f.object_hash, o.bytes
         FROM submission_files f JOIN repo_objects o ON o.sha256 = f.object_hash
         WHERE f.submission_id = ?1 ORDER BY f.role <> 'main', f.id",
    )?
    .query_map([id.0], |row| {
        let role: String = row.get(1)?;
        Ok(SentFile {
            id: SubmissionFileId(row.get(0)?),
            role: if role == "main" {
                SentRole::Main
            } else {
                SentRole::Supplement
            },
            name: row.get(2)?,
            media_type: row.get(3)?,
            object: ObjectInfo {
                hash: ObjectHash(row.get(4)?),
                bytes: u64::try_from(row.get::<_, i64>(5)?)
                    .map_err(|error| unreadable(5, error))?,
            },
        })
    })?
    .collect()
}

/// The works of `patron`, the last changed first.
pub(super) fn all(c: &Connection, patron: PatronId) -> rusqlite::Result<Vec<Submission>> {
    let mut found = c
        .prepare_cached(&format!(
            "{COLUMNS} WHERE patron_id = ?1 ORDER BY changed_at DESC, id DESC"
        ))?
        .query_map([patron.0], work)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for one in &mut found {
        one.files = files(c, one.id)?;
    }
    Ok(found)
}

/// The work `id`, when it is of `patron`.
pub(super) fn one(
    c: &Connection,
    patron: PatronId,
    id: SubmissionId,
) -> rusqlite::Result<Option<Submission>> {
    let found = c
        .prepare_cached(&format!("{COLUMNS} WHERE id = ?1 AND patron_id = ?2"))?
        .query_row(params![id.0, patron.0], work)
        .optional()?;
    found
        .map(|mut one| {
            one.files = files(c, one.id)?;
            Ok(one)
        })
        .transpose()
}

/// Where `patron` stands on `today` (item 14).
pub(super) fn standing(
    c: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Option<AuthorStanding>> {
    let found = c
        .prepare_cached(
            "SELECT p.surname || coalesce(', ' || nullif(trim(p.first_name), ''), ''), k.sends_works, p.expires
             FROM patrons p JOIN patron_categories k ON k.id = p.category_id
             WHERE p.id = ?1 AND p.anonymized_at IS NULL",
        )?
        .query_row([patron.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .optional()?;
    let Some((name, sends, expires)) = found else {
        return Ok(None);
    };
    let expires: Date = expires.parse().map_err(|error| unreadable(2, error))?;
    let bar = if !sends {
        Some(SendBar::Category)
    } else if expires < today {
        Some(SendBar::Expired(expires))
    } else if crate::restrictions::restricted(c, patron, today)?.is_some() {
        Some(SendBar::Restricted)
    } else {
        None
    };
    Ok(Some(AuthorStanding { name, bar }))
}
