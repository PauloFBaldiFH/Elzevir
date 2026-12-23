// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a notice the patron wants goes, by each transport of the preference
//! (docs/specs/circulation/message-preferences.md, item 19).

use elzevir_domain::due_notice::Transports;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, params};

use crate::restrictions::restrict_for_failed_notice;

/// Which of a patron's two e-mail addresses the notices go to (patrons.md, item 76), from
/// the institution row: `elzevir.toml` has no key for it.
pub(crate) fn notice_email(connection: &Connection) -> rusqlite::Result<NoticeEmail> {
    let row = crate::policy::circulation_row(connection)?;
    Ok(row.notice_email.unwrap_or_default())
}

/// Each transport of `by`, with the patron's e-mail address or mobile number for it, or
/// `None` when the patron has none.
pub(crate) fn destinations(
    connection: &Connection,
    patron: PatronId,
    by: Transports,
) -> rusqlite::Result<Vec<(Transport, Option<String>)>> {
    let (email, second, mobile): (Option<String>, Option<String>, Option<String>) = connection
        .query_row(
            "SELECT email, second_email, mobile_number FROM patrons WHERE id = ?1",
            [patron.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
    let mut out = Vec::new();
    if by.email {
        let to = notice_email(connection)?.pick(email.as_deref(), second.as_deref());
        out.push((Transport::Email, to));
    }
    if by.sms {
        let mobile = mobile
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        out.push((Transport::Mobile, mobile));
    }
    Ok(out)
}

/// One notice to queue: to whom, of which kind, from which branch, and where it goes.
pub(crate) struct NewNotice<'a> {
    /// The patron.
    pub patron: PatronId,
    /// The kind stored with the notice.
    pub kind: &'a str,
    /// The branch it comes from.
    pub branch: i64,
    /// How it goes.
    pub transport: Transport,
    /// The address or number; without one the notice is queued as failed, where Koha's
    /// sender ends (`NO_EMAIL`, `MISSING_SMS`).
    pub to: Option<&'a str>,
}

/// Queues `notice` and gives its id.
///
/// Koha: `C4::Letters::EnqueueLetter`, with `_send_message_by_email` and
/// `_send_message_by_sms` failing a message without an address, which may restrict the
/// patron (docs/specs/circulation/notices.md, item 17a).
pub(crate) fn insert_notice(
    connection: &Connection,
    notice: &NewNotice<'_>,
    at: &Zoned,
) -> rusqlite::Result<i64> {
    connection.execute(
        "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, status, day,
                              created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            notice.patron.0,
            notice.kind,
            notice.branch,
            notice.transport.as_str(),
            notice.to,
            if notice.to.is_some() {
                "pending"
            } else {
                "failed"
            },
            at.date().to_string(),
            at.to_string()
        ],
    )?;
    let queued = connection.last_insert_rowid();
    if notice.to.is_none() {
        restrict_for_failed_notice(connection, notice.patron, &at.to_string())?;
    }
    Ok(queued)
}
