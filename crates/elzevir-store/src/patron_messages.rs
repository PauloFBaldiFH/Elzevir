// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about and to a patron, on SQLite
//! (docs/specs/circulation/patron-messages.md).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::KohaMessage;
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patron_messages::{
    Audience, EARLIER_PAGE, EarlierMessages, MessageCommand, MessageEnd, PatronMessage,
    PatronMessageId, PatronMessages, checked_text,
};
use elzevir_app::patrons::{PatronCommand, PatronDeskError, PatronOutput, PatronRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::patrons::refused;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, ElzevirStore, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// A message with the names it shows; the callers add `WHERE` and the order.
const MESSAGES: &str = "SELECT m.id, m.audience, m.text, m.written_at,
            coalesce(a.login, m.author_name), b.name, m.ended_at, m.read, e.login
     FROM patron_messages m
     LEFT JOIN staff_accounts a ON a.id = m.author_id
     LEFT JOIN staff_accounts e ON e.id = m.ended_by
     LEFT JOIN branches b ON b.id = m.branch_id";

/// Runs the command inside the writer's transaction; `actor` is the staff account, `None`
/// for the patron.
pub(crate) fn apply(
    connection: &Connection,
    actor: Option<i64>,
    command: &MessageCommand,
) -> Result<PatronOutput, Failed> {
    match command {
        MessageCommand::Write {
            patron,
            audience,
            text,
            branch,
            at,
        } => write(
            connection,
            (*patron, *audience),
            text,
            (*branch, actor),
            *at,
        )?,
        MessageCommand::Close {
            patron,
            message,
            at,
        } => end(connection, (*patron, *message), actor, *at)?,
        MessageCommand::Read {
            patron,
            message,
            at,
        } => end(connection, (*patron, *message), None, *at)?,
    }
    Ok(PatronOutput::Message(command.patron()))
}

/// Item 2.
///
/// Koha: `circ/add_message.pl`, `cud-add_message`.
fn write(
    connection: &Connection,
    (patron, audience): (PatronId, Audience),
    text: &str,
    (branch, author): (Option<BranchId>, Option<i64>),
    at: Timestamp,
) -> Result<(), Failed> {
    let text = checked_text(text).map_err(refused)?;
    let written = connection
        .execute(
            "INSERT INTO patron_messages (patron_id, audience, text, branch_id, author_id,
                                          written_at)
             SELECT id, ?2, ?3, ?4, ?5, ?6 FROM patrons
             WHERE id = ?1 AND anonymized_at IS NULL",
            params![
                patron.0,
                audience.as_str(),
                text,
                branch.map(|branch| branch.0),
                author,
                at.as_second()
            ],
        )
        .map_err(StoreError::from)?;
    if written == 0 {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    Ok(())
}

/// Items 4 and 5: the message ends once, by the staff account `by` or, without one, read by
/// the patron, who only reaches the messages meant for them.
///
/// Koha: `circ/del_message.pl`, which deletes it, and `opac/opac-dismiss-message.pl`.
fn end(
    connection: &Connection,
    (patron, message): (PatronId, PatronMessageId),
    by: Option<i64>,
    at: Timestamp,
) -> Result<(), Failed> {
    let found: Option<(String, bool)> = connection
        .query_row(
            "SELECT audience, ended_at IS NOT NULL FROM patron_messages
             WHERE id = ?1 AND patron_id = ?2",
            [message.0, patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        Some((audience, _)) if by.is_none() && audience != Audience::Patron.as_str() => {
            return Err(refused(PatronRefusal::UnknownMessage));
        }
        None => return Err(refused(PatronRefusal::UnknownMessage)),
        Some((_, true)) => return Err(refused(PatronRefusal::MessageEnded)),
        Some((_, false)) => {}
    }
    connection
        .execute(
            "UPDATE patron_messages SET ended_at = ?2, ended_by = ?3, read = ?4 WHERE id = ?1",
            params![message.0, at.as_second(), by, by.is_none()],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Item 8: the patron's messages from Koha; how many.
pub(crate) fn migrate(
    connection: &Connection,
    patron: PatronId,
    messages: &[KohaMessage],
) -> Result<usize, StoreError> {
    for message in messages {
        let branch = message
            .branch
            .as_deref()
            .map(|code| by_code(connection, Coded::Branch, code))
            .transpose()?
            .flatten();
        connection.execute(
            "INSERT INTO patron_messages (patron_id, audience, text, branch_id, author_name,
                                          written_at, ended_at, read)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7 IS NOT NULL)",
            params![
                patron.0,
                message.audience.as_str(),
                message.text,
                branch,
                message.author,
                message.written_at.as_second(),
                message.read_at.map(Timestamp::as_second)
            ],
        )?;
    }
    Ok(messages.len())
}

fn message_of(row: &Row<'_>) -> rusqlite::Result<PatronMessage> {
    let moment = |index: usize, seconds: i64| {
        Timestamp::from_second(seconds).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, Box::new(error))
        })
    };
    let audience: String = row.get(1)?;
    let ended = row
        .get::<_, Option<i64>>(6)?
        .map(|seconds| moment(6, seconds))
        .transpose()?;
    let end = if row.get(7)? {
        MessageEnd::Read
    } else {
        MessageEnd::Staff(row.get(8)?)
    };
    Ok(PatronMessage {
        id: PatronMessageId(row.get(0)?),
        // The table's CHECK keeps the two names.
        audience: Audience::from_name(&audience).unwrap_or(Audience::Desk),
        text: row.get(2)?,
        written_at: moment(3, row.get(3)?)?,
        author: row.get(4)?,
        branch: row.get(5)?,
        ended: ended.map(|at| (at, end)),
    })
}

