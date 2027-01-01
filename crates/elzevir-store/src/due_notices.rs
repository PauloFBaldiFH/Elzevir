// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices before and on the due date: each patron's and category's preferences and the
//! daily run that queues them (docs/specs/circulation/due-notices.md).

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal, DueNoticeOwner};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_due_notices::{KohaDueNotice, letter_code};
use elzevir_app::patrons::{PatronOutput, PatronRefusal, notices_mark};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::tasks::{Task, Unread};
use elzevir_domain::auto_renewal::{RunResult, renewal_notices};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{
    AdvanceNotice, DueLoan, DueNotice, DueNoticeKind, DueNotices, DueNoticesError, DuePatron,
    Transports, checked, due_notices,
};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Zoned;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::circulation_rules::scope_exists;
use crate::koha_migration::Keyed;
use crate::left_unread::LeftUnread;
use crate::notice_destinations::{NewNotice, destinations, insert_notice};
use crate::notices::first_run_today;
use crate::places::Coded;
use crate::renewals::zoned;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

const fn kind_name(kind: DueNoticeKind) -> &'static str {
    match kind {
        DueNoticeKind::Advance => "ADVANCE",
        DueNoticeKind::Due => "DUE",
    }
}

/// The kind of the automatic renewal notice, in preferences and in the queue.
const RENEWAL: &str = "RENEWAL";

/// The owner's columns: the patron's id or the category's.
const fn columns(owner: DueNoticeOwner) -> (Option<i64>, Option<i64>) {
    match owner {
        DueNoticeOwner::Patron(patron) => (Some(patron.0), None),
        DueNoticeOwner::Category(category) => (None, Some(category.0)),
    }
}

/// Replaces the owner's preferences with `notices`.
pub(crate) fn write(
    connection: &Connection,
    owner: DueNoticeOwner,
    notices: DueNotices,
) -> rusqlite::Result<()> {
    let (patron, category) = columns(owner);
    connection.execute(
        "DELETE FROM due_notice_preferences WHERE patron_id IS ?1 AND category_id IS ?2",
        params![patron, category],
    )?;
    let others = |kind, notice: Option<DueNotice>| {
        notice.map(|notice| (kind, None, notice.digest, notice.by))
    };
    let rows = [
        notices
            .advance
            .map(|advance| ("ADVANCE", Some(advance.days), advance.digest, advance.by)),
        others("DUE", notices.due),
        others(RENEWAL, notices.renewal),
        others("HOLD", notices.hold),
        others("CHECKOUT", notices.checkout),
        others("CHECKIN", notices.checkin),
        others("SUGGESTION", notices.suggestion),
        others("SERIAL", notices.serial),
        others("MEMBERSHIP_EXPIRY", notices.expiry),
        others("HOLD_REMINDER", notices.hold_reminder),
        others("REQUEST", notices.request),
        others("RECALL", notices.recall),
    ];
    for (kind, days, digest, by) in rows.into_iter().flatten() {
        connection.execute(
            "INSERT INTO due_notice_preferences
                 (patron_id, category_id, kind, days, digest, email, sms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![patron, category, kind, days, digest, by.email, by.sms],
        )?;
    }
    Ok(())
}

/// The owner's preferences; none stored is no message.
pub(crate) fn read(connection: &Connection, owner: DueNoticeOwner) -> rusqlite::Result<DueNotices> {
    let (patron, category) = columns(owner);
    let mut statement = connection.prepare_cached(
        "SELECT kind, days, digest, email, sms FROM due_notice_preferences
         WHERE patron_id IS ?1 AND category_id IS ?2",
    )?;
    let mut notices = DueNotices::default();
    let mut rows = statement.query(params![patron, category])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let by = Transports {
            email: row.get(3)?,
            sms: row.get(4)?,
        };
        let notice = Some(DueNotice {
            digest: row.get(2)?,
            by,
        });
        match (kind.as_str(), row.get::<_, Option<u8>>(1)?) {
            ("ADVANCE", Some(days)) => {
                notices.advance = Some(AdvanceNotice {
                    days,
                    digest: row.get(2)?,
                    by,
                });
            }
            ("DUE", None) => notices.due = notice,
            (RENEWAL, None) => notices.renewal = notice,
            ("HOLD", None) => notices.hold = notice,
            ("CHECKOUT", None) => notices.checkout = notice,
            ("CHECKIN", None) => notices.checkin = notice,
            ("SUGGESTION", None) => notices.suggestion = notice,
            ("SERIAL", None) => notices.serial = notice,
            ("MEMBERSHIP_EXPIRY", None) => notices.expiry = notice,
            ("HOLD_REMINDER", None) => notices.hold_reminder = notice,
            ("REQUEST", None) => notices.request = notice,
            ("RECALL", None) => notices.recall = notice,
            _ => {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    0,
                    Type::Text,
                    format!("no such message preference: {kind}").into(),
                ));
            }
        }
    }
    Ok(notices)
}

