// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's catalog concerns that nobody solved, `tickets`, as the mistakes reported in the
//! records (docs/specs/opac/record-reports.md, items 19 to 21).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::dump::Table;
use super::{Row, number, text};
use crate::record_reports::{MAX_REPORT, checked_report};

/// A concern that waits. The audit log keeps its numbers alone: neither what the person
/// wrote nor who it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaTicket {
    /// `biblio_id`.
    pub biblionumber: u64,
    /// `title` and `body`.
    #[serde(skip)]
    pub text: String,
    /// `reporter_id`: Koha asks to sign in, so every concern has its patron.
    #[serde(skip)]
    pub patron: Option<u64>,
    /// `reported_date`.
    pub at: Timestamp,
}

/// The concerns of a Koha, and what was not brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaTickets {
    /// The ones that wait, the oldest first.
    pub open: Vec<KohaTicket>,
    /// How many were solved already.
    pub solved: usize,
    /// How many say nothing that can be brought: no record, no words or no day.
    pub unreadable: usize,
    /// Of the ones that wait, how many were longer than a report may be, and were cut.
    pub cut: usize,
}

/// What the writer did with them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaTicketsMigrated {
    /// Reports kept.
    pub kept: usize,
    /// Found again from an earlier switch.
    pub again: usize,
    /// Of a record that did not come.
    pub record_missing: usize,
}

/// Koha keeps a title and a body; a report is one text. A title that only starts the body
/// is not said twice.
fn words(row: &Row) -> Option<(String, bool)> {
    let title = text(row, "title").unwrap_or_default();
    let body = text(row, "body").unwrap_or_default();
    let (title, body) = (title.trim(), body.trim());
    let whole = if body.starts_with(title) {
        body.to_owned()
    } else if body.is_empty() {
        title.to_owned()
    } else {
        format!("{title}\n{body}")
    };
    let whole = whole.replace("\r\n", "\n");
    let cut: String = whole.chars().take(MAX_REPORT).collect();
    let shorter = cut.len() < whole.len();
    checked_report(&cut).ok().map(|text| (text, shorter))
}

/// A `TIMESTAMP`, in UTC in the dump.
fn moment(row: &Row, column: &str) -> Option<Timestamp> {
    let at = text(row, column)?.parse::<DateTime>().ok()?;
    Some(at.to_zoned(TimeZone::UTC).ok()?.timestamp())
}

pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>) -> KohaTickets {
    let mut read = KohaTickets::default();
    for row in tables.get(&Table::Tickets).map_or(&[][..], Vec::as_slice) {
        if text(row, "resolved_date").is_some() {
            read.solved += 1;
            continue;
        }
        let (Some(biblionumber), Some((words, cut)), Some(at)) = (
            number(text(row, "biblio_id").as_deref()),
            words(row),
            moment(row, "reported_date"),
        ) else {
            read.unreadable += 1;
            continue;
        };
        read.cut += usize::from(cut);
        read.open.push(KohaTicket {
            biblionumber,
            text: words,
            patron: number(text(row, "reporter_id").as_deref()).filter(|patron| *patron > 0),
            at,
        });
    }
    read.open.sort_by_key(|ticket| ticket.at);
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: [&str; 6]) -> Row {
        let names = [
            "biblio_id",
            "reporter_id",
            "reported_date",
            "title",
            "body",
            "resolved_date",
        ];
        names
            .into_iter()
            .zip(cells)
            .map(|(name, cell)| (name, (!cell.is_empty()).then(|| cell.as_bytes().to_vec())))
            .collect()
    }

    #[test]
    fn the_concerns_that_wait_come_as_one_text() {
        let day = "2026-05-02 10:00:00";
        let long = "x".repeat(MAX_REPORT + 1);
        let rows = vec![
            row([
                "7",
                "51",
                day,
                "Autor errado",
                "É outra pessoa.\r\nVeja a capa.",
                "",
            ]),
            row([
                "8",
                "0",
                "2026-05-01 10:00:00",
                "Assunto",
                "Assunto trocado",
                "",
            ]),
            row([
                "8",
                "51",
                day,
                "Resolvido",
                "Já foi.",
                "2026-05-03 08:00:00",
            ]),
            row(["9", "51", day, "Longo", &long, ""]),
            row(["", "51", day, "Sem registro", "O registro saiu.", ""]),
            row(["9", "51", day, "x", "", ""]),
        ];
        let read = read(&[(Table::Tickets, rows)].into());
        let open: Vec<_> = read
            .open
            .iter()
            .map(|one| (one.biblionumber, one.patron, one.text.as_str()))
            .collect();
        assert_eq!(open[0], (8, None, "Assunto trocado"));
        assert_eq!(
            open[1],
            (7, Some(51), "Autor errado\nÉ outra pessoa.\nVeja a capa.")
        );
        assert_eq!(read.open[2].text.chars().count(), MAX_REPORT);
        assert_eq!(
            (read.open.len(), read.solved, read.unreadable, read.cut),
            (3, 1, 2, 1)
        );
        let logged = serde_json::to_string(&read.open).unwrap();
        assert!(
            !logged.contains("Autor") && !logged.contains("51"),
            "{logged}"
        );
    }
}
