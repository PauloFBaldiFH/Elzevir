// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons' Telegram chats, linked by the bot
//! (docs/specs/circulation/message-preferences.md, items 25 to 27).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::notices::TelegramChange;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// Applies `circ.read_telegram`: each change in order, then the next message to read.
///
/// Koha Nexus: `KohaEasy::Messaging::telegram_poll`.
pub(crate) fn read_telegram(
    connection: &Connection,
    changes: &[TelegramChange],
    next_update: i64,
    at: &Zoned,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let mut linked = Vec::with_capacity(changes.len());
    for change in changes {
        let chat = match change {
            TelegramChange::Link { chat, .. } | TelegramChange::Unlink { chat } => *chat,
        };
        // A new contact takes the place of the chat's earlier links, as `/stop` does.
        connection
            .execute("DELETE FROM telegram_links WHERE chat_id = ?1", [chat])
            .map_err(storage)?;
        let count = match change {
            TelegramChange::Link { number, .. } => connection
                .execute(
                    "INSERT INTO telegram_links (patron_id, number, chat_id, linked_at)
                     SELECT id, mobile_number, ?2, ?3 FROM patrons
                     WHERE mobile_number = ?1 AND anonymized_at IS NULL
                     ON CONFLICT (patron_id) DO UPDATE
                         SET number = excluded.number, chat_id = excluded.chat_id,
                             linked_at = excluded.linked_at",
                    params![number.as_str(), chat, at.to_string()],
                )
                .map_err(storage)?,
            TelegramChange::Unlink { .. } => 0,
        };
        linked.push(count);
    }
    connection
        .execute(
            "INSERT INTO telegram_offset (id, next_update) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET next_update = max(next_update, excluded.next_update)",
            [next_update],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::TelegramRead {
        linked,
    }))
}

/// The first message the bot's next reading asks for; 0 before any.
pub(crate) fn next_update(connection: &Connection) -> rusqlite::Result<i64> {
    Ok(connection
        .query_row("SELECT next_update FROM telegram_offset", [], |row| {
            row.get(0)
        })
        .optional()?
        .unwrap_or(0))
}
