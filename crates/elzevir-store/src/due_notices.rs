// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices before and on the due date: each patron's and category's preferences and the
//! daily run that queues them (docs/specs/circulation/due-notices.md).

use std::collections::HashMap;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal, DueNoticeOwner};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{
    AdvanceNotice, DueLoan, DueNotice, DueNoticeKind, DueNotices, DuePatron, checked, due_notices,
};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Zoned;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::circulation_rules::scope_exists;
use crate::notices::first_run_today;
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
    let rows = [
        notices
            .advance
            .map(|advance| (DueNoticeKind::Advance, Some(advance.days), advance.digest)),
        notices
            .due
            .map(|due| (DueNoticeKind::Due, None, due.digest)),
    ];
    for (kind, days, digest) in rows.into_iter().flatten() {
        connection.execute(
            "INSERT INTO due_notice_preferences (patron_id, category_id, kind, days, digest)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![patron, category, kind_name(kind), days, digest],
        )?;
    }
    Ok(())
}

/// The owner's preferences; none stored is no notice.
pub(crate) fn read(connection: &Connection, owner: DueNoticeOwner) -> rusqlite::Result<DueNotices> {
    let (patron, category) = columns(owner);
    let mut statement = connection.prepare_cached(
        "SELECT kind, days, digest FROM due_notice_preferences
         WHERE patron_id IS ?1 AND category_id IS ?2",
    )?;
    let mut notices = DueNotices::default();
    let mut rows = statement.query(params![patron, category])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let digest: bool = row.get(2)?;
        match (kind.as_str(), row.get::<_, Option<u8>>(1)?) {
            ("ADVANCE", Some(days)) => notices.advance = Some(AdvanceNotice { days, digest }),
            ("DUE", None) => notices.due = Some(DueNotice { digest }),
            _ => {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    0,
                    Type::Text,
                    format!("no such due notice: {kind}").into(),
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
) -> Applied {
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
    write(connection, DueNoticeOwner::Category(category), notices).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::DueNoticesSet))
}

/// Applies `patrons.set_due_notices`: the patron's preferences are replaced.
///
/// Koha: `C4::Members::Messaging::SetMessagingPreference` with a `borrowernumber`.
pub(crate) fn set_patron(
    connection: &Connection,
    patron: PatronId,
    notices: DueNotices,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal| CommandFailed::Rejected(WriteRefusal::Patrons(refusal));
    let notices = checked(notices).map_err(|_| refused(PatronRefusal::DueNoticeDays))?;
    if !crate::catalog::exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
        patron.0,
    )? {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    write(connection, DueNoticeOwner::Patron(patron), notices).map_err(storage)?;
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
) -> rusqlite::Result<(Vec<DueLoan>, Writing)> {
    let mut patrons = HashMap::new();
    let mut statement = connection.prepare(
        "SELECT DISTINCT p.id, p.branch_id, p.email FROM patrons p
         JOIN due_notice_preferences d ON d.patron_id = p.id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let patron = PatronId(row.get(0)?);
        let email: Option<String> = row.get(2)?;
        let wanted = DuePatron {
            home: BranchId(row.get(1)?),
            notices: read(connection, DueNoticeOwner::Patron(patron))?,
        };
        patrons.insert(patron, (wanted, email));
    }
    let mut statement = connection.prepare(
        "SELECT l.patron_id, l.branch_id, l.item_id, l.due FROM loans l
         JOIN due_notice_preferences d ON d.patron_id = l.patron_id
         GROUP BY l.id ORDER BY l.patron_id, l.id",
    )?;
    let loans = statement
        .query_map([], |row| {
            let due: String = row.get(3)?;
            let due: Zoned = due.parse().map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(3, Type::Text, error.into())
            })?;
            Ok(DueLoan {
                patron: PatronId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                item: ItemId(row.get(2)?),
                due: due.with_time_zone(at.time_zone().clone()).date(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((loans, patrons))
}

/// Applies `circ.queue_due_notices`, once a day: the notices before and on the due date
/// the patrons want, by e-mail; a patron without an address gets the notice as failed,
/// which is where Koha's queue ends after its sender finds no address.
///
/// Koha: `misc/cronjobs/advance_notices.pl -c`, `C4::Letters::EnqueueLetter` and
/// `_send_message_by_email` (`NO_EMAIL`).
pub(crate) fn queue_due_notices(connection: &Connection, at: &Zoned) -> Applied {
    let today = at.date();
    let mut queued = 0;
    if !first_run_today(connection, "due_notices", today).map_err(storage)? {
        return Ok(WriteOutput::Circulation(
            CirculationOutput::DueNoticesQueued { queued },
        ));
    }
    let (loans, patrons) = loans_and_patrons(connection, at).map_err(storage)?;
    let wanted: HashMap<PatronId, DuePatron> = patrons
        .iter()
        .map(|(patron, (wanted, _))| (*patron, *wanted))
        .collect();
    for notice in due_notices(&loans, &wanted, today) {
        let address = patrons
            .get(&notice.patron)
            .and_then(|(_, email)| email.as_deref())
            .map(str::trim)
            .filter(|email| !email.is_empty());
        connection
            .execute(
                "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, status,
                                      day, created_at)
                 VALUES (?1, ?2, ?3, 'email', ?4, ?5, ?6, ?7)",
                params![
                    notice.patron.0,
                    kind_name(notice.kind),
                    notice.branch.0,
                    address,
                    if address.is_some() {
                        "pending"
                    } else {
                        "failed"
                    },
                    today.to_string(),
                    at.to_string()
                ],
            )
            .map_err(storage)?;
        let id = connection.last_insert_rowid();
        // The stored due date keeps its time, which the notice shows in the library's zone.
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
    Ok(WriteOutput::Circulation(
        CirculationOutput::DueNoticesQueued { queued },
    ))
}

impl ElzevirStore {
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