fn open(connection: &Connection, patron: PatronId) -> rusqlite::Result<Vec<PatronMessage>> {
    connection
        .prepare_cached(&format!(
            "{MESSAGES} WHERE m.patron_id = ?1 AND m.ended_at IS NULL
             ORDER BY m.written_at DESC, m.id DESC"
        ))?
        .query_map([patron.0], message_of)?
        .collect()
}

fn earlier(
    connection: &Connection,
    patron: PatronId,
    page: usize,
) -> rusqlite::Result<EarlierMessages> {
    let total: i64 = connection.query_row(
        "SELECT count(*) FROM patron_messages WHERE patron_id = ?1 AND ended_at IS NOT NULL",
        [patron.0],
        |row| row.get(0),
    )?;
    let total = usize::try_from(total).unwrap_or(0);
    let page = page.clamp(1, total.div_ceil(EARLIER_PAGE).max(1));
    let skipped = i64::try_from((page - 1) * EARLIER_PAGE).unwrap_or(i64::MAX);
    let messages = connection
        .prepare_cached(&format!(
            "{MESSAGES} WHERE m.patron_id = ?1 AND m.ended_at IS NOT NULL
             ORDER BY m.ended_at DESC, m.id DESC LIMIT ?2 OFFSET ?3"
        ))?
        .query_map(
            params![
                patron.0,
                i64::try_from(EARLIER_PAGE).unwrap_or(i64::MAX),
                skipped
            ],
            message_of,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(EarlierMessages {
        messages,
        total,
        page,
    })
}

impl PatronMessages for ElzevirStore {
    fn open_messages(&self, patron: PatronId) -> Result<Vec<PatronMessage>, PatronDeskError> {
        self.readers()
            .read(|connection| open(connection, patron))
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))
    }

    fn earlier_messages(
        &self,
        patron: PatronId,
        page: usize,
    ) -> Result<EarlierMessages, PatronDeskError> {
        self.readers()
            .read(|connection| earlier(connection, patron, page))
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))
    }

    fn read_message(
        &self,
        patron: PatronId,
        message: PatronMessageId,
        at: Timestamp,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        // The patron acts, not a staff member (item 4).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::Message(
                MessageCommand::Read {
                    patron,
                    message,
                    at,
                },
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::Message(_))) => Ok(Ok(())),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