/// Applies `circ.set_due_notices`: the preferences a category's new patrons start from
/// are replaced.
///
/// Koha: `C4::Members::Messaging::SetMessagingPreference` with a `categorycode`, for
/// `Advance_Notice` and `Item_Due`.
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    notices: DueNotices,
    as_read: Option<&ReadMark>,
) -> Applied {
    let owner = DueNoticeOwner::Category(category);
    crate::read_marks::unchanged(
        as_read,
        || read(connection, owner).map(|stored| Some(ReadMark::of(&stored))),
        CirculationRefusal::Stale,
    )?;
    let notices = checked(notices).map_err(|error| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::from(error)))
    })?;
    scope_exists(
        connection,
        &RuleScopeKey {
            branch: None,
            category: Some(category),
            policy: None,
        },
    )?;
    write(connection, owner, notices).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::DueNoticesSet))
}

/// Applies `patrons.set_due_notices`: the patron's preferences are replaced.
///
/// Koha: `C4::Members::Messaging::SetMessagingPreference` with a `borrowernumber`.
pub(crate) fn set_patron(
    connection: &Connection,
    patron: PatronId,
    notices: DueNotices,
    as_read: Option<&ReadMark>,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal| CommandFailed::Rejected(WriteRefusal::Patrons(refusal));
    let notices = checked(notices).map_err(|error| {
        refused(match error {
            DueNoticesError::Days => PatronRefusal::DueNoticeDays,
            DueNoticesError::Digest => PatronRefusal::DueNoticeDigest,
        })
    })?;
    if !crate::catalog::exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
        patron.0,
    )? {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    let owner = DueNoticeOwner::Patron(patron);
    crate::read_marks::unchanged(
        as_read,
        || {
            let language = crate::notice_languages::of_patron(connection, patron)?;
            read(connection, owner).map(|stored| Some(notices_mark(&stored, language)))
        },
        PatronRefusal::FormStale,
    )?;
    write(connection, owner, notices).map_err(storage)?;
    Ok(PatronOutput::DueNoticesSet(patron))
}

/// The preferences of every category with any, by category.
pub(crate) fn of_categories(
    connection: &Connection,
) -> rusqlite::Result<Vec<(PatronCategoryId, DueNotices)>> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT category_id FROM due_notice_preferences
         WHERE category_id IS NOT NULL ORDER BY category_id",
    )?;
    let categories = statement
        .query_map([], |row| row.get(0).map(PatronCategoryId))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    categories
        .into_iter()
        .map(|category| {
            Ok((
                category,
                read(connection, DueNoticeOwner::Category(category))?,
            ))
        })
        .collect()
}

/// Gives a new patron the preferences of the patron's category.
///
/// Koha: `C4::Members::Messaging::SetMessagingPreferencesFromDefaults`.
pub(crate) fn start_from_category(
    connection: &Connection,
    patron: PatronId,
    category: PatronCategoryId,
) -> rusqlite::Result<()> {
    let notices = read(connection, DueNoticeOwner::Category(category))?;
    write(connection, DueNoticeOwner::Patron(patron), notices)
}

/// The patrons who want a notice: what they want and their e-mail addresses.
type Writing = HashMap<PatronId, (DuePatron, Option<String>)>;

