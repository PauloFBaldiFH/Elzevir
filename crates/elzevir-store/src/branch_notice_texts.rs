// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of notices a branch has of its own (docs/specs/circulation/notices.md, items 56
//! and 57).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::language::Language;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, checked_short_text, checked_text};
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};

use crate::{CommandFailed, StoreError, notice_languages};

type Failed = CommandFailed<WriteRefusal>;

/// A notice, the branch it is written for and the language it is written in.
type Scope = (NoticeTextKind, Option<BranchId>, Option<Language>);

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn refused(refusal: CirculationRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Circulation(refusal))
}

/// How a language is stored: empty for the library's own.
fn tag(language: Option<Language>) -> &'static str {
    language.map_or("", Language::tag)
}

/// Whether the branch is there and may have a text for the notice.
fn check_branch(
    connection: &Connection,
    kind: NoticeTextKind,
    branch: BranchId,
) -> Result<(), Failed> {
    let there = crate::holds::branches(connection).map_err(storage)?;
    if kind.of_a_branch() && there.contains(&branch) {
        Ok(())
    } else {
        Err(refused(CirculationRefusal::UnknownBranch))
    }
}

/// Applies `circ.set_notice_text`: the text of a notice in a branch, or of the library when
/// none is named; no text removes it.
///
/// Koha: `tools/letter.pl` (`letter.branchcode`).
pub(crate) fn set_text(
    connection: &Connection,
    (kind, branch, language): Scope,
    text: Option<&NoticeText>,
) -> Result<WriteOutput, Failed> {
    let Some(branch) = branch else {
        return notice_languages::set_text(connection, (kind, language), text);
    };
    check_branch(connection, kind, branch)?;
    let text = text
        .map(|text| checked_text(kind, text))
        .transpose()
        .map_err(|error| refused(error.into()))?;
    let at = params![branch.0, kind.as_str(), tag(language)];
    connection
        .execute(
            "DELETE FROM branch_notice_texts
             WHERE branch_id = ?1 AND kind = ?2 AND language = ?3",
            at,
        )
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO branch_notice_texts (branch_id, kind, language, subject, body)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    branch.0,
                    kind.as_str(),
                    tag(language),
                    text.subject,
                    text.body
                ],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// Applies `circ.set_short_notice_text`, the same for the phone.
pub(crate) fn set_short_text(
    connection: &Connection,
    (kind, branch, language): Scope,
    text: Option<&str>,
) -> Result<WriteOutput, Failed> {
    let Some(branch) = branch else {
        return notice_languages::set_short_text(connection, (kind, language), text);
    };
    check_branch(connection, kind, branch)?;
    let text = text
        .map(|text| checked_short_text(kind, text))
        .transpose()
        .map_err(|error| refused(error.into()))?;
    let at = params![branch.0, kind.as_str(), tag(language)];
    connection
        .execute(
            "DELETE FROM branch_notice_short_texts
             WHERE branch_id = ?1 AND kind = ?2 AND language = ?3",
            at,
        )
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO branch_notice_short_texts (branch_id, kind, language, body)
                 VALUES (?1, ?2, ?3, ?4)",
                params![branch.0, kind.as_str(), tag(language), text],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// The branch, the language and the notice of a stored text.
fn written(row: &Row<'_>) -> rusqlite::Result<(BranchId, Option<Language>, NoticeTextKind)> {
    let (language, kind): (String, String) = (row.get(1)?, row.get(2)?);
    let unknown = |column, what: &str| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, what.into())
    };
    let language = if language.is_empty() {
        None
    } else {
        Some(Language::from_tag(&language).ok_or_else(|| unknown(1, "no such language"))?)
    };
    let kind = NoticeTextKind::from_name(&kind).ok_or_else(|| unknown(2, "no such kind"))?;
    Ok((BranchId(row.get(0)?), language, kind))
}

/// A text of a branch, in a language or in the library's own, for a notice.
type OfABranch<T> = (BranchId, Option<Language>, NoticeTextKind, T);

/// The texts of every branch, for the notices screen.
pub(crate) fn texts(connection: &Connection) -> rusqlite::Result<Vec<OfABranch<NoticeText>>> {
    connection
        .prepare(
            "SELECT branch_id, language, kind, subject, body FROM branch_notice_texts
             ORDER BY branch_id, kind, language",
        )?
        .query_map([], |row| {
            let (branch, language, kind) = written(row)?;
            let text = NoticeText {
                subject: row.get(3)?,
                body: row.get(4)?,
            };
            Ok((branch, language, kind, text))
        })?
        .collect()
}

/// The short texts of every branch, for the notices screen.
pub(crate) fn short_texts(connection: &Connection) -> rusqlite::Result<Vec<OfABranch<String>>> {
    connection
        .prepare(
            "SELECT branch_id, language, kind, body FROM branch_notice_short_texts
             ORDER BY branch_id, kind, language",
        )?
        .query_map([], |row| {
            let (branch, language, kind) = written(row)?;
            Ok((branch, language, kind, row.get(3)?))
        })?
        .collect()
}
