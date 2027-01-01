// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's history on SQLite: its dates, lists and notes, read and edited
//! (docs/specs/serials/history-and-alerts.md, items 1 to 4 and 7).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionId, SubscriptionOutput, SubscriptionRefusal, history_mark,
};
use elzevir_domain::serial::history::{History, HistoryForm};
use elzevir_domain::serial::receiving::{HistoryLists, IssueState, still_held};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// The history of subscription `id`, or `None` when it does not exist. A subscription
/// with no history row yet reads empty lists and its own start date (item 7).
pub(crate) fn read_history(
    connection: &Connection,
    id: SubscriptionId,
) -> rusqlite::Result<Option<History>> {
    connection
        .prepare_cached(
            "SELECT coalesce(h.start_date, s.start_date), h.end_date,
                    coalesce(h.received, ''), coalesce(h.missing, ''), h.staff_note,
                    h.public_note
             FROM subscriptions s LEFT JOIN subscription_history h ON h.subscription_id = s.id
             WHERE s.id = ?1",
        )?
        .query_row([id.0], history)
        .optional()?
        .map(|mut history| {
            history.held = held(connection, id, &history.lists.received)?;
            Ok(history)
        })
        .transpose()
}

/// What subscription `id` still has of its `received` list (receiving.md, item 9.6); the whole
/// list when staff keep it by hand.
pub(crate) fn held(
    connection: &Connection,
    id: SubscriptionId,
    received: &str,
) -> rusqlite::Result<String> {
    let issues: Vec<(String, String)> = connection
        .prepare_cached(
            "SELECT i.number, i.status
             FROM serial_issues i JOIN subscriptions s ON s.id = i.subscription_id
             WHERE i.subscription_id = ?1 AND i.number IS NOT NULL AND NOT s.manual_history",
        )?
        .query_map([id.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let states = issues.iter().filter_map(|(number, status)| {
        IssueState::from_name(status).map(|state| (number.as_str(), state))
    });
    Ok(still_held(received, states))
}

fn history(row: &Row<'_>) -> rusqlite::Result<History> {
    Ok(History {
        start: date(row, 0)?,
        end: date(row, 1)?,
        lists: HistoryLists {
            received: row.get(2)?,
            missing: row.get(3)?,
        },
        held: String::new(),
        staff_note: row.get(4)?,
        public_note: row.get(5)?,
    })
}

/// An optional ISO date of column `index`.
fn date(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(index)?
        .map(|text| {
            text.parse::<Date>().map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
            })
        })
        .transpose()
}

/// `subscriptions.edit_history`: the form's history in place of the stored one (item 4).
///
/// Koha: `C4::Serials::ModSubscriptionHistory`
pub(crate) fn edit_history(
    connection: &Connection,
    id: SubscriptionId,
    form: &HistoryForm,
    read: Option<&ReadMark>,
) -> Result<SubscriptionOutput, Failed> {
    let exists = connection
        .query_row("SELECT 1 FROM subscriptions WHERE id = ?1", [id.0], |_| {
            Ok(())
        })
        .optional()
        .map_err(StoreError::from)?
        .is_some();
    if !exists {
        return Err(refused(SubscriptionRefusal::Unknown));
    }
    crate::read_marks::unchanged(
        read,
        || read_history(connection, id).map(|stored| stored.as_ref().map(history_mark)),
        SubscriptionRefusal::HistoryStale,
    )?;
    // The form may come from anywhere that serializes one: its rules hold here too.
    let history = form.clone().checked().map_err(|refusals| {
        let first = refusals.first().copied();
        first.map_or(refused(SubscriptionRefusal::Unknown), |refusal| {
            refused(SubscriptionRefusal::History(refusal))
        })
    })?;
    connection
        .execute(
            "INSERT INTO subscription_history (subscription_id, received, missing, start_date,
                 end_date, staff_note, public_note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (subscription_id) DO UPDATE SET received = excluded.received,
                 missing = excluded.missing, start_date = excluded.start_date,
                 end_date = excluded.end_date, staff_note = excluded.staff_note,
                 public_note = excluded.public_note",
            params![
                id.0,
                history.lists.received,
                history.lists.missing,
                history.start.map(|day| day.to_string()),
                history.end.map(|day| day.to_string()),
                history.staff_note,
                history.public_note,
            ],
        )
        .map_err(StoreError::from)?;
    Ok(SubscriptionOutput::HistorySaved)
}

/// How subscription `id` keeps and shows its history (items 2 and 5).
pub(crate) fn read_settings(
    connection: &Connection,
    id: SubscriptionId,
) -> rusqlite::Result<HistorySettings> {
    connection
        .prepare_cached(
            "SELECT manual_history, staff_issue_count, opac_issue_count, offers_alerts
             FROM subscriptions WHERE id = ?1",
        )?
        .query_row([id.0], |row| {
            Ok(HistorySettings {
                manual: row.get(0)?,
                staff_count: row.get(1)?,
                opac_count: row.get(2)?,
                offers_alerts: row.get(3)?,
            })
        })
}

/// Writes `settings` into subscription `id`, which exists.
pub(crate) fn write_settings(
    connection: &Connection,
    id: SubscriptionId,
    settings: HistorySettings,
) -> Result<(), Failed> {
    connection
        .execute(
            "UPDATE subscriptions SET manual_history = ?2, staff_issue_count = ?3,
                 opac_issue_count = ?4, offers_alerts = ?5
             WHERE id = ?1",
            params![
                id.0,
                settings.manual,
                settings.staff_count,
                settings.opac_count,
                settings.offers_alerts,
            ],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

fn refused(refusal: SubscriptionRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))
}
