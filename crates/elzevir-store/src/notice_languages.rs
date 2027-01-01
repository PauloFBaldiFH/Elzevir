// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of each patron's notices, and the library's texts in other languages than
//! its own (docs/specs/circulation/notice-language.md).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::language::Language;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, checked_short_text, checked_text};
use elzevir_domain::patron::PatronId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, StoreError, notices};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// The column of the migration, when `patrons` lacks it: a step run again changes nothing.
pub(crate) fn add_patron_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patrons')
                         WHERE name = 'notice_language')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE patrons ADD COLUMN notice_language TEXT CHECK (notice_language <> '')",
        )?;
    }
    Ok(())
}

/// Applies `patrons.set_notice_language` (item 1).
///
/// Koha: `borrowers.lang`, on the patron's form and in the OPAC's messaging preferences.
pub(crate) fn set_patron(
    connection: &Connection,
    patron: PatronId,
    language: Option<Language>,
) -> Result<PatronOutput, Failed> {
    let changed = connection
        .execute(
            "UPDATE patrons SET notice_language = ?2 WHERE id = ?1 AND anonymized_at IS NULL",
            params![patron.0, language.map(Language::tag)],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::UnknownPatron,
        )));
    }
    Ok(PatronOutput::NoticeLanguageSet(patron))
}

/// The languages the library offers now; none when it offers its own alone (item 2).
pub(crate) fn offered(connection: &Connection) -> rusqlite::Result<Vec<Language>> {
    let tags: Option<String> = connection
        .query_row(
            "SELECT opac_languages FROM appearance WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    Ok(tags
        .iter()
        .flat_map(|tags| tags.split(','))
        .filter_map(Language::from_tag)
        .collect())
}

/// Applies `circ.set_notice_text` with a language: the library's text of a notice in it, or
/// none (item 5).
///
/// Koha: `tools/letter.pl`, a tab per language while `TranslateNotices` is on.
pub(crate) fn set_text(
    connection: &Connection,
    (kind, language): (NoticeTextKind, Option<Language>),
    text: Option<&NoticeText>,
) -> Result<WriteOutput, Failed> {
    let Some(language) = language else {
        return notices::set_text(connection, kind, text.cloned());
    };
    let text = text
        .map(|text| checked_text(kind, text))
        .transpose()
        .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
    connection
        .execute(
            "DELETE FROM notice_text_translations WHERE kind = ?1 AND language = ?2",
            [kind.as_str(), language.tag()],
        )
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO notice_text_translations (kind, language, subject, body)
                 VALUES (?1, ?2, ?3, ?4)",
                params![kind.as_str(), language.tag(), text.subject, text.body],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// The language patron `patron` reads the library's messages in; `None` is the library's.
pub(crate) fn of_patron(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<Language>> {
    let tag: Option<String> = connection
        .query_row(
            "SELECT notice_language FROM patrons WHERE id = ?1",
            [patron.0],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    Ok(tag.and_then(|tag| Language::from_tag(&tag)))
}

/// Applies `circ.set_short_notice_text` with a language, for the phone (item 5).
pub(crate) fn set_short_text(
    connection: &Connection,
    (kind, language): (NoticeTextKind, Option<Language>),
    text: Option<&str>,
) -> Result<WriteOutput, Failed> {
    let Some(language) = language else {
        return notices::set_short_text(connection, kind, text);
    };
    let text = text
        .map(|text| checked_short_text(kind, text))
        .transpose()
        .map_err(|error| CommandFailed::Rejected(WriteRefusal::Circulation(error.into())))?;
    connection
        .execute(
            "DELETE FROM notice_short_text_translations WHERE kind = ?1 AND language = ?2",
            [kind.as_str(), language.tag()],
        )
        .map_err(storage)?;
    if let Some(text) = text {
        connection
            .execute(
                "INSERT INTO notice_short_text_translations (kind, language, body)
                 VALUES (?1, ?2, ?3)",
                params![kind.as_str(), language.tag(), text],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::NoticeTextSet))
}

/// The language and the notice of a stored text.
fn written(row: &Row<'_>) -> rusqlite::Result<(Language, NoticeTextKind)> {
    let (language, kind): (String, String) = (row.get(0)?, row.get(1)?);
    let unknown = |column, what: &str| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, what.into())
    };
    Ok((
        Language::from_tag(&language).ok_or_else(|| unknown(0, "no such language"))?,
        NoticeTextKind::from_name(&kind).ok_or_else(|| unknown(1, "no such kind"))?,
    ))
}

/// The library's texts in other languages than its own, for the notices screen.
pub(crate) fn texts(
    connection: &Connection,
) -> rusqlite::Result<Vec<(Language, NoticeTextKind, NoticeText)>> {
    connection
        .prepare(
            "SELECT language, kind, subject, body FROM notice_text_translations
             ORDER BY language, kind",
        )?
        .query_map([], |row| {
            let (language, kind) = written(row)?;
            let text = NoticeText {
                subject: row.get(2)?,
                body: row.get(3)?,
            };
            Ok((language, kind, text))
        })?
        .collect()
}

/// The library's short texts in other languages, for the notices screen.
pub(crate) fn short_texts(
    connection: &Connection,
) -> rusqlite::Result<Vec<(Language, NoticeTextKind, String)>> {
    connection
        .prepare(
            "SELECT language, kind, body FROM notice_short_text_translations
             ORDER BY language, kind",
        )?
        .query_map([], |row| {
            let (language, kind) = written(row)?;
            Ok((language, kind, row.get(2)?))
        })?
        .collect()
}
