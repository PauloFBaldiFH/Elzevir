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
pub(crate) fn notice_email(connection: &Connection) -> rusqlite::Result<NoticeAddresses> {
    let row = crate::policy::circulation_row(connection)?;
    Ok(NoticeAddresses {
        choice: row.notice_email.unwrap_or_default(),
        guarantors: row.copy_to_guarantors.unwrap_or(false),
    })
}

/// Where the e-mail notices of a patron go, as the library chose.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoticeAddresses {
    /// Which of a patron's two addresses.
    choice: NoticeEmail,
    /// Whether they go to the patron's guarantors too.
    guarantors: bool,
}

impl NoticeAddresses {
    /// The address of `patron`, from their `first` and `second`; for one without any, that of
    /// their first guarantor, while the library sends the notices to guarantors too.
    ///
    /// Koha: `C4::Letters::_send_message_by_email` (`RedirectGuaranteeEmail`).
    pub(crate) fn of(
        self,
        connection: &Connection,
        patron: PatronId,
        (first, second): (Option<&str>, Option<&str>),
    ) -> rusqlite::Result<Option<String>> {
        match self.choice.pick(first, second) {
            Some(own) => Ok(Some(own)),
            None => Ok(self.guarantors_of(connection, patron)?.into_iter().next()),
        }
    }

    /// The addresses of the guarantors of `patron` who are patrons, each once, in the order
    /// they were linked; none while the library does not send them the notices. A guarantor
    /// outside the library has no address (docs/specs/circulation/guarantors.md, item 22).
    pub(crate) fn guarantors_of(
        self,
        connection: &Connection,
        patron: PatronId,
    ) -> rusqlite::Result<Vec<String>> {
        let mut found: Vec<String> = Vec::new();
        if !self.guarantors {
            return Ok(found);
        }
        let mut statement = connection.prepare_cached(
            "SELECT p.email, p.second_email
               FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantor_id
              WHERE g.guarantee_id = ?1 AND p.anonymized_at IS NULL
              ORDER BY g.id",
        )?;
        let mut rows = statement.query([patron.0])?;
        while let Some(row) = rows.next()? {
            let (first, second): (Option<String>, Option<String>) = (row.get(0)?, row.get(1)?);
            if let Some(address) = self.choice.pick(first.as_deref(), second.as_deref())
                && !found
                    .iter()
                    .any(|other| other.eq_ignore_ascii_case(&address))
            {
                found.push(address);
            }
        }
        Ok(found)
    }

    /// The guarantors' addresses that a notice of `patron`, addressed `to`, goes to in copy.
    pub(crate) fn copies(
        self,
        connection: &Connection,
        patron: PatronId,
        to: Option<&str>,
    ) -> rusqlite::Result<Vec<String>> {
        let mut copies = self.guarantors_of(connection, patron)?;
        copies.retain(|address| to.is_none_or(|to| !to.eq_ignore_ascii_case(address)));
        Ok(copies)
    }
}

/// Records on `notice`, sent by e-mail to `patron`, to how many guarantors it went: the
/// `copies`, and the one who got it in the place of a patron without an address. The address
/// of the latter does not stay with the notice, which may outlive the guarantor's record
/// (docs/specs/circulation/guarantors.md, item 25).
pub(crate) fn record_guarantors(
    connection: &Connection,
    notice: i64,
    patron: PatronId,
    copies: u32,
) -> rusqlite::Result<()> {
    let to: Option<String> = connection.query_row(
        "SELECT to_address FROM notices WHERE id = ?1",
        [notice],
        |row| row.get(0),
    )?;
    let (first, second): (Option<String>, Option<String>) = connection.query_row(
        "SELECT email, second_email FROM patrons WHERE id = ?1",
        [patron.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // The library may have stopped sending them since the notice was queued.
    let addresses = NoticeAddresses {
        guarantors: true,
        ..notice_email(connection)?
    };
    let own = addresses.choice.pick(first.as_deref(), second.as_deref());
    let in_their_place = match &to {
        Some(to) if own.is_none() => addresses.guarantors_of(connection, patron)?.contains(to),
        _ => false,
    };
    connection.execute(
        "UPDATE notices SET guarantors = ?2, to_address = CASE WHEN ?3 THEN NULL ELSE to_address END
         WHERE id = ?1",
        params![
            notice,
            i64::from(copies) + i64::from(in_their_place),
            in_their_place
        ],
    )?;
    Ok(())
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
        let to = notice_email(connection)?.of(
            connection,
            patron,
            (email.as_deref(), second.as_deref()),
        )?;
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
