// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told to who sent a work (docs/specs/repository/academic-output.md, item 21): an
//! e-mail from the branch of the patron, whatever the messages they chose, because it answers
//! what they did.

use elzevir_app::repository::DepositId;
use elzevir_app::submissions::SubmissionId;
use elzevir_domain::due_notice::Transports;
use elzevir_domain::patron::PatronId;
use elzevir_domain::work_notices::WorkNotice;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::notice_destinations::{NewNotice, destinations, insert_notice};
use crate::{StoreError, WriteTx};

/// What a message says beside the title.
#[derive(Clone, Copy, Default)]
pub(super) struct Says<'a> {
    /// The words of the library.
    pub(super) words: &'a str,
    /// The day the work opens to the public, when an embargo holds it.
    pub(super) opens: Option<Date>,
}

/// Queues the message `notice` about the work `id`. Who has no address reads it in their
/// account alone.
pub(super) fn tell(
    tx: &WriteTx<'_>,
    id: SubmissionId,
    notice: WorkNotice,
    says: Says<'_>,
) -> Result<(), StoreError> {
    let c = tx.connection();
    let (patron, branch, title): (i64, i64, String) = c.query_row(
        "SELECT s.patron_id, p.branch_id, coalesce(s.work ->> '$.title', '')
         FROM submissions s JOIN patrons p ON p.id = s.patron_id WHERE s.id = ?1",
        [id.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let at = tx.at()?;
    let by = Transports {
        email: true,
        sms: false,
    };
    for (transport, to) in destinations(c, PatronId(patron), by)? {
        let Some(to) = to else { continue };
        let one = NewNotice {
            patron: PatronId(patron),
            kind: notice.as_str(),
            branch,
            transport,
            to: Some(&to),
        };
        let queued = insert_notice(c, &one, &at)?;
        c.execute(
            "INSERT INTO notice_works (notice_id, title, said, opens) VALUES (?1, ?2, ?3, ?4)",
            params![
                queued,
                title,
                says.words,
                says.opens.map(|day| day.to_string())
            ],
        )?;
    }
    Ok(())
}

/// Tells who sent the work of `deposit` that it is open to the public now; nothing for a
/// deposit that nobody sent.
pub(crate) fn tell_opened(tx: &WriteTx<'_>, deposit: DepositId) -> Result<(), StoreError> {
    let sent = of_deposit(tx.connection(), deposit)?;
    sent.map_or(Ok(()), |id| {
        tell(tx, id, WorkNotice::Opened, Says::default())
    })
}

fn of_deposit(c: &Connection, deposit: DepositId) -> rusqlite::Result<Option<SubmissionId>> {
    c.query_row(
        "SELECT submission_id FROM submission_decisions WHERE deposit_id = ?1",
        [deposit.0.to_be_bytes()],
        |row| row.get(0).map(SubmissionId),
    )
    .optional()
}