/// The loans out due from today on, in the library time zone, and the patrons who want
/// a notice, with their home branches and e-mail addresses.
fn loans_and_patrons(
    connection: &Connection,
    at: &Zoned,
    left: &mut LeftUnread,
) -> rusqlite::Result<(Vec<DueLoan>, Writing)> {
    let mut patrons = HashMap::new();
    let choice = crate::notice_destinations::notice_email(connection)?;
    let mut statement = connection.prepare(
        "SELECT DISTINCT p.id, p.branch_id, p.email, p.second_email FROM patrons p
         JOIN due_notice_preferences d ON d.patron_id = p.id AND d.kind IN ('ADVANCE', 'DUE')",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let patron = PatronId(row.get(0)?);
        let (first, second): (Option<String>, Option<String>) = (row.get(2)?, row.get(3)?);
        let email = choice.of(connection, patron, (first.as_deref(), second.as_deref()))?;
        let wanted = DuePatron {
            home: BranchId(row.get(1)?),
            notices: read(connection, DueNoticeOwner::Patron(patron))?,
        };
        patrons.insert(patron, (wanted, email));
    }
    let mut statement = connection.prepare(
        "SELECT l.patron_id, l.branch_id, l.item_id, l.due, l.id FROM loans l
         JOIN due_notice_preferences d ON d.patron_id = l.patron_id AND d.kind IN ('ADVANCE', 'DUE')
         GROUP BY l.id ORDER BY l.patron_id, l.id",
    )?;
    let read = |row: &Row<'_>| {
        let due = zoned(&row.get::<_, String>(3)?, 3)?;
        Ok(DueLoan {
            patron: PatronId(row.get(0)?),
            branch: BranchId(row.get(1)?),
            item: ItemId(row.get(2)?),
            due: due.with_time_zone(at.time_zone().clone()).date(),
        })
    };
    let mut rows = statement.query([])?;
    let mut loans = Vec::new();
    while let Some(row) = rows.next()? {
        loans.extend(left.skip(Unread::Loan(row.get(4)?), read(row))?);
    }
    Ok((loans, patrons))
}

/// Applies `circ.queue_due_notices`, once a day: the notices before and on the due date
/// the patrons want, one for each transport; a patron without the address or mobile number
/// gets that one as failed, which is where Koha's queue ends after its sender finds none
/// (docs/specs/circulation/message-preferences.md, item 19).
///
/// Koha: `misc/cronjobs/advance_notices.pl -c`, `C4::Letters::EnqueueLetter` and
/// `_send_message_by_email` (`NO_EMAIL`).
pub(crate) fn queue(connection: &Connection, at: &Zoned) -> Applied {
    let today = at.date();
    let mut queued = 0;
    let last_run =
        crate::notices::last_run(connection, Task::DueNotices.as_str()).map_err(storage)?;
    if !first_run_today(connection, Task::DueNotices.as_str(), today).map_err(storage)? {
        return Ok(WriteOutput::Circulation(
            CirculationOutput::DueNoticesQueued {
                queued,
                unread: Vec::new(),
            },
        ));
    }
    let mut left = LeftUnread::default();
    let (loans, patrons) = loans_and_patrons(connection, at, &mut left).map_err(storage)?;
    let wanted: HashMap<PatronId, DuePatron> = patrons
        .iter()
        .map(|(patron, (wanted, _))| (*patron, *wanted))
        .collect();
    for notice in due_notices(&loans, &wanted, (last_run, today)) {
        for (transport, to) in
            destinations(connection, notice.patron, notice.by).map_err(storage)?
        {
            let new = NewNotice {
                patron: notice.patron,
                kind: kind_name(notice.kind),
                branch: notice.branch.0,
                transport,
                to: to.as_deref(),
            };
            let id = insert_notice(connection, &new, at).map_err(storage)?;
            // The stored due date keeps its time, which the notice shows in the library's
            // zone.
            for (item, _) in &notice.items {
                connection
                    .execute(
                        "INSERT INTO notice_items (notice_id, item_id, due)
                         SELECT ?1, item_id, due FROM loans WHERE item_id = ?2",
                        params![id, item.0],
                    )
                    .map_err(storage)?;
            }
            queued += 1;
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::DueNoticesQueued {
            queued,
            unread: left.into_vec(),
        },
    ))
}

