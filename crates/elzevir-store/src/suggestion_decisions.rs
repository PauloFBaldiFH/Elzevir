// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader's notice of the library's decision on a purchase suggestion
//! (docs/specs/acquisitions/suggestions.md, item 24).

use elzevir_app::notices::SuggestionHold;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::suggestion::SuggestionDecision;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// What the notice says of the suggestion, as it is when queued.
struct Suggested {
    patron: PatronId,
    branch: i64,
    title: String,
    author: Option<String>,
    reason: Option<String>,
}

/// The suggestion's reader, branch (the reader's own when the suggestion has none), title,
/// author and the staff's reason; `None` without a reader.
fn suggested(connection: &Connection, id: SuggestionId) -> rusqlite::Result<Option<Suggested>> {
    connection
        .query_row(
            "SELECT s.patron_id, coalesce(s.branch_id, p.branch_id), s.title, s.author,
                    s.staff_reason
             FROM suggestions s JOIN patrons p ON p.id = s.patron_id
             WHERE s.id = ?1",
            [id.0],
            |row| {
                Ok(Suggested {
                    patron: PatronId(row.get(0)?),
                    branch: row.get(1)?,
                    title: row.get(2)?,
                    author: row.get(3)?,
                    reason: row
                        .get::<_, Option<String>>(4)?
                        .filter(|reason| !reason.trim().is_empty()),
                })
            },
        )
        .optional()
}

/// Queues the notice of `decision` on suggestion `id` to the reader who suggested it, by
/// each transport of the reader's "purchase suggestion" message; a reader without the
/// address or number gets it as failed. Nothing goes without a reader or that message.
/// `hold` is what it says about the reader's hold (item 24a).
///
/// Koha: `C4::Suggestions::ModSuggestion`, which queues the letter named after the new
/// status by e-mail.
pub(crate) fn queue_decision_notice(
    connection: &Connection,
    id: SuggestionId,
    (decision, hold): (SuggestionDecision, Option<SuggestionHold>),
    at: &Zoned,
) -> rusqlite::Result<()> {
    let Some(suggested) = suggested(connection, id)? else {
        return Ok(());
    };
    let wanted: Option<(bool, bool)> = connection
        .query_row(
            "SELECT email, sms FROM due_notice_preferences
             WHERE patron_id = ?1 AND kind = 'SUGGESTION'",
            [suggested.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((email, sms)) = wanted else {
        return Ok(());
    };
    let kind = NoticeTextKind::Suggestion(decision).as_str();
    for (transport, to) in destinations(connection, suggested.patron, Transports { email, sms })? {
        let notice = NewNotice {
            patron: suggested.patron,
            kind,
            branch: suggested.branch,
            transport,
            to: to.as_deref(),
        };
        let notice = insert_notice(connection, &notice, at)?;
        connection.execute(
            "INSERT INTO notice_suggestions (notice_id, title, author, reason, hold)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                notice,
                suggested.title,
                suggested.author,
                suggested.reason,
                hold.map(SuggestionHold::as_str)
            ],
        )?;
    }
    Ok(())
}

/// Migration 274: what a decision notice says about the reader's hold (item 24a), added
/// when the table lacks it, so that a step run again changes nothing.
pub(crate) fn add_hold_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('notice_suggestions')
                         WHERE name = 'hold')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE notice_suggestions ADD COLUMN hold TEXT
             CHECK (hold IN ('offered', 'placed'))",
    )
}
