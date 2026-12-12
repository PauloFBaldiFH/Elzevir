// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial issues written by the switch: the issues of one switched subscription,
//! their Items and its received and missing lists (docs/specs/serials/receiving.md,
//! item 24). Koha's `serialid` stays in `koha_keys`, kind 19, never in the rows.

use elzevir_app::koha_migration::{KohaIssue, KohaIssues};
use elzevir_app::serial_issues::{IssueRefusal, IssuesSwitched};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Failed, refused, storage};

/// `koha_keys.kind` of a subscription (migration 141).
const SUBSCRIPTION_KEY: i64 = 12;
/// `koha_keys.kind` of an issue (migration 165).
const ISSUE_KEY: i64 = 19;

/// Writes one Koha subscription's issues, Item links and lists (items 24.1 to 24.5). A
/// subscription that already has issues, from an earlier switch or from staff, is left as
/// it is; one the switch did not bring is refused as unknown.
pub(super) fn migrate(
    connection: &Connection,
    koha: &KohaIssues,
) -> Result<IssuesSwitched, Failed> {
    let (subscription, in_unit) = connection
        .query_row(
            "SELECT s.id, s.in_unit FROM koha_keys k JOIN subscriptions s ON s.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![SUBSCRIPTION_KEY, koha.subscription.to_string()],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(IssueRefusal::UnknownSubscription))?;
    let has_issues: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM serial_issues WHERE subscription_id = ?1)
                 OR EXISTS (SELECT 1 FROM subscription_history WHERE subscription_id = ?1)",
            [subscription],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if has_issues {
        return Ok(IssuesSwitched {
            again: true,
            ..IssuesSwitched::default()
        });
    }
    let mut done = IssuesSwitched::default();
    for issue in &koha.issues {
        let id = insert(connection, subscription, in_unit, issue)?;
        done.written += 1;
        for &item in &issue.items {
            if link(connection, id, item)? {
                done.linked += 1;
            } else {
                done.unlinked.push(item);
            }
        }
    }
    // Koha writes the lists only as issues change, so a subscription may have none; its
    // dates and notes come with them (history-and-alerts.md, item 14).
    let history = &koha.history;
    if !koha.received.is_empty() || !koha.missing.is_empty() || !history.is_empty() {
        connection
            .execute(
                "INSERT INTO subscription_history (subscription_id, received, missing,
                     start_date, end_date, staff_note, public_note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    subscription,
                    koha.received,
                    koha.missing,
                    history.start.map(|day| day.to_string()),
                    history.end.map(|day| day.to_string()),
                    history.staff_note,
                    history.public_note,
                ],
            )
            .map_err(storage)?;
    }
    Ok(done)
}

/// Writes one issue as Koha had it, with its Koha number in `koha_keys` (item 24.1).
fn insert(
    connection: &Connection,
    subscription: i64,
    in_unit: i64,
    issue: &KohaIssue,
) -> Result<i64, Failed> {
    let [value_x, value_y, value_z] = issue.values;
    let id: i64 = connection
        .query_row(
            "INSERT INTO serial_issues (subscription_id, status, planned, published, in_unit,
                 value_x, value_y, value_z, number, published_on, note, claims, claimed_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             RETURNING id",
            params![
                subscription,
                issue.state.as_str(),
                issue.planned.map(|date| date.to_string()),
                issue.published.map(|date| date.to_string()),
                in_unit,
                value_x,
                value_y,
                value_z,
                issue.number,
                issue.published_on,
                issue.note,
                issue.claims,
                issue.claimed_on.map(|date| date.to_string()),
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![ISSUE_KEY, issue.koha_id.to_string(), id],
        )
        .map_err(storage)?;
    Ok(id)
}

/// Links the Item the switch brought with Koha's `itemnumber` to `issue`; false when the
/// switch did not bring exactly one such Item, or it already belongs to an issue
/// (item 24.3).
fn link(connection: &Connection, issue: i64, itemnumber: u64) -> Result<bool, Failed> {
    let mut statement = connection
        .prepare_cached(
            "SELECT DISTINCT item_id FROM item_origins
             WHERE system = 'koha.itemnumber' AND external_id = ?1",
        )
        .map_err(storage)?;
    let items: Vec<i64> = statement
        .query_map([itemnumber.to_string()], |row| row.get(0))
        .map_err(storage)?
        .collect::<rusqlite::Result<_>>()
        .map_err(storage)?;
    let [item] = items.as_slice() else {
        return Ok(false);
    };
    let added = connection
        .execute(
            "INSERT INTO serial_items (item_id, issue_id) VALUES (?1, ?2)
             ON CONFLICT (item_id) DO NOTHING",
            params![item, issue],
        )
        .map_err(storage)?;
    Ok(added == 1)
}
