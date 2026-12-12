// SPDX-License-Identifier: GPL-3.0-or-later
//! The alerts of a new serial issue, queued in the writer when the expected issue arrives
//! (docs/specs/serials/history-and-alerts.md, items 26 to 29).

use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};

/// The issue that arrived, as the alert tells it: its number as the list of issues reads
/// it, and its published date.
pub(crate) struct ArrivedIssue<'a> {
    /// The number.
    pub(crate) number: &'a str,
    /// The published date, when known.
    pub(crate) published: Option<Date>,
}

/// One patron who asked, with the branch the notice comes from and the transports of
/// their "new serial issue" message.
struct Requester {
    patron: PatronId,
    branch: i64,
    by: Transports,
}

/// Queues the alert of `issue` to every patron who asked to be told of the new issues of
/// `subscription`, when it offers alerts (items 18 and 26). Each notice goes by each
/// transport of the patron's "new serial issue" message, from the patron's branch, and
/// keeps the title, the issue, its published date and the subscription's branch; a
/// patron without the address or number gets it as failed, and a patron who turned the
/// message off gets none (item 28). Anonymized patrons have no requests (item 24).
///
/// Koha: `C4::Letters::SendAlerts` with type `issue`, called by
/// `C4::Serials::ModSerialStatus`.
pub(crate) fn queue(
    connection: &Connection,
    subscription: SubscriptionId,
    issue: &ArrivedIssue<'_>,
    at: &Zoned,
) -> rusqlite::Result<()> {
    let Some((title, branch)) = offering(connection, subscription)? else {
        return Ok(());
    };
    let published = issue.published.map(|day| day.to_string());
    for requester in requesters(connection, subscription)? {
        for (transport, to) in destinations(connection, requester.patron, requester.by)? {
            let notice = NewNotice {
                patron: requester.patron,
                kind: NoticeTextKind::SerialAlert.as_str(),
                branch: requester.branch,
                transport,
                to: to.as_deref(),
            };
            let notice = insert_notice(connection, &notice, at)?;
            connection.execute(
                "INSERT INTO notice_serial_issues (notice_id, title, issue, published, branch)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![notice, title, issue.number, published, branch],
            )?;
        }
    }
    Ok(())
}

/// The title and branch name of `subscription` when it offers alerts.
fn offering(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<(String, String)>> {
    connection
        .query_row(
            "SELECT n.title, b.name FROM subscriptions s
             JOIN instances n ON n.id = s.instance_id
             JOIN branches b ON b.id = s.branch_id
             WHERE s.id = ?1 AND s.offers_alerts = 1",
            [subscription.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// The patrons who asked for `subscription`'s alerts and kept the message on, first asked
/// first.
fn requesters(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Vec<Requester>> {
    let mut statement = connection.prepare_cached(
        "SELECT a.patron_id, p.branch_id, d.email, d.sms FROM serial_alerts a
         JOIN patrons p ON p.id = a.patron_id
         JOIN due_notice_preferences d ON d.patron_id = a.patron_id AND d.kind = 'SERIAL'
         WHERE a.subscription_id = ?1 AND p.anonymized_at IS NULL
         ORDER BY a.asked_at, a.patron_id",
    )?;
    statement
        .query_map([subscription.0], |row| {
            Ok(Requester {
                patron: PatronId(row.get(0)?),
                branch: row.get(1)?,
                by: Transports {
                    email: row.get(2)?,
                    sms: row.get(3)?,
                },
            })
        })?
        .collect()
}
