// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's `messages`: what the staff wrote about and to each patron
//! (docs/specs/circulation/patron-messages.md, item 8).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::dump::Table;
use super::{Row, number, text};
use crate::patron_messages::Audience;

/// Most characters of a message Koha has; its column holds more than any was typed with.
const MAX_KOHA_TEXT: usize = 65_535;

/// A message of a migrated patron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaMessage {
    /// `message_type`: `L` for the desk, `B` for the patron.
    pub audience: Audience,
    /// `message`. The audit log keeps the switch's whole command, and never this text
    /// (patron-messages.md, item 6).
    #[serde(default, skip_serializing)]
    pub text: String,
    /// `branchcode`, as Koha has it.
    pub branch: Option<String>,
    /// The name of `manager_id`.
    pub author: Option<String>,
    /// `message_date`.
    pub written_at: Timestamp,
    /// `patron_read_date`, of a message for the patron.
    pub read_at: Option<Timestamp>,
}

/// A `TIMESTAMP`, in UTC in the dump (`circulation::zoned_from_utc`).
fn moment(row: &Row, column: &str) -> Option<Timestamp> {
    text(row, column)?
        .parse::<DateTime>()
        .ok()?
        .to_zoned(TimeZone::UTC)
        .ok()
        .map(|at| at.timestamp())
}

/// The messages by `borrowernumber`, in Koha's order, and how many rows say nothing that
/// can be brought: no text, no type or no day.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>) -> (BTreeMap<u64, Vec<KohaMessage>>, usize) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut messages: BTreeMap<u64, Vec<KohaMessage>> = BTreeMap::new();
    let mut unreadable = 0;
    let written = rows(Table::Messages);
    if written.is_empty() {
        return (messages, 0);
    }
    let names: BTreeMap<String, String> = rows(Table::Borrowers)
        .iter()
        .filter_map(|row| {
            let name = [text(row, "firstname"), text(row, "surname")];
            let name = name.into_iter().flatten().collect::<Vec<_>>().join(" ");
            (!name.is_empty()).then_some((text(row, "borrowernumber")?, name))
        })
        .collect();
    for row in written {
        let audience = match text(row, "message_type").as_deref() {
            Some("L") => Some(Audience::Desk),
            Some("B") => Some(Audience::Patron),
            _ => None,
        };
        let said = text(row, "message")
            .map(|said| said.replace("\r\n", "\n"))
            .filter(|said| said.chars().count() <= MAX_KOHA_TEXT);
        let (Some(patron), Some(audience), Some(said), Some(written_at)) = (
            number(text(row, "borrowernumber").as_deref()),
            audience,
            said,
            moment(row, "message_date"),
        ) else {
            unreadable += 1;
            continue;
        };
        messages.entry(patron).or_default().push(KohaMessage {
            audience,
            text: said,
            branch: text(row, "branchcode"),
            author: text(row, "manager_id").and_then(|id| names.get(&id).cloned()),
            written_at,
            read_at: (audience == Audience::Patron)
                .then(|| moment(row, "patron_read_date"))
                .flatten(),
        });
    }
    (messages, unreadable)
}