/// Queues the result notices of an automatic renewal run, from each patron's home branch,
/// for the patrons who want them, one for each transport; a patron without the address or
/// number gets that one as failed (docs/specs/circulation/automatic-renewal.md, items 10 to 12).
///
/// Koha: `_ProcessRenewals` and `send_digests` of `misc/cronjobs/automatic_renewals.pl`.
pub(crate) fn queue_renewal_notices(
    connection: &Connection,
    results: &[RunResult],
    at: &Zoned,
) -> rusqlite::Result<()> {
    let mut wanted = HashMap::new();
    for run in results {
        if let Entry::Vacant(entry) = wanted.entry(run.patron)
            && let Some(renewal) = read(connection, DueNoticeOwner::Patron(run.patron))?
                .renewal
                .filter(|renewal| renewal.by.any())
        {
            entry.insert(renewal);
        }
    }
    for notice in renewal_notices(results, &wanted) {
        let home: i64 = connection.query_row(
            "SELECT branch_id FROM patrons WHERE id = ?1",
            [notice.patron.0],
            |row| row.get(0),
        )?;
        let by = wanted
            .get(&notice.patron)
            .map(|renewal| renewal.by)
            .unwrap_or_default();
        for (transport, to) in destinations(connection, notice.patron, by)? {
            let new = NewNotice {
                patron: notice.patron,
                kind: RENEWAL,
                branch: home,
                transport,
                to: to.as_deref(),
            };
            let id = insert_notice(connection, &new, at)?;
            for (item, result) in &notice.items {
                connection.execute(
                    "INSERT INTO notice_items (notice_id, item_id, due, renewal)
                     SELECT ?1, item_id, due, ?3 FROM loans WHERE item_id = ?2",
                    params![id, item.0, result.code()],
                )?;
            }
        }
    }
    Ok(())
}

/// The Koha key `sql` finds, or an error naming `what` when it did not come from Koha.
pub(crate) fn koha_key<P: rusqlite::Params>(
    connection: &Connection,
    sql: &str,
    keys: P,
    what: &str,
) -> rusqlite::Result<String> {
    let missing = || {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            Type::Null,
            format!("a {what} of a notice did not come from Koha").into(),
        )
    };
    connection
        .query_row(sql, keys, |row| row.get(0))
        .optional()?
        .ok_or_else(missing)
}

/// A Koha number, or an error naming `what`.
pub(crate) fn koha_number(text: &str, what: &str) -> rusqlite::Result<u64> {
    text.parse().map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            Type::Text,
            format!("the Koha number of a {what} is not a number").into(),
        )
    })
}

/// The notices the run would queue at `at`, by Koha's numbers, without writing.
fn in_koha_keys(connection: &Connection, at: &Zoned) -> rusqlite::Result<Vec<KohaDueNotice>> {
    // This only compares with Koha: the run of the day is what says which loans it left.
    let (loans, patrons) = loans_and_patrons(connection, at, &mut LeftUnread::default())?;
    let wanted: HashMap<PatronId, DuePatron> = patrons
        .iter()
        .map(|(patron, (wanted, _))| (*patron, *wanted))
        .collect();
    let mut notices = Vec::new();
    for notice in due_notices(&loans, &wanted, (None, at.date())) {
        let patron = koha_key(
            connection,
            "SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
            params![Keyed::Patron as i64, notice.patron.0],
            "patron",
        )?;
        let branchcode = koha_key(
            connection,
            "SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = ?2",
            params![Coded::Branch as i64, notice.branch.0],
            "branch",
        )?;
        let mut itemnumbers = Vec::new();
        for (item, _) in &notice.items {
            let number = koha_key(
                connection,
                "SELECT external_id FROM item_origins
                 WHERE system = 'koha.itemnumber' AND item_id = ?1",
                [item.0],
                "Item",
            )?;
            itemnumbers.push(koha_number(&number, "Item")?);
        }
        itemnumbers.sort_unstable();
        // One notice for each transport, as Koha queues one letter for each.
        for (wanted, transport) in [(notice.by.email, "email"), (notice.by.sms, "sms")] {
            if wanted {
                notices.push(KohaDueNotice {
                    borrowernumber: koha_number(&patron, "patron")?,
                    letter_code: letter_code(notice.kind, notice.digest).to_owned(),
                    branchcode: branchcode.clone(),
                    itemnumbers: itemnumbers.clone(),
                    message_transport_type: transport.to_owned(),
                });
            }
        }
    }
    Ok(notices)
}

impl ElzevirStore {
    /// The notices the daily run would queue at `at`, one for each transport, by Koha's
    /// numbers, without writing (docs/specs/circulation/due-notices.md, item 19).
    ///
    /// # Errors
    ///
    /// When storage fails, or a patron, branch or Item of a notice did not come from Koha.
    pub fn koha_due_notices(&self, at: &Zoned) -> Result<Vec<KohaDueNotice>, StoreError> {
        self.readers()
            .read(|c| in_koha_keys(c, at))
            .map_err(StoreError::from)
    }

    /// The notices before and on the due date a patron or a category wants.
    ///
    /// # Errors
    ///
    /// When storage fails.
    pub fn due_notices(&self, owner: DueNoticeOwner) -> Result<DueNotices, StoreError> {
        self.readers()
            .read(|c| read(c, owner))
            .map_err(StoreError::from)
    }
}
